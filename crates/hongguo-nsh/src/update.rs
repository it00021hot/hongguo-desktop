use crate::i18n::tr;
use nsh_base::theme;
use nsh_core::prelude::*;
use std::future::Future;

mod desktop;
const RELEASES: &str = "https://github.com/it00021hot/hongguo-desktop/releases/latest";
const DISMISSED_KEY: &str = "hongguo.update.dismissedVersion";

#[derive(Clone, Copy)]
struct Updates {
    owner: Owner,
    busy: Signal<bool>,
    checked: Signal<bool>,
    available: Signal<Option<nsh_updater::Available>>,
    downloaded: Signal<Option<std::path::PathBuf>>,
    operation: Signal<&'static str>,
    prompt: Signal<bool>,
    dialog_feedback: Signal<SharedString>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            owner: Owner::current(),
            busy: signal(false),
            checked: signal(false),
            available: signal(None),
            downloaded: signal(None),
            operation: signal("update.checking"),
            prompt: signal(false),
            dialog_feedback: signal(SharedString::default()),
        }
    }
}

pub(crate) fn check_on_startup() {
    if is_desktop() {
        let updates = global::<Updates>().get_untracked();
        if !updates.checked.get_untracked() {
            updates.check(None);
        }
    }
}

impl Updates {
    fn check(self, feedback: Option<Signal<SharedString>>) {
        let manual = feedback.is_some();
        self.run("update.checking", feedback, async move {
            let update = desktop::check().await?;
            if let Some(feedback) = feedback {
                feedback.try_set(update.as_ref().map_or_else(
                    || tr("update.upToDate"),
                    |available| {
                        tr("update.newVersionAvailable")
                            .replace("{version}", &available.version)
                            .into()
                    },
                ));
            }
            let show_prompt = update.as_ref().is_some_and(|available| {
                manual
                    || nsh_core::storage::Storage::get_item(DISMISSED_KEY).as_deref()
                        != Some(available.version.as_str())
            });
            if show_prompt {
                self.dialog_feedback.set(SharedString::default());
                self.prompt.set(true);
            } else if self.prompt.get_untracked() {
                self.prompt.set(false);
            }
            self.available.set(update);
            self.checked.set(true);
            Ok(())
        });
    }

    fn dismiss_prompt(self) {
        self.prompt.set(false);
        let Some(update) = self.available.get_untracked() else {
            return;
        };
        if let Err(error) = nsh_core::storage::Storage::set_item(DISMISSED_KEY, &update.version) {
            log::warn!("[NSH update] remember dismissed version failed: {error}");
        }
    }

    fn activate(self, feedback: Signal<SharedString>) {
        if !is_desktop() {
            self.run("update.checking", Some(feedback), async {
                if open_url(RELEASES).await {
                    Ok(())
                } else {
                    Err(tr("update.releaseOpenFailed").to_string())
                }
            });
        } else if let Some(path) = self.downloaded.get_untracked() {
            self.run("update.installing", Some(feedback), async move {
                let update = self
                    .available
                    .get_untracked()
                    .ok_or("missing update metadata")?;
                desktop::install(path, update).await
            });
        } else if let Some(update) = self.available.get_untracked() {
            self.run("update.downloadingArchive", Some(feedback), async move {
                let path = desktop::download(update).await?;
                self.downloaded.set(Some(path));
                Ok(())
            });
        } else {
            self.check(Some(feedback));
        }
    }

    fn run(
        self,
        operation: &'static str,
        feedback: Option<Signal<SharedString>>,
        work: impl Future<Output = Result<(), String>> + 'static,
    ) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        if let Some(feedback) = feedback {
            feedback.set(SharedString::default());
        }
        self.operation.set(operation);
        self.owner.run(move || {
            spawn(async move {
                let start = nsh_core::time::now();
                log::info!("[NSH update] operation started operation={operation}");
                let result = work.await;
                let elapsed_ms = start.elapsed().as_millis();
                match result {
                    Ok(()) => log::info!(
                        "[NSH update] operation completed operation={operation} elapsedMs={elapsed_ms}"
                    ),
                    Err(error) => {
                        log::error!(
                            "[NSH update] operation failed operation={operation} elapsedMs={elapsed_ms}: {error}"
                        );
                        let message = tr(match operation {
                            "update.installing" => "update.installFailed",
                            "update.downloadingArchive" => "update.downloadFailed",
                            _ => "update.checkFailed",
                        });
                        if let Some(feedback) = feedback {
                            feedback.try_set(message.replace("{error}", &error).into());
                        }
                    }
                }
                self.busy.set(false);
            });
        });
    }
}

