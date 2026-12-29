use nsh_base::theme;
use nsh_core::prelude::*;

pub(crate) fn navigation_tab(
    label: impl IntoReactive<SharedString>,
    selected: Memo<bool>,
) -> nsh_base::ButtonElement {
    super::controls::surface(super::controls::ButtonVariant::Quiet)
        .rounded(px(0.0))
        .border_b(px(2.0))
        .border_color(move || {
            if selected.get() {
                theme().primary
            } else {
                theme().background.opacity(0.0)
            }
        })
        .selected(selected)
        .selected_style(super::palette::selected_label)
        .hover(super::palette::highlighted_label)
        .child(
            text(label)
                .text_sm()
                .style_when(move || !is_desktop(), |style| style.text_base())
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM),
        )
}

pub(crate) fn profile_action(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    if !is_desktop() {
        return nsh_base::button()
            .accessibility_label(move || label.get())
            .min_h_12()
            .min_w(px(80.0))
            .items_center()
            .justify_center()
            .disabled_style(|style| style.opacity(0.45))
            .active(|style| style.opacity(0.8))
            .focus_visible(crate::ui::palette::keyboard_focus)
            .transition()
            .duration(move || {
                if reduce_motion() {
                    0.0
                } else {
                    crate::ui::motion::FAST_MS
                }
            })
            .ease_out()
            .child(
                view()
                    .h_8()
                    .px_4()
                    .items_center()
                    .justify_center()
                    .rounded(super::radii::control())
                    .bg(move || theme().primary)
                    .text_color(move || theme().primary_foreground)
                    .child(text(label).text_base().font_weight(FontWeight::MEDIUM)),
            );
    }
    super::button(label, super::ButtonVariant::Primary)
}
