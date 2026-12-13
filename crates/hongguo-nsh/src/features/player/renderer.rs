mod pixel;
mod segmented;
use nsh_core::prelude::*;
pub(super) use segmented::Segmented;

type SeekRouter = Stored<Option<std::rc::Rc<dyn Fn(f64)>>>;

#[derive(Clone, Copy)]
pub(super) struct Control {
    reference: ElementRef,
    source: Stored<String>,
    pending: Signal<Option<String>>,
    pixel: Signal<bool>,
    seek_router: SeekRouter,
}

impl Control {
    pub(super) fn uses_frames(self) -> bool {
        self.pixel.get()
    }

    pub fn new() -> Self {
        Self {
            reference: element_ref(),
            source: stored(uuid::Uuid::new_v4().to_string()),
            pending: signal(None),
            pixel: signal(false),
            seek_router: stored(None),
        }
    }

    pub fn seek(self, seconds: f64) {
        if let Some(router) = self.seek_router.get() {
            router(seconds);
            return;
        }
        if !self.pixel.get_untracked() {
            self.reference.seek(seconds);
            return;
        }
        let mut request = hongguo_nsh_video_api::Seek::default();
        request.source_id = self.source.get();
        request.request_id = uuid::Uuid::new_v4().to_string();
        request.position_ms = (seconds * 1000.0).round() as u64;
        self.pending.set(Some(request.request_id.clone()));
        self.reference.command(
            hongguo_nsh_video_api::SEEK_COMMAND,
            serde_json::to_value(request).expect("typed video seek"),
        );
    }
}

pub(super) const fn pixel_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "windows",
        target_os = "android"
    ))
}

#[derive(Clone)]
pub(super) struct State {
    pub url: String,
    pub segmented: Option<Segmented>,
    pub native_path: Option<String>,
    pub local_started: Option<std::time::Instant>,
    pub frame_source: Option<String>,
    pub codec_extension: Option<std::rc::Rc<dyn Fn() -> Result<String, String>>>,
    pub control: Control,
    pub rate: Memo<f32>,
    pub interval: Memo<f32>,
    pub volume: Signal<f32>,
    pub muted: Memo<bool>,
    pub opacity: Memo<f32>,
    pub motion: Motion,
    pub paused: Memo<bool>,
    pub active: Memo<bool>,
    pub resize_mode: Memo<hongguo_nsh_video_api::ResizeMode>,
}

pub(super) struct Callbacks {
    pub load: Box<dyn Fn(&VideoInfo)>,
    pub progress: Box<dyn Fn(&VideoProgress)>,
    pub buffer: Box<dyn Fn(&bool)>,
    pub error: Box<dyn Fn(&str)>,
    pub end: Box<dyn Fn()>,
}

pub(super) fn mount(state: State, callbacks: Callbacks) -> View {
    if let Some(episode) = state.segmented.clone() {
        return segmented::mount(state, callbacks, episode);
    }
    mount_source(state, callbacks)
}

fn mount_source(state: State, callbacks: Callbacks) -> View {
    let frame_url = signal(state.frame_source.clone());
    let direct = signal(state.native_path.is_some());
    let state = stored(state);
    let callbacks = stored(std::rc::Rc::new(callbacks));
    if let Some(enhancement) = crate::features::player::enhancement::Controller::current() {
        effect(move || {
            let settings = enhancement.settings.get();
            if (!settings.anime4k_on && !settings.sharpen_on) || frame_url.get_untracked().is_some()
            {
                return;
            }
            let result = state
                .get()
                .codec_extension
                .ok_or_else(|| "no codec extension for this native video format".to_string())
                .and_then(|enable| enable());
            match result {
                Ok(url) => frame_url.set(Some(url)),
                Err(detail) => {
                    log::warn!(
                        "[NSH enhancement] native Video cannot process this source: {detail}"
                    );
                    enhancement
                        .phase
                        .set(hongguo_nsh_video_api::EnhancementPhase::Error);
                    enhancement
                        .message
                        .set(crate::i18n::tr("player.enhanceErrGeneric"));
                }
            }
        });
    }
    view().flex_1().child(each(
        move || {
            let frames = frame_url.get();
            let native_file = frames.is_none() && direct.get();
            vec![(frames, native_file)]
        },
        Clone::clone,
        move |source, _| {
            let mut state = state.get();
            let (frames, native_file) = source.get_untracked();
            state.frame_source = frames;
            if pixel_supported() && state.frame_source.is_some() {
                pixel::mount(state, forward(callbacks))
            } else {
                mount_native(state, callbacks, frame_url, native_file.then_some(direct))
            }
        },
    ))
}

