use super::{error_state, local_video::Playlist, next_episode::Staging, prepare};
use crate::{bridge, features::SessionHandle};
use nsh_core::prelude::*;

pub(super) type Source = Resource<prepare::Playback, bridge::Failure>;

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub(super) selection: Signal<(String, u32)>,
    pub(super) origin: prepare::PlaybackOrigin,
    pub(super) definition: Signal<Option<u32>>,
    pub(super) reset_definition: Signal<bool>,
    pub(super) pending_seek: Signal<Option<f64>>,
}

#[derive(Clone, Copy)]
pub(super) struct ActiveSource {
    pub(super) resource: Source,
    request: Request,
    force_reload: Stored<bool>,
}

impl ActiveSource {
    pub(super) fn new(
        session: SessionHandle,
        request: Request,
        staging: Staging,
        files: Option<Stored<Playlist>>,
    ) -> Self {
        let force_reload = stored(false);
        let resource = resource(
            move || {
                Some((
                    request.selection.get(),
                    request.definition.get(),
                    request.reset_definition.get(),
                ))
            },
            move |((id, episode), definition, reset_definition), _| {
                let session = session.with(|session| session.clone());
                let start_position = request.pending_seek.get_untracked();
                let reload = force_reload.replace(false);
                if let Some(files) = files {
                    let target = files.with(|files| {
                        (
                            files.path(episode).map(std::path::Path::to_path_buf),
                            files.adjacent(episode, 1),
                        )
                    });
                    return bridge::request(async move {
                        let path = target.0.ok_or_else(|| {
                            hongguo_common::AppError::NotFound("local video".into())
                        })?;
                        prepare::prepare_file(
                            session,
                            path,
                            episode,
                            target.1,
                            start_position.unwrap_or_default(),
                        )
                        .await
                    });
                }
                let staged = staging.take(&session, &id, episode);
                if !reload && let Some(playback) = staged {
                    return bridge::request(async move { Ok(playback) });
                }
                let intent = if reload {
                    prepare::PlaybackIntent::Reload(request.origin)
                } else {
                    prepare::PlaybackIntent::Active(request.origin)
                };
                bridge::request(prepare::prepare(
                    session,
                    id,
                    episode,
                    definition,
                    reset_definition,
                    start_position,
                    intent,
                ))
            },
        );
        Self {
            resource,
            request,
            force_reload,
        }
    }

    pub(super) fn retry(self, position: Signal<(f64, f64)>) {
        let failure = self.resource.error();
        error_state::retry(failure.as_ref(), || {
            let reload = failure
                .as_ref()
                .is_none_or(|error| !error.is_empty_response());
            let current = self
                .with_selected(|playback| {
                    if reload
                        && playback.online
                        && let Some(history) = playback.history()
                    {
                        hongguo_service::play_service::online::invalidate_stream(
                            &history.vid,
                            playback.active_definition,
                        );
                    }
                })
                .is_some();
            self.request
                .pending_seek
                .set(current.then(|| position.get_untracked().0));
            self.force_reload.replace(reload);
            self.resource.refetch();
        });
    }

    pub(super) fn bind_resume(
        self,
        session: SessionHandle,
        play_allowed: Memo<bool>,
    ) -> impl Fn() -> bool + Copy {
        let last_reacquired = stored(None::<String>);
        let reacquire_expired = move || self.reacquire_expired(play_allowed, last_reacquired);
        effect(move || {
            if !play_allowed.get() {
                return;
            }
            let _ = self.resource.state();
            untracked(|| {
                if reacquire_expired() || self.resource.loading() || self.resource.error().is_some()
                {
                    return;
                }
                self.with_selected(|playback| {
                    session.with(|session| playback.resume_retained_stream(session));
                });
            });
        });
        reacquire_expired
    }

    fn reacquire_expired(
        self,
        allowed: Memo<bool>,
        last_reacquired: Stored<Option<String>>,
    ) -> bool {
        if !allowed.get_untracked() || self.resource.loading() || self.resource.error().is_some() {
            return false;
        }
        let Some(url) = self
            .with_selected(|playback| {
                (!playback.lease.is_current()).then(|| playback.lease.url().to_owned())
            })
            .flatten()
        else {
            return false;
        };
        if last_reacquired.replace(Some(url.clone())).as_deref() == Some(url.as_str()) {
            return false;
        }
        let episode = self
            .request
            .selection
            .with_untracked(|(_, episode)| *episode);
        log::info!("[Player] reacquiring expired media source episode={episode}");
        // Restore the active episode's checkpoint rather than the outgoing clock.
        self.request.pending_seek.set(None);
        self.resource.refetch();
        true
    }

    fn with_selected<T>(self, read: impl FnOnce(&prepare::Playback) -> T) -> Option<T> {
        let (series, episode) = self.request.selection.get_untracked();
        self.resource.with(|playback| {
            playback
                .filter(|playback| playback.matches(&series, episode))
                .map(read)
        })
    }
}
