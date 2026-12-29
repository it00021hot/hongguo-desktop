use super::tasks::TaskIntent;
use crate::{
    i18n::{format_bytes as bytes, tr},
    ui,
};
use hongguo_common::model::{DownloadTask, TaskStatus};
use nsh_base::theme;
use nsh_core::prelude::*;
use std::collections::HashSet;

pub(super) fn build(
    item: Memo<Option<DownloadTask>>,
    busy: Memo<bool>,
    selected: Signal<HashSet<String>>,
    compact: Memo<bool>,
    send: impl Fn(TaskIntent) + Copy + 'static,
) -> AnyElement {
    let checkbox = move || {
        crate::features::library::presentation::library_check(
            move || {
                item.get()
                    .map(|item| SharedString::from(item.id))
                    .unwrap_or_default()
            },
            move || {
                item.get()
                    .is_some_and(|item| selected.with(|selected| selected.contains(&item.id)))
            },
            false,
        )
        .on_change(move |_: &bool| {
            selected.update(|selected| {
                let Some(id) = item.get_untracked().map(|item| item.id) else {
                    return;
                };
                if !selected.remove(&id) {
                    selected.insert(id);
                }
            })
        })
    };
    let title = move || {
        text(move || item.get().map(|item| item.series_title).unwrap_or_default())
            .text_sm()
            .line_height(px(20.0))
            .font_weight(FontWeight::NORMAL)
            .number_of_lines(1)
    };
    let error = move || {
        when(
            move || item.get().is_some_and(|item| !item.error.is_empty()),
            move || {
                text(move || item.get().map(|item| tr(&item.error)).unwrap_or_default())
                    .text_xs()
                    .line_height(px(16.0))
                    .font_weight(FontWeight::NORMAL)
                    .number_of_lines(1)
                    .text_color(move || theme().destructive)
            },
        )
    };
    let status_badge = move || {
        dynamic(move || {
            let Some(status) = item.get().map(|item| item.status) else {
                return view().into_element();
            };
            crate::features::library::presentation::task_badge(status, move || status_label(status))
                .into_element()
        })
    };
    let size = move || {
        dynamic(move || {
            let Some(item) = item.get() else {
                return view().into_element();
            };
            let size = text(if item.status == TaskStatus::Running {
                format!("{} / {}", bytes(item.downloaded), bytes(item.total))
            } else {
                bytes(item.total)
            })
            .text_xs()
            .line_height(px(16.0))
            .font_weight(FontWeight::NORMAL)
            .font_family("monospace")
            .self_start()
            .number_of_lines(1)
            .text_overflow(nsh_core::EllipsizeMode::Clip);
            if item.status == TaskStatus::Running {
                view()
                    .gap_1()
                    .child(crate::features::library::presentation::task_progress(
                        item.percent(),
                    ))
                    .child(size.text_color(move || theme().muted_foreground))
                    .into_element()
            } else {
                size.into_element()
            }
        })
    };
    let actions = move || {
        view()
            .flex_row()
            .gap_1()
            .child(when(
                move || {
                    item.get()
                        .is_some_and(|item| item.status == TaskStatus::Running)
                },
                move || {
                    crate::features::library::presentation::library_icon(
                        ui::Icon::Pause,
                        move || tr("tasks.actions.stop"),
                    )
                    .disabled(busy)
                    .on_press(move || {
                        if let Some(item) = item.get_untracked() {
                            send(TaskIntent::Stop(item.id));
                        }
                    })
                },
            ))
            .child(when(
                move || {
                    item.get().is_some_and(|item| {
                        matches!(item.status, TaskStatus::Failed | TaskStatus::Stopped)
                    })
                },
                move || {
                    crate::features::library::presentation::library_icon(
                        ui::Icon::Retry,
                        move || tr("tasks.actions.retry"),
                    )
                    .disabled(busy)
                    .on_press(move || {
                        if let Some(item) = item.get_untracked() {
                            send(TaskIntent::Retry(vec![item.id]));
                        }
                    })
                },
            ))
            .child(when(
                move || {
                    item.get()
                        .is_some_and(|item| item.status == TaskStatus::Completed)
                },
                move || {
                    crate::features::library::presentation::library_icon(
                        ui::Icon::Folder,
                        move || {
                            tr(if is_desktop() {
                                "tasks.actions.openFolder"
                            } else {
                                "nsh.exportFile"
                            })
                        },
                    )
                    .disabled(busy)
                    .on_press(move || {
                        if let Some(item) = item.get_untracked() {
                            send(TaskIntent::Folder(item.id));
                        }
                    })
                },
            ))
            .child(
                crate::features::library::presentation::library_icon(ui::Icon::Delete, move || {
                    tr("tasks.actions.remove")
                })
                .disabled(busy)
                .on_press(move || {
                    if let Some(item) = item.get_untracked() {
                        send(TaskIntent::Remove(vec![item.id]));
                    }
                }),
            )
    };
    if !is_desktop() {
        return view()
            .flex_row()
            .items_start()
            .gap_3()
            .p_3()
            .rounded(ui::radii::control())
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().card)
            .style_when(move || item.get().is_none(), |style| style.hidden())
            .style_when(
                move || {
                    item.get()
                        .is_some_and(|item| selected.with(|selected| selected.contains(&item.id)))
                },
                |style| style.bg(move || theme().muted),
            )
            .child(checkbox())
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_1()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(title().flex_1().min_w(px(0.0)))
                            .child(status_badge()),
                    )
                    .child(error())
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                text(move || {
                                    item.get().map_or_else(SharedString::default, |item| {
                                        tr("common.episodeCount")
                                            .replace("{count}", &item.vid_index.to_string())
                                            .into()
                                    })
                                })
                                .text_xs()
                                .line_height(px(16.0))
                                .flex_shrink_0()
                                .text_color(move || theme().muted_foreground),
                            )
                            .child(view().flex_1().min_w(px(0.0)).child(size())),
                    )
                    .child(actions().flex_wrap()),
            )
            .into_element();
    }
    crate::features::library::presentation::task_table_row(false)
        .style_when(move || item.get().is_none(), |style| style.hidden())
        .style_when(
            move || {
                item.get()
                    .is_some_and(|item| selected.with(|selected| selected.contains(&item.id)))
            },
            |style| style.bg(move || theme().muted),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Select,
                compact,
            )
            .child(checkbox()),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Title,
                compact,
            )
            .child(title())
            .child(error()),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Episode,
                compact,
            )
            .child(
                text(move || {
                    item.get()
                        .map(|item| item.vid_index.to_string())
                        .unwrap_or_default()
                })
                .text_sm()
                .line_height(px(20.0))
                .font_weight(FontWeight::NORMAL),
            ),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Status,
                compact,
            )
            .child(status_badge()),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Size,
                compact,
            )
            .child(size()),
        )
        .child(
            crate::features::library::presentation::task_cell(
                crate::features::library::presentation::TaskColumn::Actions,
                compact,
            )
            .p_2()
            .child(actions()),
        )
        .into_element()
}

fn status_label(status: TaskStatus) -> SharedString {
    tr(match status {
        TaskStatus::Running => "tasks.status.running",
        TaskStatus::Pending => "tasks.status.pending",
        TaskStatus::Completed => "tasks.status.completed",
        TaskStatus::Failed => "tasks.status.failed",
        TaskStatus::Stopped => "tasks.status.stopped",
    })
}
