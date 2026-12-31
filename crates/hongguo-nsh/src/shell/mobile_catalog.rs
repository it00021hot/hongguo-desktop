use crate::{
    i18n::tr,
    navigation::{Navigation, Route},
    ui,
};
use nsh_base::theme;
use nsh_core::prelude::*;

fn control_height_value() -> f32 {
    if is_desktop() {
        32.0
    } else if os() == nsh_core::platform::Os::Ios {
        44.0
    } else {
        48.0
    }
}

fn control_height() -> Points {
    px(control_height_value())
}

pub(crate) fn mobile_catalog_header(nav: Navigation, channels: impl IntoElement) -> View {
    let mut header = view()
        .h(control_height())
        .flex_shrink_0()
        .flex_row()
        .items_center()
        // 与右侧「搜索按钮 48dp + 右边距 12dp」对称，频道组才真正按整屏中线居中。
        .pl(px(60.0))
        .pr_3();
    header = header.style_when(
        move || {
            super::chrome_hidden(nav)
                || super::PlayerOverlay::comments_open()
                || super::PlayerOverlay::binge()
        },
        |style| style.hidden(),
    );
    header
        .child(
            scroll().horizontal().flex_1().min_w_0().h_full().child(
                view()
                    .min_w(percentage(1.0))
                    .h_full()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .child(channels),
            ),
        )
        .child(
            ui::controls::surface_height(ui::ButtonVariant::Quiet, control_height_value())
                .accessibility_label(move || tr("search.submit"))
                .flex_shrink_0()
                .size(control_height())
                .min_h(control_height())
                .p_0()
                .text_color(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                })
                .child(ui::icon(ui::Icon::Search).size_5())
                .on_press(move || nav.push(Route::Browse)),
        )
}

pub(crate) fn mobile_channel_tab(
    label: impl IntoReactive<SharedString>,
    selected: impl IntoReactive<bool>,
    pending: impl IntoReactive<bool>,
) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    let selected = selected.into_reactive();
    let selected = computed(move || selected.get());
    let pending = pending.into_reactive();
    let pending = computed(move || pending.get());
    nsh_base::button()
        .accessibility_label(move || label.get())
        .min_w(px(42.0))
        .hit_slop(move || EdgeInsets::all(px(3.0)))
        .h(control_height())
        .min_h(control_height())
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .px_1()
        .py_0()
        .relative()
        .rounded(px(0.0))
        .bg(move || theme().background.opacity(0.0))
        .selected(selected)
        .selected_style(|style| {
            style.text_color(move || {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
            })
        })
        .hover(|style| {
            style.text_color(move || {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
                    .opacity(0.88)
            })
        })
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
        .text_color(move || {
            if selected.get() {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
            } else {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
                    .opacity(0.68)
            }
        })
        .child(
            text(label)
                .text_base()
                .style_when(is_desktop, |style| style.text_sm())
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        )
        .child(when(pending, move || {
            view()
                .absolute()
                .bottom_1()
                .w_4()
                .h(px(2.0))
                .rounded_full()
                .bg(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                })
                .style_when(reduce_motion, |style| style.animate_none())
                .animate_pulse()
        }))
}
