use crate::{bridge, features::SessionHandle, i18n::tr};
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;

pub(super) fn bind_diagnostics_and_display_awake(
    play_allowed: Memo<bool>,
    routed: Memo<bool>,
    window_modes: Option<crate::window_modes::WindowModes>,
    paused: Signal<bool>,
    selection: Signal<(String, u32)>,
) {
    let last_gate = stored(None::<(bool, nsh_core::platform::Lifecycle, bool, bool, bool, bool)>);
    effect(move || {
        let snapshot = (
            play_allowed.get(),
            lifecycle(),
            routed.get(),
            window_modes.is_none_or(|modes| modes.exposed()),
            window_modes.is_none_or(|modes| modes.can_play()),
            crate::boss_key::hidden(),
        );
        if last_gate.replace(Some(snapshot)) != Some(snapshot) {
            let (allowed, life, routed, exposed, can_play, boss_hidden) = snapshot;
            log::info!(
                "[Player] gate playAllowed={allowed} lifecycle={life:?} routed={routed} exposed={exposed} canPlay={can_play} bossHidden={boss_hidden}"
            );
        }
    });
    let last_paused = stored(None::<bool>);
    effect(move || {
        let now = paused.get();
        if last_paused.replace(Some(now)) != Some(now) {
            let (series, episode) = selection.get_untracked();
            log::info!("[Player] paused={now} series={series} episode={episode}");
        }
    });
    super::display_sleep::bind(move || {
        let covering_display = window_modes.is_some_and(|modes| {
            let state = modes.state();
            state.fullscreen || state.landscape
        });
        play_allowed.get() && !paused.get() && covering_display
    });
}

pub(super) fn may_play(
    desktop: bool,
    lifecycle: Lifecycle,
    current_route: bool,
    pause_in_background: bool,
    exposed: bool,
) -> bool {
    let foreground = if desktop {
        lifecycle != Lifecycle::Background && exposed
    } else {
        lifecycle == Lifecycle::Active
    };
    let allowed = current_route && (foreground || desktop && !pause_in_background);
    log::debug!(
        "[NSH player] stage=playbackGate lifecycle={lifecycle:?} desktop={desktop} currentRoute={current_route} pauseInBackground={pause_in_background} exposed={exposed} allowed={allowed}"
    );
    allowed
}

pub(super) fn delete_finished(
    session: SessionHandle,
    series: String,
    episode: u32,
    notice: Signal<SharedString>,
) {
    if !session.with(|session| session.state.settings().auto_delete_after_play) {
        return;
    }
    let state = session.with(|session| session.state.clone());
    // Begin the accepted storage operation before auto-next can dispose the
    // video's UI scope. Its completion must not depend on that scope surviving.
    let deletion = hongguo_service::runtime::spawn_blocking(move || {
        let result =
            hongguo_service::storage_service::cleanup::delete_episode(&state, &series, episode);
        if result.is_ok() {
            state
                .events()
                .publish(hongguo_service::events::ServiceEvent::DownloadQueueChanged(
                    hongguo_service::download_service::events::QueueChangedEvent {},
                ));
        }
        result
    });
    spawn(async move {
        let result = bridge::request(async move {
            deletion.await.map_err(|error| {
                hongguo_common::AppError::Internal(format!("删除已播完分集任务失败: {error}"))
            })?
        })
        .await;
        match result {
            Ok(true) => {
                notice.set(
                    tr("player.autoDeleteDone")
                        .replace("{index}", &episode.to_string())
                        .into(),
                );
                session.notify_library();
            }
            Ok(false) => {}
            Err(error) => notice.set(error.text()),
        }
    });
}
