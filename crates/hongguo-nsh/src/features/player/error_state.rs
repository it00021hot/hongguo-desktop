use crate::{bridge::Failure, i18n::tr, ui};
use nsh_base::theme;
use nsh_core::prelude::*;

fn may_retry(error: Option<&Failure>) -> bool {
    error.is_none_or(Failure::can_retry)
}

pub(super) fn retry(error: Option<&Failure>, action: impl FnOnce()) {
    if may_retry(error) {
        action();
    }
}

fn video_surface() -> nsh_core::element::AdaptiveColor {
    theme().color("video-surface").expect("video surface token")
}

fn video_controls() -> nsh_core::element::AdaptiveColor {
    theme()
        .color("video-controls")
        .expect("video controls token")
}

/// Cold-start loading spinner over the video. Mobile keeps the fixed white
/// video ink so the spinner stays legible on the black stage in both themes.
pub(super) fn loading() -> View {
    if is_desktop() {
        return ui::loading::indicator("common.loading");
    }
    view()
        .role(AccessibilityRole::Group)
        .label(move || tr("common.loading"))
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .child(
            ui::loading::spinner()
                .size_6()
                .text_color(video_controls)
                .accessible(false),
        )
}

/// Short status line shown over the video (relay notices, recoverable errors).
pub(super) fn status(message: impl IntoReactive<SharedString>) -> View {
    let message = message.into_reactive();
    let visible = message.clone();
    if is_desktop() {
        return ui::status(move || message.get());
    }
    view()
        .style_when(move || visible.get().is_empty(), |style| style.hidden())
        .max_w(move || px((window().width.0 - 64.0).max(200.0)))
        .px_3()
        .py_1p5()
        .rounded_full()
        .bg(move || video_surface().opacity(0.6))
        .text_color(video_controls)
        .pointer_events(PointerEvents::None)
        .child(
            text(move || message.get())
                .text_sm()
                .line_height(px(20.0))
                .text_color(video_controls),
        )
}

/// Buffering hint with a spinner; text alone leaves the wait ambiguous.
pub(super) fn buffering() -> View {
    if is_desktop() {
        return ui::status(move || tr("player.bufferingShort"));
    }
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_1p5()
        .rounded_full()
        .bg(move || video_surface().opacity(0.6))
        .text_color(video_controls)
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .child(ui::loading::spinner().size_4().accessible(false))
        .child(
            text(move || tr("player.bufferingShort"))
                .text_sm()
                .line_height(px(20.0))
                .text_color(video_controls),
        )
}

pub(super) fn panel(
    error: Memo<Option<Failure>>,
    message: Memo<SharedString>,
    on_retry: impl Fn() + Copy + 'static,
) -> View {
    let retry = when(
        move || error.with(|error| may_retry(error.as_ref())),
        move || {
            ui::button(move || tr("common.retry"), ui::ButtonVariant::Secondary).on_press(on_retry)
        },
    );
    if is_desktop() {
        return ui::status(message).child(retry);
    }
    view()
        .flex_col()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .rounded(crate::ui::radii::card())
        .bg(move || theme().popover)
        .text_color(move || theme().popover_foreground)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(move || message.get())
                .text_sm()
                .line_height(px(20.0))
                .text_color(move || theme().popover_foreground)
                .text_center(),
        )
        .child(retry)
}
