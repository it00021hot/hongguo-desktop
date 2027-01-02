mod active_source;
mod buffering;
mod chrome;
mod completion;
mod download;
pub(crate) mod enhancement;
mod error_state;
mod info;
mod interaction;
pub(crate) mod presentation;
pub(crate) use info::OverlayMeta;
pub(crate) use interaction::SocialMemory;
pub(crate) use interaction::danmaku::DanmakuPreferences;
pub(crate) use interaction::detail_social;
pub(crate) use interaction::reviews_with_header;
mod display_sleep;
mod keyboard;
mod lifecycle;
pub(super) mod local_video;

mod native;
pub(crate) mod navigation;
mod next_episode;
mod preferences;
mod prepare;
pub(crate) use preferences::PreferenceSignals;
mod progress;
pub(crate) use progress::ProgressMemory;
mod relay;
mod renderer;
mod season_menu;
pub(crate) mod stage;
mod start;
mod start_action;
pub(crate) use start_action::{StartAction, start_action};
mod transport;
mod window_controls;
pub(crate) use start::start_episode;
pub(crate) use start::{resolve_feed_start, resolve_history_start, resolve_start};

use crate::{
    features::SessionHandle,
    i18n::tr,
    navigation::{Navigation, Route},
    ui,
};
use nsh_core::prelude::*;

pub(crate) fn page(session: SessionHandle, nav: Navigation, id: String, episode: u32) -> NavPage {
    let owner = Route::Player(id.clone(), episode);
    crate::shell::page(nav, move || tr("nav.player.title"))
        .header_visible(is_desktop())
        .child(embedded(
            session,
            nav,
            id,
            episode,
            owner,
            computed(OverlayMeta::default),
            None,
        ))
}

/// Mount the same player in a parent route that owns its visibility.
pub(crate) fn embedded(
    session: SessionHandle,
    nav: Navigation,
    id: String,
    episode: u32,
    owner_route: Route,
    overlay: Memo<OverlayMeta>,
    feed: Option<navigation::FeedNavigation>,
) -> impl IntoElement {
    content(
        session,
        nav,
        (id, episode),
        owner_route,
        overlay,
        feed,
        None,
    )
}

pub(super) fn local(
    session: SessionHandle,
    nav: Navigation,
    files: local_video::Playlist,
) -> impl IntoElement {
    let index = files.initial;
    content(
        session,
        nav,
        (String::new(), index),
        Route::LocalVideos,
        computed(OverlayMeta::default),
        None,
        Some(stored(files)),
    )
}

