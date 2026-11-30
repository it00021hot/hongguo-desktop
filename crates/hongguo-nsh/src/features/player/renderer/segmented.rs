use std::{rc::Rc, sync::Arc};

use hongguo_common::{AppError, AppResult};
use hongguo_service::play_service::online::SegmentedEpisode;
use nsh_core::prelude::*;

use super::{Callbacks, State, mount_native};
use crate::{bootstrap::Session, bridge, media::MediaLease};

const PREFETCH_AHEAD_SECONDS: f64 = 6.0;
const SWITCH_EPSILON_SECONDS: f64 = 0.015;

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
    next_at: Option<f64>,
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
        let initial = load(&session, &episode, target).await?;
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

async fn load(session: &Session, episode: &SegmentedEpisode, target: f64) -> AppResult<Window> {
    let window = episode.window(target).await?;
    let lease = session
        .media
        .segment(window.bytes)
        .map_err(AppError::Media)?;
    log::info!(
        "[Segment playback] target={target:.3}s origin={:.3}s next={:?}",
        window.origin,
        window.next_at
    );
    Ok(Window {
        lease: Arc::new(lease),
        origin: window.origin,
        target,
        next_at: window.next_at,
    })
}

#[derive(Clone, Copy)]
struct Windows {
    current: Signal<Window>,
    awaiting: Signal<Option<f64>>,
    prepared: Signal<Option<Window>>,
    prepared_loaded: Stored<Option<String>>,
    active_reference: Stored<Option<(String, ElementRef)>>,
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
            active_reference: stored(None),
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
        if target >= current.target && target < end {
            if self.awaiting.get_untracked().is_some() {
                self.cancel();
            }
            if let Some((_, reference)) = self
                .active_reference
                .get()
                .filter(|(url, _)| url == current.lease.url())
            {
                reference.seek(target - current.origin);
            } else {
                self.request(target, true);
            }
        } else {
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
        self.fetching.replace(Some(target));
        if let Some(previous) = self.job.replace(None) {
            previous.cancel();
        }
        let episode = self.episode.get();
        let owner = Owner::current();
        let job = spawn(async move {
            let result =
                bridge::request(
                    async move { load(&episode.session, &episode.episode, target).await },
                )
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
            let mut state = state.get();
            let window = mounted.get_untracked();
            let origin = window.origin;
            let target = window.target;
            let next_at = window.next_at;
            let reference = element_ref();
            state.control.reference = reference;
            let ready = signal(false);
            let prefetched = stored(false);
            let first_progress = stored(true);
            let key = stored(window.lease.url().to_owned());
            let is_current = move || windows.current.get_untracked().lease.url() == key.get();
            let active = computed(move || windows.current.get().lease.url() == key.get());
            effect(move || {
                if active.get() {
                    windows
                        .active_reference
                        .replace(Some((key.get(), reference)));
                }
            });
            state.url = key.get();
            state.segmented = None;
            state.codec_extension = None;
            let pause = state.paused;
            state.paused = computed(move || {
                !active.get() || pause.get() || !ready.get() || windows.awaiting.get().is_some()
            });
            let muted = state.muted;
            state.muted = computed(move || !active.get() || muted.get() || !ready.get());
            view()
                .absolute()
                .inset_0()
                .opacity(move || if active.get() { 1.0_f32 } else { 0.0_f32 })
                .child(mount_native(
                    state,
                    stored(Rc::new(Callbacks {
                        load: Box::new(move |info| {
                            if target - origin > SWITCH_EPSILON_SECONDS {
                                reference.seek((target - origin).max(0.0));
                            }
                            ready.set(true);
                            if !is_current() {
                                windows.ready(&key.get());
                            } else if !outer_loaded.replace(true) {
                                (windows.callbacks.get().load)(&VideoInfo {
                                    duration: duration as f32,
                                    size: info.size,
                                });
                            }
                        }),
                        progress: Box::new(move |progress| {
                            if !is_current()
                                || !ready.get_untracked()
                                || windows.awaiting.get_untracked().is_some()
                            {
                                return;
                            }
                            let position =
                                (origin + f64::from(progress.current_time)).min(duration);
                            // The startup seek can emit a stale native zero event.
                            if first_progress.get() && position + 0.08 < target && target > origin {
                                return;
                            }
                            first_progress.replace(false);
                            if let Some(next) = next_at {
                                let left = next - position;
                                if left <= SWITCH_EPSILON_SECONDS {
                                    windows.request(next, true);
                                    return;
                                }
                                if left <= PREFETCH_AHEAD_SECONDS && !prefetched.replace(true) {
                                    windows.request(next, false);
                                }
                            }
                            (windows.callbacks.get().progress)(&VideoProgress {
                                current_time: position as f32,
                                duration: duration as f32,
                            });
                        }),
                        buffer: Box::new(move |buffering| {
                            if is_current() && windows.awaiting.get_untracked().is_none() {
                                (windows.callbacks.get().buffer)(buffering);
                            }
                        }),
                        error: Box::new(move |error| {
                            windows.reject(&key.get(), error);
                        }),
                        end: Box::new(move || {
                            if !is_current() || windows.awaiting.get_untracked().is_some() {
                                return;
                            }
                            if let Some(next) = next_at {
                                windows.request(next, true);
                            } else {
                                (windows.callbacks.get().end)();
                            }
                        }),
                    })),
                    signal(None),
                    None,
                ))
        },
    ))
}