fn forward(callbacks: Stored<std::rc::Rc<Callbacks>>) -> Callbacks {
    Callbacks {
        load: Box::new(move |info| (callbacks.get().load)(info)),
        progress: Box::new(move |info| (callbacks.get().progress)(info)),
        buffer: Box::new(move |buffering| (callbacks.get().buffer)(buffering)),
        error: Box::new(move |error| (callbacks.get().error)(error)),
        end: Box::new(move || (callbacks.get().end)()),
    }
}

fn mount_native(
    state: State,
    callbacks: Stored<std::rc::Rc<Callbacks>>,
    frame_url: Signal<Option<String>>,
    direct: Option<Signal<bool>>,
) -> View {
    state.control.pixel.set(false);
    let media = direct.and(state.native_path).unwrap_or(state.url);
    let owner = Owner::current();
    let opened = stored(false);
    let local_started = state.local_started;
    let extension = state.codec_extension;
    let can_recover_video = cfg!(target_os = "windows") && extension.is_some();
    let is_current = move || {
        owner.is_live()
            && frame_url.get_untracked().is_none()
            && direct.is_none_or(|file| file.get_untracked())
    };
    let fallback = move |error: &str| {
        if !is_current() {
            return;
        }
        if let Some(direct) = direct.filter(|_| !opened.get()) {
            log::debug!("[Local video] native file open failed; retrying via range source");
            direct.set(false);
            return;
        }
        if let Some(extension) = &extension
            && !is_network_error(error)
        {
            match extension() {
                Ok(url) => {
                    log::info!("[Player] native video unavailable, switching to codec extension");
                    frame_url.set(Some(url));
                }
                Err(detail) => (callbacks.get().error)(&detail),
            }
        } else {
            (callbacks.get().error)(error);
        }
    };
    let missing_picture = fallback.clone();
    view().flex_1().child(
        video(media)
            .flex_1()
            .element_ref(&state.control.reference)
            .controls(false)
            .audio_session(|| nsh_core::AudioSession::Playback)
            .object_fit(move || match state.resize_mode.get() {
                hongguo_nsh_video_api::ResizeMode::Contain => nsh_core::ResizeMode::Contain,
                hongguo_nsh_video_api::ResizeMode::Cover => nsh_core::ResizeMode::Cover,
                hongguo_nsh_video_api::ResizeMode::Stretch => nsh_core::ResizeMode::Stretch,
            })
            .rate(state.rate)
            .progress_interval(state.interval)
            .volume(state.volume)
            .muted(state.muted)
            .opacity(state.opacity)
            .bind_motion(&state.motion)
            .transition_opacity()
            .duration(move || {
                if reduce_motion() {
                    0.0
                } else {
                    crate::ui::motion::PLAYER_CROSSFADE_MS
                }
            })
            .ease_out()
            .paused(state.paused)
            .on_load_start(move |_: &()| {
                if let Some(started) = local_started {
                    let mode = if direct.is_some() { "file" } else { "range" };
                    log::info!(
                        "[Local video] stage=native_open mode={mode} millis={}",
                        started.elapsed().as_millis()
                    );
                }
            })
            .on_load(move |info: &VideoInfo| {
                if !is_current() {
                    return;
                }
                // MediaEngine can load the audio track without exposing a picture.
                if can_recover_video && (info.size.width.0 <= 0 || info.size.height.0 <= 0) {
                    missing_picture("native video has no picture dimensions");
                    return;
                }
                opened.replace(true);
                (callbacks.get().load)(info);
            })
            .on_progress(move |info: &VideoProgress| {
                if is_current() {
                    (callbacks.get().progress)(info);
                }
            })
            .on_buffer(move |buffering: &bool| {
                if is_current() {
                    (callbacks.get().buffer)(buffering);
                }
            })
            .on_error(fallback)
            .on_end(move || {
                if is_current() {
                    (callbacks.get().end)();
                }
            }),
    )
}

fn is_network_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("network")
        || lower.contains("connection")
        || lower.contains("offline")
}
