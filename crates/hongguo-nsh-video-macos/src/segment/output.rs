use std::{
    collections::VecDeque,
    ffi::c_void,
    time::{Duration, Instant},
};

use hongguo_nsh_video_api::{
    ResizeMode,
    segment_queue::{Event, Props},
};
use hongguo_video::fragmented::PacketFormat;
use nsh_platform_macos::ComponentContext;
use objc2::{
    encode::{Encode, Encoding},
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use objc2_foundation::{NSError, NSString};

use super::{
    emit,
    media::{self, Media, Time},
    timeline::Window,
};

const MEDIA_AHEAD_SECONDS: f64 = 1.25;
const RESUME_AHEAD_SECONDS: f64 = 0.18;
const LOW_WATER_SECONDS: f64 = 0.045;
const PACKETS_PER_TICK: usize = 64;

#[repr(transparent)]
struct SampleRef(*mut c_void);
unsafe impl Encode for SampleRef {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("opaqueCMSampleBuffer", &[]));
}

struct Renderer {
    native: Retained<AnyObject>,
    format: Option<(PacketFormat, Media)>,
    last_dts: Option<i64>,
    buffered_until: f64,
}

impl Renderer {
    fn new(native: Retained<AnyObject>) -> Self {
        Self {
            native,
            format: None,
            last_dts: None,
            buffered_until: 0.0,
        }
    }

    fn flush(&mut self, at: f64) {
        unsafe {
            let _: () = msg_send![&*self.native, flush];
        }
        self.last_dts = None;
        self.buffered_until = at;
    }

    fn fill(
        &mut self,
        windows: &mut VecDeque<Window>,
        video: bool,
        current: f64,
        anchor: f64,
    ) -> Result<(), String> {
        let mut sent = 0;
        for window in windows {
            let origin = window.item.origin_seconds;
            let data = window.samples.bytes.clone();
            let (track, cursor) = window.track(video);
            let offset = track.timeline_offset(origin);
            let scale = f64::from(track.scale);
            while let Some(packet) = track.packets.get(*cursor) {
                let dts = packet.dts + offset;
                if self.last_dts.is_some_and(|last| dts <= last) {
                    *cursor += 1;
                    continue;
                }
                let pts = (packet.pts + offset) as f64 / scale;
                let dts_seconds = dts as f64 / scale;
                let ready: Bool = unsafe { msg_send![&*self.native, isReadyForMoreMediaData] };
                if sent >= PACKETS_PER_TICK
                    || dts_seconds > current + MEDIA_AHEAD_SECONDS
                    || !ready.as_bool()
                {
                    return Ok(());
                }
                if !self
                    .format
                    .as_ref()
                    .is_some_and(|(existing, _)| *existing == track.format)
                {
                    self.format = Some((track.format.clone(), media::format(&track.format)?));
                }
                let sample = media::sample(
                    &self.format.as_ref().expect("format installed").1,
                    &data[packet.bytes.clone()],
                    packet,
                    track.scale,
                    offset,
                    video && pts < anchor - 0.000_1,
                )?;
                unsafe {
                    let _: () =
                        msg_send![&*self.native, enqueueSampleBuffer: SampleRef(sample.raw())];
                }
                self.last_dts = Some(dts);
                self.buffered_until = self
                    .buffered_until
                    .max(pts + f64::from(packet.duration) / scale);
                *cursor += 1;
                sent += 1;
            }
        }
        Ok(())
    }

    fn error(&self) -> Option<String> {
        let status: isize = unsafe { msg_send![&*self.native, status] };
        if status != 2 {
            return None;
        }
        let error: Option<Retained<NSError>> = unsafe { msg_send![&*self.native, error] };
        Some(error.map_or_else(
            || "Sample renderer failed".into(),
            |error| error.localizedDescription().to_string(),
        ))
    }
}

