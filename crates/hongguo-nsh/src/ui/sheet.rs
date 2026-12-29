use crate::i18n::tr;
use crate::ui::ButtonVariant;
use crate::ui::button;
use nsh_base::{SheetEvent, theme};
use nsh_core::prelude::*;

const DESKTOP_WIDTH: f32 = 480.0;
const MOBILE_HEIGHT_RATIO: f32 = 0.82;
/// Upper bound of the phone sheet that hugs its content (`sheet_fit`).
pub(crate) const MOBILE_FIT_MAX_RATIO: f32 = 0.93;
const BACKDROP_OPACITY: f32 = 0.8;
const CONTENT_PADDING: f32 = 16.0;

pub(crate) fn sheet<E: IntoElement>(
    open: Signal<bool>,
    title: impl IntoReactive<SharedString>,
    content: impl Fn() -> E + 'static,
) -> nsh_base::SheetElement {
    sheet_inner(open, title, content, false)
}

/// A phone bottom sheet that is only as tall as its content, up to
/// [`MOBILE_FIT_MAX_RATIO`] of the window. The content keeps its natural
/// height and the caller bounds its own scrolling region. Desktop keeps the
/// full-height side sheet of [`sheet`].
pub(crate) fn sheet_fit<E: IntoElement>(
    open: Signal<bool>,
    title: impl IntoReactive<SharedString>,
    content: impl Fn() -> E + 'static,
) -> nsh_base::SheetElement {
    sheet_inner(open, title, content, true)
}

fn panel_header(open: Signal<bool>, title: impl IntoReactive<SharedString>) -> View {
    let label = title.into_reactive();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            text(move || label.get())
                .flex_1()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            button(move || tr("common.close"), ButtonVariant::Quiet)
                .on_press(move || open.set(false)),
        )
}

fn sheet_inner<E: IntoElement>(
    open: Signal<bool>,
    title: impl IntoReactive<SharedString>,
    content: impl Fn() -> E + 'static,
    fit: bool,
) -> nsh_base::SheetElement {
    let title = title.into_reactive();
    nsh_base::sheet()
        .open(move || Some(open.get()))
        .side(move || {
            if is_desktop() {
                Placement::Right
            } else {
                Placement::Bottom
            }
        })
        .close_on_swipe(move || !is_desktop())
        .on_open_change(move |event: &SheetEvent| {
            if let SheetEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .backdrop_style(|style| style.bg(move || theme().background.opacity(BACKDROP_OPACITY)))
        .popup_style(move |style| {
            let style = style
                .w(move || {
                    px(if is_desktop() {
                        window().width.0.min(DESKTOP_WIDTH)
                    } else {
                        window().width.0
                    })
                })
                .rounded(move || {
                    if is_desktop() {
                        theme().radius
                    } else {
                        px(0.0)
                    }
                })
                .rounded_t(move || {
                    if is_desktop() {
                        theme().radius
                    } else {
                        crate::ui::radii::card()
                    }
                })
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground);
            if is_desktop() {
                style.h(move || px(window().height.0))
            } else if fit {
                style.max_h(move || px(window().height.0 * MOBILE_FIT_MAX_RATIO))
            } else {
                style.h(move || px(window().height.0 * MOBILE_HEIGHT_RATIO))
            }
        })
        .child(dynamic(move || {
            let label = title.clone();
            if fit && !is_desktop() {
                view().pb_keyboard().child(
                    view()
                        .w_full()
                        .gap_3()
                        .pt(px(CONTENT_PADDING))
                        .pr_safe_area_plus(px(CONTENT_PADDING))
                        .pb_safe_area_plus(px(CONTENT_PADDING))
                        .pl_safe_area_plus(px(CONTENT_PADDING))
                        .child(panel_header(open, label))
                        .child(content()),
                )
            } else {
                view().flex_1().pb_keyboard().child(
                    view()
                        .flex_1()
                        .gap_3()
                        .pt(move || {
                            px(
                                CONTENT_PADDING
                                    + if is_desktop() { safe_area().top.0 } else { 0.0 },
                            )
                        })
                        .pr_safe_area_plus(px(CONTENT_PADDING))
                        .pb_safe_area_plus(px(CONTENT_PADDING))
                        .pl_safe_area_plus(px(CONTENT_PADDING))
                        .child(panel_header(open, label))
                        .child(content()),
                )
            }
        }))
}