fn content(
    session: SessionHandle,
    nav: Navigation,
    initial: (String, u32),
    page_route: Route,
    overlay: Memo<OverlayMeta>,
    feed: Option<navigation::FeedNavigation>,
    files: Option<Stored<local_video::Playlist>>,
) -> impl IntoElement {
    let selection = signal(initial);
    let playback_origin = if matches!(&page_route, Route::Catalog) {
        prepare::PlaybackOrigin::Feed
    } else {
        prepare::PlaybackOrigin::Player
    };
    let playlist = feed.and_then(navigation::FeedNavigation::playlist);
    let own_album = stored(match &page_route {
        Route::AlbumPlayer(id, _) => Some(id.clone()),
        _ => None,
    });
    let open_linked = start_action::start_action_for(session, nav, Some(page_route.clone()));
    let previous_clip = stored(selection.get_untracked());
    effect(move || {
        let next = selection.get();
        if previous_clip.replace(next.clone()) != next {
            untracked(move || open_linked.cancel());
        }
    });
    let direction = feed.map_or_else(|| signal(1), navigation::FeedNavigation::direction);
    let definition = signal(None::<u32>);
    let reset_definition = signal(false);
    let paused = signal(false);
    let preferences = session.playback_preferences();
    let rate = preferences.rate;
    let position = signal((0.0_f64, 0.0_f64));
    let video_size = signal((0.0_f64, 0.0_f64));
    let comments_open = signal(false);
    let info_expanded = signal(false);
    let feed_overlay = feed.is_some() && !is_desktop();
    let geometry = crate::features::player::presentation::PlayerGeometry {
        comment_anchor: element_ref(),
        comment_trigger: element_ref(),
        source: video_size,
        viewport: signal((0.0, 0.0)),
        stage: signal((0.0, 0.0)),
        toolbar_height: signal(0.0),
        binge_height: signal(0.0),
        comments_open,
        info_expanded,
        info_top: signal(0.0),
        feed_overlay,
        standalone: feed.is_none() && files.is_none(),
    };
    provide_context(geometry);
    let window_modes = crate::window_modes::WindowModes::current();
    let has_surface = signal(false);
    let buffering = signal(false);
    let pending_seek = signal(None::<f64>);
    let failure = signal(SharedString::default());
    let notice = signal(SharedString::default());
    let relay_notice = signal(SharedString::default());
    let staging = next_episode::Staging::new(playback_origin);
    let active_source = active_source::ActiveSource::new(
        session,
        active_source::Request {
            selection,
            origin: playback_origin,
            definition,
            reset_definition,
            pending_seek,
        },
        staging,
        files,
    );
    let source = active_source.resource;
    let routed = computed(move || {
        nav.routes()
            .with(|routes| routes.last() == Some(&page_route))
    });
    effect(move || {
        if source.loading() {
            untracked(move || {
                failure.set(SharedString::default());
                buffering.set(false);
            });
        }
    });
    let retry = move || active_source.retry(position);
    let visible =
        computed(move || lifecycle() == nsh_core::platform::Lifecycle::Active && routed.get());
    crate::shell::PlayerOverlay::bind(
        visible,
        comments_open,
        computed(move || window_modes.is_some_and(|modes| modes.state().landscape)),
    );
    let play_allowed = computed(move || {
        session.settings_revision();
        lifecycle::may_play(
            is_desktop(),
            lifecycle(),
            routed.get(),
            session.with(|session| session.state.settings().pause_on_minimize),
            window_modes.is_none_or(|modes| modes.exposed()),
        ) && !crate::boss_key::hidden()
            && window_modes.is_none_or(|modes| modes.can_play())
    });
    let reacquire_expired = active_source.bind_resume(session, play_allowed);
    lifecycle::bind_diagnostics_and_display_awake(
        play_allowed,
        routed,
        window_modes,
        paused,
        selection,
    );
    let danmaku = interaction::danmaku::observe(
        session,
        move || {
            if source.loading() || source.error().is_some() {
                None
            } else {
                source.with(|source| source.and_then(prepare::Playback::social))
            }
        },
        position,
        interaction::danmaku::Motion::new(
            play_allowed,
            paused,
            computed(move || source.loading()),
            buffering,
            pending_seek,
        ),
        play_allowed,
    );
    let menu_open = signal(None::<stage::Panel>);
    let download_open = signal(false);
    let enhancement = enhancement::Controller::new(preferences.enhancement);
    provide_context(enhancement);
    let panels_open = computed(move || {
        menu_open.get().is_some()
            || download_open.get()
            || comments_open.get()
            || enhancement.open.get()
            || danmaku.settings().open.get()
            || use_context::<crate::navigation::AccountPrompt>().is_some_and(|prompt| prompt.open())
    });
    let chrome_active = computed(move || {
        routed.get()
            && !crate::boss_key::hidden()
            && if is_desktop() {
                lifecycle() != nsh_core::platform::Lifecycle::Background
                    && window_modes.is_none_or(|modes| modes.exposed() && modes.can_play())
            } else {
                lifecycle() == nsh_core::platform::Lifecycle::Active
            }
    });
    let chrome = chrome::Chrome::new(chrome::State {
        active: chrome_active,
        paused,
        panel_open: panels_open,
    })
    .with_handoff(feed.map(navigation::FeedNavigation::quiet_handoff));
    provide_context(chrome);
    let is_highlight = computed(move || {
        source.with(|source| source.is_some_and(|source| source.highlight.is_some()))
    });
    let manual_label = signal(None::<SharedString>);
    let apply_series = move |id: String, episode: u32, label: Option<SharedString>| {
        if !transport::change_source(&selection.get_untracked(), &(id.clone(), episode)) {
            return;
        }
        chrome.begin_handoff();
        chrome.arm_status_grace();
        staging.promote(session, source, &id, episode);
        let reset_position = label.is_none();
        batch(|| {
            manual_label.set(label);
            selection.set((id, episode));
            if reset_position {
                position.set((0.0, 0.0));
            }
            pending_seek.set(None);
            reset_definition.set(false);
            paused.set(false);
            menu_open.set(None);
            comments_open.set(false);
            danmaku.settings().open.set(false);
            enhancement.open.set(false);
        });
    };
    if let Some(feed) = feed {
        effect(move || {
            let Some((id, episode)) = feed.playable().get() else {
                return;
            };
            let label = untracked(move || feed.take_switch_label());
            untracked(move || apply_series(id, episode, label));
        });
    }
    let relay = relay::observe(
        session,
        selection,
        relay::State {
            active: computed(move || files.is_none() && play_allowed.get() && !is_highlight.get()),
            downloading: computed(move || download_open.get()),
            source: computed(move || {
                if source.loading() || source.error().is_some() {
                    return None;
                }
                source.with(|ready| {
                    ready.map(|ready| relay::SourceKey {
                        series_id: selection.get().0,
                        episode: selection.get().1,
                        media: ready.lease.url().to_owned(),
                    })
                })
            }),
            paused,
        },
        feed,
        relay_notice,
        move |series, episode| apply_series(series.series_id, episode, None),
    );
    let relay_pending = relay.pending();
    let busy = computed(move || source.loading() || relay_pending.get());
    let open_tracked_file = move |index| {
        let episode = files.and_then(|files| {
            files.with(|files| {
                files.path(index).and_then(|path| {
                    session.with(|session| local_video::tracked_episode(session, path))
                })
            })
        });
        if let Some((series, episode)) = episode {
            paused.set(true);
            nav.push(Route::Player(series, episode));
            return true;
        }
        false
    };
    let next = move || {
        if busy.get() {
            return;
        }
        direction.set(1);
        if is_highlight.get_untracked() {
            if !feed.is_some_and(navigation::FeedNavigation::advance_feed) {
                paused.set(true);
            }
            return;
        }
        if let Some(next) = source.with(|source| source.and_then(|source| source.next_episode)) {
            if open_tracked_file(next) {
                return;
            }
            chrome.begin_handoff();
            chrome.arm_status_grace();
            let series = selection.get_untracked().0;
            if files.is_none() {
                staging.promote(session, source, &series, next);
            }
            batch(|| {
                manual_label.set(None);
                selection.update(|(_, episode)| *episode = next);
                position.set((0.0, 0.0));
                pending_seek.set(None);
                reset_definition.set(false);
                paused.set(false);
            });
        } else if files.is_some() || !relay.advance() {
            paused.set(true);
        }
    };
    let auto_next = move || {
        if let Some(feed) = feed
            && !is_highlight.get_untracked()
        {
            feed.lock_series(selection.get_untracked().0);
        }
        chrome.arm_quiet();
        next();
    };
    effect(move || {
        if !source.loading()
            && !paused.get()
            && pending_seek.get().is_none()
            && position.get().0 > 0.0
        {
            untracked(move || chrome.mark_played());
        }
    });
    effect(move || {
        if manual_label.get().is_some()
            && !chrome.silent_handoff()
            && !source.loading()
            && source.error().is_none()
            && source.with(|source| {
                source.is_some_and(|source| {
                    selection.with(|(id, episode)| source.matches(id, *episode))
                })
            })
        {
            untracked(move || manual_label.set(None));
        }
    });
    if files.is_none() {
        next_episode::bind(
            next_episode::Context {
                session,
                source,
                selection,
                position,
                definition,
                paused,
                pending_seek,
                comments_open,
                download_open,
                play_allowed,
                chrome,
                enhancement,
            },
            staging,
            auto_next,
        );
    }
    let seasons = season_menu::observe(
        session,
        selection,
        menu_open,
        relay.related,
        relay.source_key(),
    );
    let muted = preferences.muted;
    let volume = preferences.volume;
    let episode_indices = computed(move || {
        source.with(|source| {
            source
                .filter(|source| {
                    source.highlight.is_none()
                        && source
                            .history()
                            .is_some_and(|history| history.series_id == selection.get().0)
                })
                .map(|source| source.episode_indices.clone())
                .unwrap_or_default()
        })
    });
    let adjacent_episode = move |delta: i32| {
        let index = selection.get().1;
        if let Some(files) = files {
            return files.with(|files| files.adjacent(index, delta));
        }
        episode_indices.with(|episodes| transport::adjacent_episode(episodes, index, delta))
    };
    let menus = stage::MenuState {
        open: menu_open,
        definitions: computed(move || {
            source.with(|source| {
                source
                    .map(|source| source.definitions.clone())
                    .unwrap_or_default()
            })
        }),
        selected_definition: computed(move || {
            source.with(|source| {
                source.and_then(|source| {
                    (source.online && !source.automatic_definition && source.active_definition > 0)
                        .then_some(source.active_definition)
                })
            })
        }),
        seasons: seasons.state,
        episodes: episode_indices,
        current_episode: computed(move || selection.get().1),
        volume,
        muted,
    };
    let select_episode = move |episode| {
        let available = files.map_or_else(
            || episode_indices.with(|indices| indices.contains(&episode)),
            |files| files.with(|files| files.path(episode).is_some()),
        );
        if relay_pending.get()
            || (files.is_some() && source.loading())
            || !available
            || !transport::change_episode(selection.get_untracked().1, episode)
        {
            return;
        }
        if open_tracked_file(episode) {
            return;
        }
        chrome.begin_handoff();
        chrome.arm_status_grace();
        let series = selection.get_untracked().0;
        if files.is_none() {
            staging.promote(session, source, &series, episode);
        }
        batch(|| {
            manual_label.set(Some(
                files
                    .and_then(|files| {
                        files.with(|files| files.path(episode).map(local_video::file_name))
                    })
                    .unwrap_or_else(|| {
                        tr("player.episodeNo").replace("{index}", &episode.to_string())
                    })
                    .into(),
            ));
            direction.set(if episode < selection.get_untracked().1 {
                -1
            } else {
                1
            });
            selection.update(|(_, selected)| *selected = episode);
            pending_seek.set(None);
            reset_definition.set(false);
            paused.set(false);
        })
    };
    let step_episode = move |delta| {
        if let Some(target) = adjacent_episode(delta) {
            select_episode(target);
        } else if delta > 0 && !busy.get() {
            next();
        }
    };
    let gestures = navigation::Controller::new(
        navigation::State {
            active: computed(move || visible.get() && !relay_pending.get()),
            blocked: panels_open,
            series: computed(move || selection.get().0),
            direction,
        },
        feed,
        step_episode,
    )
    .on_activity(move || chrome.wake());
    let in_binge = gestures.in_binge();
    crate::shell::PlayerOverlay::bind_binge(computed(move || routed.get() && in_binge.get()));
    nav.on_back(
        computed(move || routed.get() && in_binge.get()),
        move || {
            if let Some(feed) = feed {
                feed.clear_lock();
            }
        },
    );
    keyboard::bind_immersive_exit(visible, panels_open, gestures, window_modes, chrome);
    keyboard::PlaybackKeys {
        chrome,
        gestures,
        paused,
        busy,
        position,
        pending_seek,
    }
    .bind(computed(move || {
        visible.get()
            && !relay_pending.get()
            && menu_open.get().is_none()
            && !danmaku.settings().open.get()
            && !download_open.get()
            && !use_context::<crate::navigation::AccountPrompt>()
                .is_some_and(|prompt| prompt.open())
    }));
    let preloaded_duration = signal(None::<native::PreloadedDuration>);
    let display_duration = computed(move || {
        let (_, live_duration) = position.get();
        if live_duration.is_finite() && live_duration > 0.0 {
            return live_duration;
        }
        let (series, episode) = selection.get();
        preloaded_duration
            .with(|preloaded| {
                preloaded
                    .as_ref()
                    .and_then(|entry| entry.for_episode(&series, episode))
            })
            .or_else(|| {
                source.with(|playback| {
                    let playback = playback?;
                    playback
                        .matches(&series, episode)
                        .then_some(playback.expected_duration)
                        .flatten()
                })
            })
            .unwrap_or(0.0)
    });
    let video = native::mount(
        native::State {
            session,
            routed,
            source,
            play_allowed,
            paused,
            rate,
            volume,
            muted,
            position,
            pending_seek,
            buffering,
            failure,
            notice,
            relay_notice,
            gestures,
            chrome,
            video_size,
            comments_open,
            download_open,
            has_surface,
            staged: staging.layer,
            preloaded_duration,
            feed_overlay,
        },
        move || {
            view()
                .absolute()
                .left_0()
                .right_0()
                .top(move || {
                    let (source_width, source_height) = video_size.get();
                    let (_, viewport_height) = geometry.viewport.get();
                    if !is_desktop() && feed_overlay && source_width > 0.0 && source_height > 0.0 {
                        if source_width > source_height {
                            if viewport_height > 0.0 {
                                let rendered_height = (geometry.viewport.get().0
                                    * source_height as f32
                                    / source_width as f32)
                                    .min(viewport_height);
                                px((viewport_height - rendered_height) * 0.5)
                            } else {
                                px(0.0)
                            }
                        } else {
                            // 竖向封面流：顶部频道/搜索 overlay 占 48dp，弹幕避开顶栏文字。
                            px(48.0)
                        }
                    } else {
                        px(0.0)
                    }
                })
                .h(move || {
                    let (source_width, source_height) = video_size.get();
                    let (viewport_width, viewport_height) = geometry.viewport.get();
                    if !is_desktop() && feed_overlay && source_width > 0.0 && source_height > 0.0 {
                        if source_width > source_height {
                            px(
                                (viewport_width * source_height as f32 / source_width as f32)
                                    .min(viewport_height),
                            )
                        } else {
                            px((viewport_height - 48.0).max(0.0))
                        }
                    } else {
                        px(viewport_height)
                    }
                })
                .pointer_events(PointerEvents::None)
                .child(danmaku.overlay())
        },
        auto_next,
        reacquire_expired,
    );
    let information = info::observe(source, overlay);
    let related_drama = computed(move || {
        source.with(|source| {
            source
                .and_then(|source| source.highlight.as_ref()?.related.clone())
                .filter(|related| {
                    related.kind != hongguo_common::model::RelatedKind::Album
                        || own_album.with(|own| own.as_ref() != Some(&related.series_id))
                })
        })
    });
    let controls_state = stage::ControlState {
        geometry,
        caption: computed(move || information.get().into()),
        paused,
        rate,
        position,
        display_duration,
        quality: computed(move || {
            source.with(|source| {
                source.map_or_else(
                    || tr("player.definitionAuto"),
                    |source| {
                        if !source.online {
                            source.lease.video_short_edge.map_or_else(
                                || tr("player.definitionLocal"),
                                |height| format!("{height}P").into(),
                            )
                        } else if source.automatic_definition || source.active_definition == 0 {
                            tr("player.definitionAuto")
                        } else {
                            format!("{}P", source.active_definition).into()
                        }
                    },
                )
            })
        }),
        busy,
        error: computed(move || {
            source.state() == ResourceState::Errored || !failure.get().is_empty()
        }),
        seek_pending: computed(move || pending_seek.get().is_some()),
        has_previous: computed(move || {
            playlist.map_or_else(|| adjacent_episode(-1).is_some(), |items| items.get().0)
        }),
        has_next: computed(move || {
            playlist.map_or_else(|| adjacent_episode(1).is_some(), |items| items.get().1)
        }),
        episode_busy: computed(move || {
            relay_pending.get()
                || if files.is_some() {
                    source.loading()
                } else {
                    playlist.is_none() && episode_indices.with(Vec::is_empty)
                }
        }),
        episode_count: computed(move || {
            source.with(|source| {
                source
                    .filter(|source| source.highlight.is_none())
                    .and_then(prepare::Playback::history)
                    .map_or(0, |history| history.episode_cnt)
            })
        }),
        is_highlight,
        playlist: playlist.is_some(),
        local_file: files.is_some(),
        related_drama,

        linked_pending: computed(move || {
            related_drama.with(|related| {
                related
                    .as_ref()
                    .is_some_and(|related| open_linked.pending(&related.series_id))
            })
        }),
        can_binge: gestures.can_binge(),
        in_binge,
        standalone: geometry.standalone,
        advanced: stage::AdvancedState {
            enhancement: computed(renderer::pixel_supported),
            window_modes: computed(move || {
                is_desktop() && window_modes.is_some_and(|modes| !modes.pending())
            }),
            incognito: computed(move || window_modes.is_some_and(|modes| modes.state().incognito)),
        },
        danmaku_settings: danmaku.settings(),
        danmaku_enabled: danmaku.enabled(),
        menus,
    };
    let action = move |action| {
        chrome.wake();
        use stage::ControlAction;
        match action {
            ControlAction::Next if playlist.is_some() => gestures.step_keyboard(1),
            ControlAction::Previous if playlist.is_some() => gestures.step_keyboard(-1),
            ControlAction::Next => step_episode(1),
            ControlAction::Previous => step_episode(-1),
            ControlAction::Seek(at) => {
                if !busy.get() && at.is_finite() && at >= 0.0 {
                    let duration = position.get_untracked().1;
                    if let Some(target) = transport::interactive_seek(at, duration) {
                        pending_seek.set(Some(target));
                    }
                }
            }
            ControlAction::SetRate(value) => {
                if value.is_finite()
                    && (preferences::MIN_RATE..=preferences::MAX_RATE).contains(&value)
                {
                    rate.set(value);
                }
            }
            ControlAction::SetDefinition(requested) => {
                if !busy.get()
                    && let Some(change) = transport::change_definition(
                        menus.selected_definition.get_untracked(),
                        requested,
                        position.get_untracked().0,
                    )
                {
                    batch(|| {
                        pending_seek.set(Some(change.resume_at));
                        definition.set(change.definition);
                        reset_definition.set(change.reset_definition);
                    });
                }
            }
            ControlAction::SelectEpisode(episode) => select_episode(episode),
            ControlAction::EnterBinge => gestures.enter_binge(),
            ControlAction::OpenRelatedDrama => {
                if let Some(related) = controls_state.related_drama.get_untracked()
                    && related.series_id != selection.get_untracked().0
                {
                    match related.kind {
                        hongguo_common::model::RelatedKind::Drama => {
                            open_linked.start_linked(related.series_id)
                        }
                        hongguo_common::model::RelatedKind::Album => {
                            if let Some(entry) = source.with(|source| {
                                let source = source?;
                                let history = source.history()?;
                                Some(crate::navigation::AlbumEntry {
                                    series_id: history.series_id.clone(),
                                    vid: history.vid.clone(),
                                    episode: source
                                        .highlight
                                        .as_ref()
                                        .and_then(|clip| clip.episode_number)
                                        .or_else(|| {
                                            (history.vid_index > 1).then_some(history.vid_index)
                                        }),
                                })
                            }) {
                                nav.push(Route::AlbumPlayer(related.series_id, entry));
                            }
                        }
                    }
                }
            }
            ControlAction::ExitBinge => gestures.exit_binge(),
            ControlAction::Back => nav.back(),
            ControlAction::RetrySeasons => seasons.retry(),
            ControlAction::ReserveSeason(id) => seasons.reserve(session, nav, id),
            ControlAction::SwitchSeason(id) => {
                if busy.get() || id == selection.get_untracked().0 {
                    return;
                }
                seasons.switch(id, move |series, episode| {
                    if !visible.get_untracked() {
                        return;
                    }
                    if let Some(feed) = feed {
                        feed.lock_series(series.series_id.clone());
                    }
                    let label = Some(SharedString::from(series.title.clone()));
                    apply_series(series.series_id.clone(), episode, label);
                    if let Some(feed) = feed {
                        let _ = feed.request_goto(series, episode);
                    }
                });
            }
            ControlAction::SetVolume(value) => {
                if value.is_finite() {
                    batch(|| {
                        let value = value.clamp(0.0, 1.0);
                        volume.set(value);
                        muted.set(value == 0.0);
                    });
                }
            }
            ControlAction::Download => {
                if files.is_none() && !is_highlight.get_untracked() {
                    download_open.set(true);
                }
            }
            ControlAction::ToggleMute => muted.update(|muted| *muted = !*muted),
            ControlAction::Fullscreen => {
                menu_open.set(None);
                comments_open.set(false);
                danmaku.settings().open.set(false);
                enhancement.open.set(false);
                chrome.hovered(false);
                if let Some(modes) = window_modes {
                    modes.toggle_fullscreen();
                } else {
                    notice.set(tr("nsh.windowModeUnavailable"));
                }
            }
            ControlAction::Danmaku => danmaku.toggle(),
            ControlAction::Advanced(control) => {
                if matches!(
                    control,
                    stage::AdvancedControl::MiniWindow
                        | stage::AdvancedControl::Portrait
                        | stage::AdvancedControl::WebFullscreen
                ) {
                    menu_open.set(None);
                    comments_open.set(false);
                    danmaku.settings().open.set(false);
                    enhancement.open.set(false);
                    chrome.hovered(false);
                    chrome.leave();
                }
                let window_action = |action: &dyn Fn(crate::window_modes::WindowModes)| {
                    if let Some(modes) = window_modes {
                        action(modes);
                    } else {
                        notice.set(tr("nsh.windowModeUnavailable"));
                    }
                };
                match control {
                    stage::AdvancedControl::DanmakuSettings => danmaku.toggle_settings(),
                    stage::AdvancedControl::Enhancement => {
                        menu_open.set(None);
                        enhancement.open.update(|open| *open = !*open);
                    }
                    stage::AdvancedControl::MiniWindow => {
                        window_action(&|modes| modes.toggle_mini())
                    }
                    stage::AdvancedControl::Incognito => {
                        window_action(&|modes| modes.toggle_incognito())
                    }
                    stage::AdvancedControl::Portrait => window_action(&|modes| {
                        let (width, height) = video_size.get_untracked();
                        modes.toggle_portrait(crate::window_modes::portrait_aspect(width, height));
                    }),
                    stage::AdvancedControl::WebFullscreen => {
                        window_action(&|modes| modes.toggle_frameless())
                    }
                }
            }
        }
    };
    stage::surface(
        video,
        view()
            .child(when(
                move || files.is_none(),
                move || {
                    stage::info(
                        information,
                        move || {
                            if let Some(id) = source.with(|source| {
                                source
                                    .and_then(prepare::Playback::history)
                                    .map(|history| history.series_id.clone())
                            }) {
                                nav.push(Route::Detail(id));
                            }
                        },
                        info_expanded,
                    )
                },
            ))
            .child(when(
                move || files.is_some(),
                move || text(move || information.get().title).text_sm().truncate(),
            )),
        interaction::panel(
            session,
            nav,
            move || source.with(|source| source.and_then(prepare::Playback::social)),
            comments_open,
        ),
        view()
            .absolute()
            .inset_0()
            .pointer_events(PointerEvents::BoxNone)
            .child(
                stage::controls(controls_state, action, move |previous| {
                    view().child(when(
                        move || files.is_none(),
                        move || danmaku.controls(session, previous),
                    ))
                })
                .style_when(
                    move || {
                        window_modes.is_some_and(|modes| {
                            modes.state().mode != crate::window_modes::Mode::Normal
                        })
                    },
                    |style| style.hidden(),
                ),
            )
            .child(window_controls::controls(
                controls_state,
                information,
                video_size,
                action,
            )),
        view()
            .gap_3()
            .child(when(
                move || {
                    !chrome.silent_handoff()
                        && transport::cold_status_loading(
                            has_surface.get(),
                            source.with(|source| source.is_some()),
                        )
                },
                error_state::loading,
            ))
            .child(when(
                move || source.state() == ResourceState::Errored || !failure.get().is_empty(),
                move || {
                    view().child(error_state::panel(
                        computed(move || source.error()),
                        computed(move || {
                            if files.is_some() {
                                tr("localVideo.playFailed")
                            } else {
                                source
                                    .error()
                                    .map_or_else(|| failure.get(), |error| error.text())
                            }
                        }),
                        retry,
                    ))
                },
            ))
            .child(when(
                move || {
                    (buffering.get() || chrome.silent_handoff())
                        && (manual_label.get().is_none() || !chrome.silent_handoff())
                        && !chrome.suppress_status()
                        && !(cfg!(target_os = "android") && paused.get())
                },
                error_state::buffering,
            ))
            .child(error_state::status(relay_notice)),
        computed(move || controls_state.binge_bar_visible()),
    )
    .child(ui::transient_notice(notice))
    .child(ui::transient_notice(open_linked.notice()))
    .children(danmaku.notices().map(ui::transient_notice))
    .child(ui::loading::switch_cue(computed(move || {
        let label = manual_label.get()?;
        ((source.loading() || chrome.silent_handoff())
            && source.state() != ResourceState::Errored
            && failure.get().is_empty())
        .then_some(label)
    })))
    .child(download::sheet(session, nav, download_open, source))
}
