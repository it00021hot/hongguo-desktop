use std::{rc::Rc, sync::Arc};

use hongguo_common::{AppError, AppResult};
use hongguo_service::play_service::online::SegmentedEpisode;
use nsh_core::prelude::*;

use super::{Callbacks, Control, State, mount_native};
use crate::{bootstrap::Session, bridge, media::MediaLease};

const PREFETCH_AHEAD_SECONDS: f64 = 6.0;
const SWITCH_EPSILON_SECONDS: f64 = 0.015;
const END_PROGRESS_REPORT_WINDOW: f64 = 2.0;
const WARMUP_MEDIA_SECONDS: f64 = 1.5;
const INITIAL_STARTUP_LEAD_SECONDS: f64 = 0.06;
const MAX_STARTUP_LEAD_SECONDS: f64 = 0.3;

#[path = "segment_queue.rs"]
mod queue;

#[derive(Clone)]
pub(in crate::features::player) struct Segmented {
    session: Arc<Session>,
    episode: Arc<SegmentedEpisode>,
    initial: Window,
}

#[derive(Clone)]
struct Window {
    lease: Arc<MediaLease>,
    origin: f64,
    target: f64,
    start: f64,
    next_at: Option<f64>,
    playable_end: f64,
}

impl PartialEq for Window {
    fn eq(&self, other: &Self) -> bool {
        self.lease.url() == other.lease.url()
    }
}

impl Segmented {
    pub(in crate::features::player) async fn open(
        session: Arc<Session>,
        vid: &str,
        definition: u32,
        resume_at: f64,
    ) -> AppResult<Self> {
        let episode = Arc::new(SegmentedEpisode::open(&session.state, vid, definition).await?);
        let target = if resume_at.is_finite() && resume_at > 0.0 && resume_at < episode.duration() {
            resume_at
        } else {
            0.0
        };
        let initial = load(&session, &episode, target, false).await?;
        Ok(Self {
            session,
            episode,
            initial,
        })
    }

    pub(in crate::features::player) fn initial_lease(&self) -> Arc<MediaLease> {
        self.initial.lease.clone()
    }

    pub(in crate::features::player) fn duration(&self) -> f64 {
        self.episode.duration()
    }
}

async fn load(
    session: &Session,
    episode: &SegmentedEpisode,
    target: f64,
    warm: bool,
) -> AppResult<Window> {
    let start = if cfg!(target_os = "windows") && warm {
        (target - WARMUP_MEDIA_SECONDS).max(0.0)
    } else {
        target
    };
    let window = if start < target {
        episode.overlapping_window(target, start).await?
    } else {
        episode.window(target).await?
    };
    let lease = session
        .media
        .segment(window.bytes)
        .map_err(AppError::Media)?;
    if cfg!(target_os = "windows") {
        lease
            .prepare_codec_extension((target - window.origin).max(0.0))
            .map_err(AppError::Media)?;
    }
    log::info!(
        "[Segment playback] target={target:.3}s origin={:.3}s next={:?}",
        window.origin,
        window.next_at
    );
    Ok(Window {
        lease: Arc::new(lease),
        origin: window.origin,
        target,
        start: start.max(window.origin),
        next_at: window.next_at,
        playable_end: window.playable_end,
    })
}

#[derive(Clone, Copy)]
struct Windows {
    current: Signal<Window>,
    awaiting: Signal<Option<f64>>,
    prepared: Signal<Option<Window>>,
    prepared_loaded: Stored<Option<String>>,
    warming: Signal<Option<String>>,
    active_position: Stored<Option<f64>>,
    warm_position: Stored<Option<f64>>,
    startup_lead: Stored<f64>,
    active_control: Stored<Option<(String, Control)>>,
    generation: Stored<u64>,
    fetching: Stored<Option<f64>>,
    job: Stored<Option<nsh_core::element::Spawned<()>>>,
    episode: Stored<Segmented>,
    callbacks: Stored<Rc<Callbacks>>,
}

impl Windows {
    fn new(episode: Segmented, callbacks: Callbacks) -> Self {
        Self {
            current: signal(episode.initial.clone()),
            awaiting: signal(None),
            prepared: signal(None),
            prepared_loaded: stored(None),
            warming: signal(None),
            active_position: stored(None),
            warm_position: stored(None),
            startup_lead: stored(INITIAL_STARTUP_LEAD_SECONDS),
            active_control: stored(None),
            generation: stored(0),
            fetching: stored(None),
            job: stored(None),
            episode: stored(episode),
            callbacks: stored(Rc::new(callbacks)),
        }
    }

