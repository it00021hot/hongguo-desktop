use super::{
    active_source::Source, chrome::Chrome, enhancement::Controller, native::VideoSource, prepare,
    transport,
};
use crate::{bootstrap::Session, bridge, features::SessionHandle};
use nsh_core::{element::Spawned, prelude::*};
use std::sync::Arc;

type EpisodeKey = (String, u32);

const PREFETCH_RECHECK_REMAINING_SECS: f64 = 15.0;

struct StagedEpisode {
    series: String,
    episode: u32,
    playback: prepare::Playback,
}

impl StagedEpisode {
    fn matches(&self, series: &str, episode: u32) -> bool {
        transport::reuse_staged(Some((&self.series, self.episode)), series, episode)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Staging {
    playback: Stored<Option<StagedEpisode>>,
    pub(super) layer: Signal<Option<VideoSource>>,
    origin: prepare::PlaybackOrigin,
}

impl Staging {
    pub(super) fn new(origin: prepare::PlaybackOrigin) -> Self {
        Self {
            playback: stored(None),
            layer: signal(None),
            origin,
        }
    }

    pub(super) fn take(
        self,
        session: &Session,
        series: &str,
        episode: u32,
    ) -> Option<prepare::Playback> {
        let selected = self.playback.with(|slot| {
            slot.take_if(|staged| staged.matches(series, episode))
                .map(|staged| staged.playback)
        });
        if selected.is_some() {
            self.layer.set(None);
        }
        let playback = selected.filter(|playback| playback.lease.is_current())?;
        playback.activate_staged(session, self.origin);
        Some(playback)
    }

    pub(super) fn promote(
        self,
        session: SessionHandle,
        source: Source,
        series: &str,
        episode: u32,
    ) {
        let playback = self.playback.with(|slot| {
            slot.as_ref()
                .filter(|staged| staged.matches(series, episode))
                .map(|staged| staged.playback.clone())
        });
        if let Some(playback) = playback.filter(|playback| playback.lease.is_current()) {
            session.with(|session| playback.activate_staged(session, self.origin));
            source.mutate(playback);
        } else {
            self.playback.replace(None);
            self.layer.set(None);
        }
    }

    fn set_prepared(
        self,
        target: EpisodeKey,
        playback: prepare::Playback,
        enhancement: Controller,
    ) {
        let (series, episode) = target;
        let layer = VideoSource::from_playback(&playback);
        self.playback.replace(Some(StagedEpisode {
            series,
            episode,
            playback,
        }));
        let settings = enhancement.settings.get_untracked();
        self.layer.set(
            layer
                .can_overlap_picture(settings.anime4k_on || settings.sharpen_on)
                .then_some(layer),
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct Context {
    pub(super) session: SessionHandle,
    pub(super) source: Source,
    pub(super) selection: Signal<EpisodeKey>,
    pub(super) position: Signal<(f64, f64)>,
    pub(super) definition: Signal<Option<u32>>,
    pub(super) paused: Signal<bool>,
    pub(super) pending_seek: Signal<Option<f64>>,
    pub(super) comments_open: Signal<bool>,
    pub(super) download_open: Signal<bool>,
    pub(super) play_allowed: Memo<bool>,
    pub(super) chrome: Chrome,
    pub(super) enhancement: Controller,
}

impl Context {
    fn next_episode(self) -> Option<u32> {
        self.source
            .with(|source| source.and_then(|source| source.next_episode))
    }

    fn handoff_allowed(self) -> bool {
        !self.chrome.silent_handoff()
            && !self.source.loading()
            && !self.paused.get()
            && self.pending_seek.get().is_none()
            && !self.comments_open.get()
            && !self.download_open.get()
            && self.play_allowed.get()
            && self
                .session
                .with(|session| session.state.settings().auto_next_episode)
    }
}

pub(super) fn bind(context: Context, staging: Staging, auto_next: impl Fn() + 'static) {
    bind_prefetch(context, staging.origin);
    bind_preparation(context, staging);
    bind_handoff(context, staging, auto_next);
}

fn bind_prefetch(context: Context, origin: prepare::PlaybackOrigin) {
    let armed = stored(None::<EpisodeKey>);
    effect(move || {
        let (series, episode) = context.selection.get();
        let (at, duration) = context.position.get();
        if context.source.loading()
            || context.paused.get()
            || duration <= 0.0
            || duration - at > PREFETCH_RECHECK_REMAINING_SECS
        {
            return;
        }
        let Some(next) = context.next_episode() else {
            return;
        };
        let key = (series.clone(), next);
        if armed.with(|armed| armed.as_ref() == Some(&key)) {
            return;
        }
        armed.replace(Some(key));
        let state = context.session.with(|session| session.state.clone());
        hongguo_service::play_service::schedule_following_episodes(
            &state, &series, episode, origin,
        );
    });
}

fn bind_preparation(context: Context, staging: Staging) {
    let owner = Owner::current();
    let armed = stored(None::<EpisodeKey>);
    let preparing = stored(None::<Spawned<()>>);
    effect(move || {
        if !context.handoff_allowed() {
            return;
        }
        let origin = context.selection.get();
        let (at, duration) = context.position.get();
        let remaining = duration - at;
        let Some(next_episode) = context.next_episode() else {
            return;
        };
        let target = (origin.0.clone(), next_episode);
        let already = armed.with(|slot| slot.as_ref() == Some(&target));
        if !transport::should_stage_next(remaining, true, already) {
            return;
        }
        armed.replace(Some(target.clone()));
        if let Some(task) = preparing.replace(None) {
            task.cancel();
        }
        let definition = context.definition.get();
        let session = context.session.with(|session| session.clone());
        log::info!(
            "[Player] stageNext series={} current={} next={} remaining={remaining:.2}s",
            origin.0,
            origin.1,
            next_episode
        );
        let task = owner.run(move || {
            spawn(prepare_staged(
                context, staging, session, origin, target, definition,
            ))
        });
        preparing.replace(Some(task));
    });
}

async fn prepare_staged(
    context: Context,
    staging: Staging,
    session: Arc<Session>,
    origin: EpisodeKey,
    target: EpisodeKey,
    definition: Option<u32>,
) {
    let prepared = bridge::request(prepare::prepare(
        session,
        target.0.clone(),
        target.1,
        definition,
        false,
        None,
        prepare::PlaybackIntent::StageNext(staging.origin),
    ))
    .await;
    if context.selection.get_untracked() != origin {
        log::info!(
            "[Player] stageNext discarded series={} next={} reason=selectionChanged",
            target.0,
            target.1
        );
        return;
    }
    match prepared {
        Ok(playback) => {
            log::info!(
                "[Player] stageNext ready series={} next={}",
                target.0,
                target.1
            );
            staging.set_prepared(target, playback, context.enhancement);
        }
        Err(error) => log::warn!(
            "[Player] stageNext failed series={} next={}: {error}",
            target.0,
            target.1
        ),
    }
}

fn bind_handoff(context: Context, staging: Staging, auto_next: impl Fn() + 'static) {
    effect(move || {
        if !context.handoff_allowed() {
            return;
        }
        let (at, duration) = context.position.get();
        if transport::should_hold_outgoing(duration - at, duration, true)
            && staging.layer.with(Option::is_some)
            && context.next_episode().is_some()
        {
            auto_next();
        }
    });
}