pub(crate) fn card(feedback: Signal<SharedString>) -> View {
    let updates = global::<Updates>().get_untracked();
    let Updates {
        busy,
        available,
        downloaded,
        operation,
        ..
    } = updates;
    crate::features::settings::presentation::form_surface(
        view()
            .gap_1p5()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        text(move || tr("update.appTitle"))
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(view().flex_1())
                    .child(
                        crate::features::settings::presentation::update_action(
                            move || {
                                tr(if busy.get() {
                                    operation.get()
                                } else if downloaded.get().is_some() {
                                    "update.installNow"
                                } else if available.get().is_some() {
                                    "update.download"
                                } else {
                                    "update.checkUpdate"
                                })
                            },
                            computed(move || available.get().is_some()),
                        )
                        .disabled(busy)
                        .on_press(move || updates.activate(feedback)),
                    ),
            )
            .child(crate::features::settings::presentation::form_hint(
                move || {
                    let version =
                        tr("update.versionLine").replace("{version}", &crate::metadata().version);
                    if let Some(available) = available.get() {
                        format!(
                            "{version} · {}",
                            tr("update.newVersionAvailable")
                                .replace("{version}", &available.version)
                        )
                    } else {
                        version
                    }
                },
            ))
            .child(when(
                move || available.get().is_some(),
                move || {
                    crate::features::settings::presentation::form_description(move || {
                        if downloaded.get().is_some() {
                            tr("update.downloadedNote")
                        } else if let Some(notes) = available
                            .get()
                            .and_then(|update| update.notes)
                            .map(|notes| notes.trim().to_owned())
                            .filter(|notes| !notes.is_empty())
                        {
                            notes.into()
                        } else {
                            tr("update.nshReleaseNote")
                        }
                    })
                },
            )),
    )
}

/// Startup update prompt: shows the new version and its notes, starts the same
/// verified download/install flow as the settings card, and remembers a
/// dismissed version so it does not interrupt every launch.
pub(crate) fn available_dialog() -> View {
    let updates = global::<Updates>().get_untracked();
    let Updates {
        busy,
        available,
        downloaded,
        operation,
        prompt,
        dialog_feedback: feedback,
        ..
    } = updates;
    view().child(when(
        move || prompt.get() && available.get().is_some(),
        move || {
            nsh_base::dialog()
                .label(move || {
                    available
                        .get()
                        .map_or_else(SharedString::default, |update| {
                            tr("update.dialogTitle")
                                .replace("{version}", &update.version)
                                .into()
                        })
                })
                .animation(move || {
                    if reduce_motion() {
                        ModalAnimation::None
                    } else {
                        ModalAnimation::Fade
                    }
                })
                .close_on_escape(true)
                .close_on_backdrop_press(true)
                .on_cancel(move || updates.dismiss_prompt())
                .child(
                    view()
                        .flex_1()
                        .pb_keyboard()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .bg(move || {
                            theme()
                                .color("dialog-backdrop")
                                .expect("dialog backdrop token")
                        })
                        .child(
                            view()
                                .test_id("update-dialog")
                                .w(px(512.0))
                                .max_w(percentage(1.0))
                                .max_h(percentage(0.9))
                                .p_6()
                                .gap_4()
                                .rounded(move || theme().radius)
                                .border_1()
                                .border_color(move || theme().border)
                                .bg(move || theme().background)
                                .text_color(move || theme().foreground)
                                .shadow_lg()
                                .child(
                                    view()
                                        .w_full()
                                        .gap_2()
                                        .child(
                                            text(move || {
                                                available.get().map_or_else(
                                                    SharedString::default,
                                                    |update| {
                                                        tr("update.dialogTitle")
                                                            .replace("{version}", &update.version)
                                                            .into()
                                                    },
                                                )
                                            })
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(
                                            scroll().w_full().max_h(px(200.0)).child(
                                                text(move || {
                                                    available
                                                        .get()
                                                        .and_then(|update| update.notes)
                                                        .map(|notes| notes.trim().to_owned())
                                                        .filter(|notes| !notes.is_empty())
                                                        .map_or_else(
                                                            || tr("update.noChangelog"),
                                                            SharedString::from,
                                                        )
                                                })
                                                .text_sm()
                                                .line_height(px(20.0))
                                                .text_color(move || theme().muted_foreground),
                                            ),
                                        ),
                                )
                                .child(when(
                                    move || {
                                        busy.get() && operation.get() == "update.downloadingArchive"
                                    },
                                    move || {
                                        text(move || tr("update.downloadingNote"))
                                            .text_sm()
                                            .text_color(move || theme().muted_foreground)
                                    },
                                ))
                                .child(when(
                                    move || downloaded.get().is_some(),
                                    move || {
                                        text(move || tr("update.downloadedNote"))
                                            .text_sm()
                                            .text_color(move || theme().muted_foreground)
                                    },
                                ))
                                .child(crate::ui::status(feedback))
                                .child(
                                    view()
                                        .flex_row()
                                        .justify_end()
                                        .gap_2()
                                        .child(
                                            crate::ui::button(
                                                move || tr("update.later"),
                                                crate::ui::ButtonVariant::Secondary,
                                            )
                                            .h(move || px(if is_desktop() { 36.0 } else { 48.0 }))
                                            .py_0()
                                            .on_press(move || updates.dismiss_prompt()),
                                        )
                                        .child(
                                            crate::ui::button(
                                                move || {
                                                    tr(if busy.get() {
                                                        operation.get()
                                                    } else if downloaded.get().is_some() {
                                                        "update.installNow"
                                                    } else if available.get().is_some() {
                                                        if feedback.get().is_empty() {
                                                            "update.download"
                                                        } else {
                                                            "update.retry"
                                                        }
                                                    } else {
                                                        "update.checkUpdate"
                                                    })
                                                },
                                                crate::ui::ButtonVariant::Primary,
                                            )
                                            .h(move || px(if is_desktop() { 36.0 } else { 48.0 }))
                                            .py_0()
                                            .disabled(busy)
                                            .on_press(move || updates.activate(feedback)),
                                        ),
                                ),
                        ),
                )
        },
    ))
}
