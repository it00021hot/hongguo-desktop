//! Shared visual style for page-level filter and category choices.
use nsh_base::theme;
use nsh_core::{
    element::{ComponentBuilder, StyleRefinement, Styled},
    prelude::*,
};

use super::{controls, motion, palette};

/// Mobile filter labels keep a compact visual pill while their touch target
/// grows to the platform's 48dp minimum through hit slop.
const MOBILE_PILL_HEIGHT: f32 = 28.0;

pub(crate) fn filter_pill(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    pill(
        nsh_base::button().hit_slop(touch_slop(pill_height(false))),
        false,
    )
    .selected_style(selected)
    .child(text(label).text_sm().line_height(px(20.0)))
}

pub(crate) fn filter_toggle(label: impl IntoReactive<SharedString>) -> nsh_base::ToggleElement {
    pill(
        nsh_base::toggle().hit_slop(touch_slop(pill_height(false))),
        false,
    )
    .pressed_style(selected)
    .child(text(label).text_sm().line_height(px(20.0)))
}

pub(crate) fn compact_pill_action(
    label: impl IntoReactive<SharedString>,
) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let name = label.clone();
    pill(
        nsh_base::button().hit_slop(touch_slop(pill_height(true))),
        true,
    )
    .accessibility_label(move || name.get())
    .child(text(label).text_xs().line_height(px(16.0)))
}

fn pill_height(compact_action: bool) -> f32 {
    if compact_action {
        controls::COMPACT_CONTROL_HEIGHT
    } else if is_desktop() {
        controls::DESKTOP_CONTROL_HEIGHT
    } else {
        MOBILE_PILL_HEIGHT
    }
}

fn touch_slop(height: f32) -> EdgeInsets {
    if is_desktop() {
        EdgeInsets::default()
    } else {
        EdgeInsets::all(px(((48.0 - height) * 0.5).max(0.0)))
    }
}

fn pill<T: Styled + ComponentBuilder>(element: T, compact_action: bool) -> T {
    let height = px(pill_height(compact_action));
    element
        .min_h(height)
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .px(px(if compact_action { 12.0 } else { 16.0 }))
        .py_0()
        .rounded_full()
        .bg(move || {
            if compact_action {
                palette::selection_background()
            } else {
                theme().muted
            }
        })
        .text_color(move || {
            if compact_action {
                palette::selection_foreground()
            } else {
                theme().muted_foreground
            }
        })
        .font_weight(if compact_action {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .hover(move |style| {
            if compact_action {
                style.opacity(0.9)
            } else {
                palette::highlighted(style)
                    .selected(selected)
                    .aria_pressed(selected)
            }
        })
        .active(|style| {
            style.opacity(0.8).scale(move || {
                if reduce_motion() {
                    1.0
                } else {
                    motion::PRESS_SCALE
                }
            })
        })
        .disabled_style(palette::disabled)
        .focus_visible(crate::ui::palette::keyboard_focus)
        .transition()
        .duration(move || {
            if reduce_motion() {
                0.0
            } else {
                motion::FAST_MS
            }
        })
        .ease_out()
}

fn selected(style: StyleRefinement) -> StyleRefinement {
    palette::selected(style)
        .border(px(0.0))
        .font_weight(FontWeight::MEDIUM)
}
