use crate::{
    bridge,
    features::{
        SessionHandle,
        player::{self, local_video},
    },
    i18n::tr,
    navigation::{Navigation, Route},
    ui,
};
use hongguo_common::{AppError, AppResult};
use nsh_core::{
    file_dialog::{FileFilter, OpenDialog},
    prelude::*,
};
use std::path::PathBuf;

enum Selected {
    Episode(String, u32),
    File(local_video::Playlist),
}

pub(in crate::features) fn page(session: SessionHandle, nav: Navigation) -> View {
    let selected = signal(None::<(u64, local_video::Playlist)>);
    let picking = signal(false);
    let notice = signal(SharedString::default());
    crate::shell::content(nav, move || tr("localVideo.title")).child(
        view()
            .relative()
            .flex_1()
            .min_h_0()
            .p_6()
            .gap_4()
            .style_when(
                move || crate::shell::local_video_immersive(nav),
                |style| style.p_0().gap_0(),
            )
            .child(
                view()
                    .flex_row()
                    .justify_end()
                    .style_when(
                        move || crate::shell::local_video_immersive(nav),
                        |style| style.hidden(),
                    )
                    .child(
                        ui::button(move || tr("localVideo.open"), ui::ButtonVariant::Primary)
                            .disabled(picking)
                            .on_press(move || choose(session, nav, picking, selected, notice)),
                    ),
            )
            .child(view().flex_1().min_h_0().child(dynamic(move || {
                let Some((_, playlist)) = selected.get() else {
                    return view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(ui::status(move || tr("localVideo.empty")));
                };
                view()
                    .flex_1()
                    .min_h_0()
                    .child(player::local(session, nav, playlist))
            })))
            .child(ui::transient_notice(notice)),
    )
}

fn choose(
    session: SessionHandle,
    nav: Navigation,
    picking: Signal<bool>,
    selected: Signal<Option<(u64, local_video::Playlist)>>,
    notice: Signal<SharedString>,
) {
    let filter = FileFilter::new(tr("localVideo.files").to_string(), local_video::EXTENSIONS);
    let dialog = OpenDialog::files()
        .title(tr("localVideo.open").to_string())
        .filter(filter.clone());
    picking.set(true);
    let answer = nsh_core::element::pick_paths(dialog);
    spawn(async move {
        let result = select(session, answer.await, filter).await;
        if !picking.try_set(false) {
            return;
        }
        match result {
            Ok(Some(Selected::Episode(id, episode))) => nav.push(Route::Player(id, episode)),
            Ok(Some(Selected::File(playlist))) => selected.update(|current| {
                let generation = current
                    .as_ref()
                    .map_or(0, |(generation, _)| generation.wrapping_add(1));
                *current = Some((generation, playlist));
            }),
            Ok(None) => {}
            Err(error) => {
                log::warn!("[Local video] stage=select detail={error}");
                notice.try_set(tr("localVideo.openFailed"));
            }
        }
    });
}

async fn select(
    session: SessionHandle,
    answer: Result<Option<Vec<PathBuf>>, String>,
    filter: FileFilter,
) -> AppResult<Option<Selected>> {
    let Some(path) = answer
        .map_err(AppError::Internal)?
        .and_then(|paths| paths.into_iter().next())
    else {
        return Ok(None);
    };
    if !filter.matches(&path) {
        return Err(AppError::InvalidArgs("unsupported video extension".into()));
    }
    let session = session.with(|session| session.clone());
    bridge::request(async move {
        hongguo_service::runtime::spawn_blocking(move || {
            if let Some((id, episode)) = local_video::tracked_episode(&session, &path) {
                return Some(Selected::Episode(id, episode));
            }
            Some(Selected::File(local_video::Playlist::from_selection(path)))
        })
        .await
        .map_err(|error| AppError::Internal(error.to_string()))
    })
    .await
    .map_err(|error| AppError::Internal(error.to_string()))
}