    fn seek(self, target: f64) {
        let current = self.current.get_untracked();
        let end = current.next_at.unwrap_or(self.episode.get().duration());
        if target >= current.origin && target < end {
            if self.awaiting.get_untracked().is_some() || cfg!(target_os = "windows") {
                self.cancel();
                self.prepared.set(None);
            }
            if let Some((_, control)) = self
                .active_control
                .get()
                .filter(|(url, _)| url == current.lease.url())
            {
                control.seek(target - current.origin);
            } else {
                self.request(target, true);
            }
        } else {
            if cfg!(target_os = "windows") {
                self.cancel();
                self.prepared.set(None);
            }
            self.request(target, true);
        }
    }

    fn request(self, target: f64, urgent: bool) {
        if urgent {
            self.awaiting.set(Some(target));
        }
        if let Some(window) = self
            .prepared
            .get_untracked()
            .filter(|window| window.target == target)
        {
            if urgent && self.prepared_loaded.get().as_deref() == Some(window.lease.url()) {
                self.show(window);
            }
            return;
        }
        if self.fetching.get() == Some(target) {
            return;
        }
        let generation = self.generation.get().wrapping_add(1);
        self.generation.replace(generation);
        self.prepared.set(None);
        self.prepared_loaded.replace(None);
        self.warming.set(None);
        self.warm_position.replace(None);
        self.fetching.replace(Some(target));
        if let Some(previous) = self.job.replace(None) {
            previous.cancel();
        }
        let episode = self.episode.get();
        let owner = Owner::current();
        let job = spawn(async move {
            let result = bridge::request(async move {
                load(&episode.session, &episode.episode, target, !urgent).await
            })
            .await;
            if !owner.is_live() || self.generation.get() != generation {
                return;
            }
            self.fetching.replace(None);
            let requested = self.awaiting.get_untracked();
            match result {
                Ok(window) => {
                    self.prepared.set(Some(window));
                }
                Err(error) if requested == Some(target) => {
                    self.awaiting.set(None);
                    (self.callbacks.get().error)(error.text().as_str());
                }
                Err(_) => {}
            }
        });
        self.job.replace(Some(job));
    }

    fn show(self, window: Window) {
        log::debug!(
            "[Segment playback] activate warm window target={:.3}s",
            window.target
        );
        batch(|| {
            self.current.set(window);
            self.prepared.set(None);
            self.prepared_loaded.replace(None);
            self.warming.set(None);
            self.warm_position.replace(None);
            self.awaiting.set(None);
        });
    }

    fn ready(self, url: &str) {
        let Some(window) = self
            .prepared
            .get_untracked()
            .filter(|window| window.lease.url() == url)
        else {
            return;
        };
        self.prepared_loaded.replace(Some(url.to_owned()));
        if self.awaiting.get_untracked() == Some(window.target) {
            self.show(window);
        }
    }

    fn progress(self, position: f64) {
        (self.callbacks.get().progress)(&VideoProgress {
            current_time: position as f32,
            duration: self.episode.get().duration() as f32,
        });
    }

    fn handoff(self, rate: f64) -> bool {
        let (Some(next), Some(active), Some(incoming)) = (
            self.prepared.get_untracked(),
            self.active_position.get(),
            self.warm_position.get(),
        ) else {
            return false;
        };
        if active + SWITCH_EPSILON_SECONDS < next.target || incoming < next.target {
            return false;
        }
        log::debug!(
            "[Segment playback] overlap handoff target={:.3}s outgoing={active:.3}s incoming={incoming:.3}s",
            next.target
        );
        if rate.is_finite() && rate > 0.0 {
            let phase = (incoming - active) / rate;
            if phase.abs() < MAX_STARTUP_LEAD_SECONDS {
                let lead =
                    (self.startup_lead.get() - phase * 0.5).clamp(0.0, MAX_STARTUP_LEAD_SECONDS);
                self.startup_lead.replace(lead);
            }
        }
        self.show(next);
        self.active_position.replace(Some(incoming));
        self.progress(incoming);
        true
    }