pub(super) struct Output {
    pub(super) layer: Retained<AnyObject>,
    clock: Retained<AnyObject>,
    audio: Renderer,
    video: Renderer,
    context: ComponentContext,
    windows: VecDeque<Window>,
    props: Option<Props>,
    anchor: f64,
    running_rate: f32,
    loading: bool,
    ready: bool,
    ended: bool,
    failed: bool,
    last_progress: Option<(Instant, f64)>,
    last_item: Option<String>,
}

impl Output {
    pub(super) fn new(context: ComponentContext) -> Result<Self, ComponentContext> {
        let Some(display_class) = AnyClass::get(c"AVSampleBufferDisplayLayer") else {
            return Err(context);
        };
        let Some(audio_class) = AnyClass::get(c"AVSampleBufferAudioRenderer") else {
            return Err(context);
        };
        let Some(clock_class) = AnyClass::get(c"AVSampleBufferRenderSynchronizer") else {
            return Err(context);
        };
        let layer: Retained<AnyObject> = unsafe { msg_send![display_class, new] };
        let clock: Retained<AnyObject> = unsafe { msg_send![clock_class, new] };
        let audio: Retained<AnyObject> = unsafe { msg_send![audio_class, new] };
        let video: Retained<AnyObject> = unsafe { msg_send![&*layer, sampleBufferRenderer] };
        unsafe {
            let _: () = msg_send![&*clock, addRenderer: &*audio];
            let _: () = msg_send![&*clock, addRenderer: &*video];
        }
        Ok(Self {
            layer,
            clock,
            audio: Renderer::new(audio),
            video: Renderer::new(video),
            context,
            windows: VecDeque::new(),
            props: None,
            anchor: 0.0,
            running_rate: 0.0,
            loading: true,
            ready: false,
            ended: false,
            failed: false,
            last_progress: None,
            last_item: None,
        })
    }

    pub(super) fn configure(&mut self, props: Props) -> Result<(), String> {
        let already_advanced = props.next.as_ref().is_some_and(|next| {
            self.windows
                .front()
                .is_some_and(|window| window.item.url == next.url)
        });
        if !already_advanced
            && !self
                .windows
                .iter()
                .any(|window| window.item.url == props.current.url)
        {
            let current = Window::open(props.current.clone())?;
            self.windows.clear();
            self.windows.push_back(current);
            self.reset(props.current.origin_seconds + props.current.start_seconds);
        }
        if let Some(next) = props.next.as_ref()
            && !self
                .windows
                .iter()
                .any(|window| window.item.url == next.url)
        {
            self.windows.push_back(Window::open(next.clone())?);
        }
        let gravity = NSString::from_str(match props.resize_mode {
            ResizeMode::Contain => "AVLayerVideoGravityResizeAspect",
            ResizeMode::Cover => "AVLayerVideoGravityResizeAspectFill",
            ResizeMode::Stretch => "AVLayerVideoGravityResize",
        });
        unsafe {
            let _: () = msg_send![&*self.audio.native, setVolume: props.volume.clamp(0.0, 1.0)];
            let _: () = msg_send![&*self.audio.native, setMuted: Bool::new(props.muted)];
            let _: () = msg_send![&*self.layer, setVideoGravity: &*gravity];
        }
        self.props = Some(props);
        Ok(())
    }

    pub(super) fn seek(&mut self, seconds: f64) {
        let Some(props) = self.props.as_ref() else {
            return;
        };
        self.reset((props.current.origin_seconds + seconds).max(0.0));
    }

    fn reset(&mut self, target: f64) {
        self.set_time(0.0, target);
        self.video.flush(target);
        self.audio.flush(target);
        for window in &mut self.windows {
            window.reset(target);
        }
        self.anchor = target;
        self.loading = true;
        self.ready = false;
        self.ended = false;
        self.failed = false;
        self.last_progress = None;
        self.last_item = None;
    }

    pub(super) fn stop(&mut self) {
        self.set_time(0.0, self.time());
    }

    fn time(&self) -> f64 {
        let time: Time = unsafe { msg_send![&*self.clock, currentTime] };
        time.seconds().unwrap_or(self.anchor)
    }

