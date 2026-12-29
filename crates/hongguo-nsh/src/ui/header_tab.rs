use nsh_base::theme;
use nsh_core::prelude::*;

pub(crate) fn header_tab(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    let height = move || {
        px(if is_desktop() {
            24.0
        } else if os() == nsh_core::platform::Os::Ios {
            44.0
        } else {
            48.0
        })
    };
    nsh_base::button()
        .min_h(height)
        .px(move || px(if is_desktop() { 12.0 } else { 16.0 }))
        .py_1()
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(move || theme().background.opacity(0.0))
        .text_color(move || theme().muted_foreground)
        .selected_style(super::palette::selected)
        .hover(super::palette::highlighted)
        .active(|style| style.opacity(0.75))
        .focus_visible(crate::ui::palette::keyboard_focus)
        .transition()
        .duration(move || {
            if reduce_motion() {
                0.0
            } else {
                crate::ui::motion::FAST_MS
            }
        })
        .child(
            text(label)
                .text_xs()
                .style_when(move || !is_desktop(), |style| style.text_base())
                .line_height(move || px(if is_desktop() { 16.0 } else { 20.0 }))
                .font_weight(FontWeight::NORMAL),
        )
}