    fn reject(self, url: &str, error: &str) {
        if self.current.get_untracked().lease.url() == url {
            (self.callbacks.get().error)(error);
            return;
        }
        if let Some(window) = self
            .prepared
            .get_untracked()
            .filter(|window| window.lease.url() == url)
        {
            self.prepared.set(None);
            self.prepared_loaded.replace(None);
            self.warming.set(None);
            self.warm_position.replace(None);
            if self.awaiting.get_untracked() == Some(window.target) {
                self.awaiting.set(None);
                (self.callbacks.get().error)(error);
            }
        }
    }

    fn cancel(self) {
        self.generation
            .replace(self.generation.get().wrapping_add(1));
        if let Some(previous) = self.job.replace(None) {
            previous.cancel();
        }
        self.awaiting.set(None);
        self.fetching.replace(None);
        self.warming.set(None);
        self.warm_position.replace(None);
    }
}

pub(super) fn mount(state: State, callbacks: Callbacks, episode: Segmented) -> View {
    let duration = episode.duration();
    let windows = Windows::new(episode, callbacks);
    if cfg!(target_os = "macos") {
        return queue::mount(state, windows, duration);
    }
    state
        .control
        .seek_router
        .replace(Some(Rc::new(move |at| windows.seek(at))));
    let outer_loaded = stored(false);
    let state = stored(state);
    view().relative().flex_1().child(each(
        move || {
            let current = windows.current.get();
            let prepared = windows.prepared.get();
            prepared
                .into_iter()
                .chain(std::iter::once(current))
                .collect::<Vec<_>>()
        },
        |window| window.lease.url().to_owned(),
        move |mounted, _| {
            let owner = Owner::current();
            let mut state = state.get();
            let window = mounted.get_untracked();
            let origin = window.origin;
            let start = window.start;
            let next_at = window.next_at;
            let playable_end = window.playable_end;
            let parent = state.control;
            let control = Control::new();
            state.control = control;
            let ready = signal(false);
            let prefetched = stored(None::<u64>);
            let last_position = stored(None::<f64>);
            let target = window.target;
            let key = stored(window.lease.url().to_owned());
            let is_current = move || windows.current.get_untracked().lease.url() == key.get();
            let active = computed(move || windows.current.get().lease.url() == key.get());
            effect(move || {
                if active.get() {
                    windows.active_control.replace(Some((key.get(), control)));
                    parent.pixel.set(control.uses_frames());
                } else if control.uses_frames() {
                    // A hidden Windows frame surface cannot emit Load until promoted.
                    windows.ready(&key.get());
                }
            });
            state.url = key.get();
            state.segmented = None;
            state.frame_source = window.lease.frame_source();
            let lease = window.lease;
            state.codec_extension = if lease.supports_codec_extension {
                Some(Rc::new(move || {
                    // Hidden native warmup can run before the actual switch point.
                    let position = if is_current() {
                        last_position.get().unwrap_or(target)
                    } else {
                        target
                    };
                    lease.enable_codec_extension((position - origin).max(0.0))
                }))
            } else {
                None
            };
            let player_active = state.active;
            state.active = computed(move || player_active.get() && active.get());
            let pause = state.paused;
            let progress_interval = state.interval;
            let rate = state.rate;
            if cfg!(target_os = "windows") {
                state.interval = computed(move || progress_interval.get().min(24.0));
            }
            state.paused = computed(move || {
                pause.get()
                    || !ready.get()
                    || if active.get() {
                        windows.awaiting.get().is_some()
                    } else {
                        windows.warming.get().as_deref() != Some(key.get().as_str())
                    }
            });
            let muted = state.muted;
            state.muted = computed(move || !active.get() || muted.get() || !ready.get());
            view()
                .absolute()
                .inset_0()
                .opacity(move || if active.get() { 1.0_f32 } else { 0.0_f32 })
                .child(mount_window(
                    state,
                    Callbacks {
                        load: Box::new(move |info| {
                            if !owner.is_live() {
                                return;
                            }
                            if !control.pixel.get_untracked() && start - origin > SWITCH_EPSILON_SECONDS {
                                control.seek((start - origin).max(0.0));
                            }
                            ready.set(true);
                            if is_current() && !outer_loaded.replace(true) {
                                (windows.callbacks.get().load)(&VideoInfo {
                                    duration: duration as f32,
                                    size: info.size,
                                });
                            } else if !is_current() {
                                windows.ready(&key.get());
                            }
                        }),
                        progress: Box::new(move |progress| {
                            if !owner.is_live() || !ready.get_untracked() {
                                return;
                            }
                            let position =
                                (origin + f64::from(progress.current_time)).min(duration);
                            // The startup seek can emit a stale native zero event.
                            if last_position.get().is_none() && position + 0.08 < start && start > origin {
                                return;
                            }
                            last_position.replace(Some(position));
                            if !is_current() {
                                if windows.warming.get_untracked().as_deref() == Some(key.get().as_str()) {
                                    windows.warm_position.replace(Some(position));
                                    if !pause.get_untracked() {
                                        let _ = windows.handoff(f64::from(rate.get_untracked()));
                                    }
                                }
                                return;
                            }
                            if windows.awaiting.get_untracked().is_some() {
                                return;
                            }
                            if let Some(next) = next_at {
                                let left = next - position;
                                if left <= 0.0 && !pause.get_untracked()
                                    && let Some(prepared) = windows.prepared.get_untracked()
                                    && prepared.target == next
                                    && prepared.lease.frame_source().is_some()
                                {
                                    windows.show(prepared);
                                    return;
                                }
                                if !cfg!(target_os = "windows") && left <= SWITCH_EPSILON_SECONDS && !pause.get_untracked() {
                                    windows.request(next, true);
                                    return;
                                }
                                if left <= PREFETCH_AHEAD_SECONDS
                                    && prefetched.get() != Some(windows.generation.get())
                                {
                                    windows.request(next, false);
                                    prefetched.replace(Some(windows.generation.get()));
                                }
                                if cfg!(target_os = "windows") && !pause.get_untracked() {
                                    windows.active_position.replace(Some(position));
                                    if let Some(prepared) = windows.prepared.get_untracked()
                                        && prepared.start < prepared.target
                                        && position >= prepared.start
                                            - windows.startup_lead.get() * f64::from(rate.get_untracked())
                                        && windows.prepared_loaded.get().as_deref() == Some(prepared.lease.url())
                                        && windows.warming.get_untracked().is_none()
                                    {
                                        windows.warming.set(Some(prepared.lease.url().to_owned()));
                                    }
                                    // The promotion can dispose this outgoing layer immediately.
                                    if windows.handoff(f64::from(rate.get_untracked())) {
                                        return;
                                    }
                                }
                            }
                            windows.progress(position);
                        }),
                        buffer: Box::new(move |buffering| {
                            if owner.is_live() && is_current() && windows.awaiting.get_untracked().is_none() {
                                (windows.callbacks.get().buffer)(buffering);
                            }
                        }),
                        error: Box::new(move |error| {
                            if owner.is_live() {
                                windows.reject(&key.get(), error);
                            }
                        }),
                        end: Box::new(move || {
                            if !owner.is_live() || !is_current() || windows.awaiting.get_untracked().is_some() {
                                return;
                            }
                            let expected_end = playable_end;
                            let tolerance = f64::from(progress_interval.get_untracked())
                                * f64::from(rate.get_untracked())
                                / 1000.0
                                * END_PROGRESS_REPORT_WINDOW;
                            if last_position.get().is_none_or(|position| {
                                expected_end - position > tolerance
                            }) {
                                log::warn!(
                                    "[Segment playback] early end origin={origin:.3}s last={:?} expected={expected_end:.3}s",
                                    last_position.get()
                                );
                                windows.reject(&key.get(), &crate::i18n::tr("nsh.playbackFailed"));
                                return;
                            }
                            if let Some(next) = next_at {
                                if cfg!(target_os = "windows")
                                    && windows.warm_position.get().is_some_and(|position| position >= next)
                                {
                                    windows.active_position.replace(Some(playable_end));
                                    let _ = windows.handoff(f64::from(rate.get_untracked()));
                                    return;
                                }
                                if cfg!(target_os = "windows") {
                                    windows.cancel();
                                    windows.prepared.set(None);
                                    if playable_end >= duration {
                                        (windows.callbacks.get().end)();
                                    } else {
                                        windows.request(playable_end, true);
                                    }
                                } else {
                                    windows.request(next, true);
                                }
                            } else {
                                (windows.callbacks.get().end)();
                            }
                        }),
                    },
                ))
        },
    ))
}

fn mount_window(state: State, callbacks: Callbacks) -> View {
    if cfg!(target_os = "windows") {
        super::mount_source(state, callbacks)
    } else {
        mount_native(state, stored(Rc::new(callbacks)), signal(None), None)
    }
}