    fn set_time(&mut self, rate: f32, time: f64) {
        unsafe {
            let _: () = msg_send![&*self.clock, setRate: rate, time: Time::at(time)];
        }
        self.running_rate = rate;
    }

    pub(super) fn poll(&mut self) {
        if self.props.is_none() || self.windows.is_empty() || self.failed || self.ended {
            return;
        }
        if let Err(error) = self.tick() {
            self.failed = true;
            self.stop();
            let url = self.current_url();
            emit(&self.context, Event::Error { url, detail: error });
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        let current = self.time();
        let anchor = self.anchor;
        self.audio.fill(&mut self.windows, false, current, anchor)?;
        self.video.fill(&mut self.windows, true, current, anchor)?;
        if let Some(error) = self.audio.error().or_else(|| self.video.error()) {
            return Err(error);
        }
        self.advance(current);
        self.update_transport(current);
        self.report(current);
        Ok(())
    }

    fn advance(&mut self, current: f64) {
        let Some(props) = self.props.as_ref() else {
            return;
        };
        while self.windows.len() > 1 && self.windows[0].end(props.duration_seconds) <= current {
            self.windows.pop_front();
            self.last_progress = None;
        }
    }

    fn update_transport(&mut self, current: f64) {
        let props = self.props.as_ref().expect("props set");
        let limit = self
            .windows
            .back()
            .expect("media loaded")
            .end(props.duration_seconds);
        let available = self
            .audio
            .buffered_until
            .min(self.video.buffered_until)
            .min(limit);
        let remaining = limit - current;
        let threshold = if self.loading {
            RESUME_AHEAD_SECONDS
        } else {
            LOW_WATER_SECONDS
        };
        let buffering = available - current < threshold && remaining > 0.12;
        let near_end = remaining <= 0.01;
        let rate = if props.paused || buffering || near_end {
            0.0
        } else {
            props.rate
        };
        let url = self.current_url();
        if !self.ready && (available > current || near_end) {
            self.ready = true;
            let config = &self.windows[0].samples.video.format;
            if let PacketFormat::Hevc {
                width,
                height,
                aspect,
                ..
            } = config
            {
                let ratio = aspect.map_or(1.0, |(horizontal, vertical)| {
                    f64::from(horizontal) / f64::from(vertical)
                });
                emit(
                    &self.context,
                    Event::Ready {
                        url: url.clone(),
                        width: f64::from(*width) * ratio,
                        height: f64::from(*height),
                    },
                );
            }
        }
        if self.loading != buffering {
            self.loading = buffering;
            emit(
                &self.context,
                Event::Buffer {
                    url: url.clone(),
                    buffering,
                },
            );
        }
        if self.running_rate != rate {
            self.set_time(rate, if near_end { limit } else { current });
        }
        if near_end && self.windows.len() == 1 {
            self.ended = true;
            emit(&self.context, Event::End { url });
        }
    }

    fn report(&mut self, current: f64) {
        if !self.ready || self.ended {
            return;
        }
        let window = self.windows.front().expect("media loaded");
        let url = &window.item.url;
        let elapsed = (current - window.item.origin_seconds).max(0.0);
        let interval = self
            .props
            .as_ref()
            .map_or(250, |props| props.progress_interval_ms.clamp(16, 1000));
        let now = Instant::now();
        if self.last_item.as_ref() != Some(url)
            || self.last_progress.is_none_or(|(reported, last)| {
                elapsed != last
                    && now.duration_since(reported) >= Duration::from_millis(u64::from(interval))
            })
        {
            self.last_progress = Some((now, elapsed));
            self.last_item = Some(url.clone());
            emit(
                &self.context,
                Event::Progress {
                    url: url.clone(),
                    seconds: elapsed,
                },
            );
        }
    }

    fn current_url(&self) -> String {
        self.windows
            .front()
            .map(|window| window.item.url.clone())
            .unwrap_or_default()
    }
}
