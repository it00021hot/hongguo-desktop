use crate::ui::ButtonVariant;
use crate::ui::Icon;
use crate::ui::icon;
use nsh_base::theme;
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

const DISABLED_CONTROL_OPACITY: f32 = 0.45;

pub(crate) fn player_ink() -> nsh_core::element::AdaptiveColor {
    theme()
        .color("video-controls")
        .expect("video controls token")
}

pub(crate) fn player_source_motion(direction: i32) -> Motion {
    use crate::ui::motion::{PLAYER_ENTER_DISTANCE, PLAYER_ENTER_MS};
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(PLAYER_ENTER_MS).easing(Easing::EaseOut))
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(
                MotionChannel::TranslateY,
                [PLAYER_ENTER_DISTANCE * direction as f32, 0.0],
            ),
    )
}

pub(crate) fn player_crossfade() -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(crate::ui::motion::PLAYER_CROSSFADE_MS).easing(Easing::EaseOut),
    )
    .values(MotionChannel::Opacity, [0.0, 1.0])
}

pub(crate) fn player_stage() -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .bg(move || theme().color("video-surface").expect("video surface token"))
        .text_color(player_ink)
}

pub(crate) fn player_badge(label: impl IntoReactive<SharedString>) -> View {
    view()
        .px_1()
        .py(px(1.0))
        .rounded(px(2.0))
        .bg(move || {
            theme()
                .color("video-controls-hover")
                .expect("video hover token")
        })
        .child(
            text(label)
                .text_size(px(10.0))
                .line_height(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                }),
        )
}

pub(crate) fn player_campaign_badge(label: impl IntoReactive<SharedString>) -> View {
    player_badge(label).bg(move || theme().color("hot").expect("hot token").opacity(0.9))
}

pub(crate) fn player_heat_pill(label: impl IntoReactive<SharedString>) -> View {
    let label = label.into_reactive();
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .self_start()
        .max_w(px(280.0))
        .px(px(10.0))
        .py(px(4.0))
        .rounded_full()
        .bg(move || theme().color("hot").expect("hot token").opacity(0.92))
        .child(
            icon(Icon::Trophy)
                .size(px(12.0))
                .flex_shrink_0()
                .text_color(player_ink),
        )
        .child(
            text(move || label.get())
                .text_size(px(11.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(player_ink)
                .number_of_lines(1),
        )
}

pub(crate) fn player_tag_chip(label: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_shrink_0()
        .px_2()
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(move || player_ink().opacity(0.2))
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || player_ink().opacity(0.92))
                .number_of_lines(1),
        )
}

pub(crate) fn player_binge(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    if !is_desktop() {
        return player_surface()
            .w_full()
            .h_12()
            .min_h_12()
            .px_4()
            .py_0()
            .rounded_lg()
            .flex_row()
            .items_center()
            .justify_start()
            .gap_2()
            .bg(move || player_ink().opacity(0.0))
            .text_color(player_ink)
            .child(
                crate::ui::icon(Icon::VideoPlay)
                    .size_4()
                    .flex_shrink_0()
                    .text_color(player_ink),
            )
            .child(text(label).text_sm().min_w_0().flex_1().number_of_lines(1))
            .child(
                crate::ui::icon(Icon::Dropdown)
                    .size_4()
                    .flex_shrink_0()
                    .rotate(deg(-90.0)),
            );
    }
    player_control(label)
        .w_full()
        .h_10()
        .min_h(px(40.0))
        .rounded(crate::ui::radii::control)
        .bg(move || theme().color("video-binge").expect("video binge token"))
        .hover(|style| {
            style.bg(move || {
                theme()
                    .color("video-binge-hover")
                    .expect("video binge hover token")
            })
        })
}

pub(crate) fn player_control(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    player_surface().child(
        text(label)
            .text_sm()
            .line_height(px(20.0))
            .min_w_0()
            .flex_shrink(1.0)
            .number_of_lines(1)
            .font_weight(FontWeight::NORMAL),
    )
}

pub(crate) fn player_phone_rate(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    player_surface()
        .min_h(move || px(if is_desktop() { 24.0 } else { 48.0 }))
        .h(move || px(if is_desktop() { 24.0 } else { 48.0 }))
        .min_w(move || px(if is_desktop() { 0.0 } else { 48.0 }))
        .p_0()
        .rounded_full()
        .child(
            view()
                .h(move || px(if is_desktop() { 24.0 } else { 32.0 }))
                .px_2p5()
                .items_center()
                .justify_center()
                .rounded_full()
                .pointer_events(PointerEvents::None)
                .bg(move || {
                    theme()
                        .color("video-surface")
                        .expect("video surface token")
                        .opacity(0.35)
                })
                .child(
                    text(label)
                        .text_xs()
                        .line_height(px(16.0))
                        .style_when(
                            move || !is_desktop(),
                            |style| style.text_sm().line_height(px(20.0)),
                        )
                        .font_family("monospace")
                        .font_weight(FontWeight::NORMAL),
                ),
        )
}

pub(crate) fn player_phone_time(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .text_size(px(10.0))
        .line_height(px(15.0))
        .style_when(
            move || !is_desktop(),
            |style| style.text_xs().line_height(px(16.0)),
        )
        .font_family("monospace")
        .font_weight(FontWeight::NORMAL)
        .text_color(move || player_ink().opacity(0.7))
}

pub(crate) fn player_pause_indicator(paused: Signal<bool>) -> View {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .items_center()
        .justify_center()
        .opacity(move || if paused.get() { 1.0_f32 } else { 0.0_f32 })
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
                .size_20()
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || {
                    theme()
                        .color("video-surface")
                        .expect("video surface token")
                        .opacity(0.45)
                })
                .child(
                    icon(Icon::Play)
                        .size_10()
                        .fill_current()
                        .text_color(player_ink),
                ),
        )
}

pub(crate) fn player_title(label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    player_surface()
        .min_h(move || px(if is_desktop() { 0.0 } else { 48.0 }))
        .h(auto())
        .flex_shrink(1.0)
        .min_w_0()
        .p_0()
        .child(
            text(label)
                .text_sm()
                .line_height(px(20.0))
                .min_w_0()
                .number_of_lines(move || if is_desktop() { 0_u32 } else { 2_u32 })
                .style_when(
                    move || !is_desktop(),
                    |style| style.text_base().line_height(px(24.0)),
                )
                .font_weight(FontWeight::SEMIBOLD),
        )
}

pub(crate) fn player_episode_label(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .text_xs()
        .line_height(px(20.0))
        .style_when(move || !is_desktop(), |style| style.text_sm())
        .font_weight(FontWeight::NORMAL)
        .text_color(move || player_ink().opacity(0.7))
}

pub(crate) fn player_surface() -> nsh_base::ButtonElement {
    let highlight = || {
        theme()
            .color("video-controls-hover")
            .expect("video controls hover token")
    };
    let selected_ink = || {
        theme()
            .color("video-controls-selected")
            .expect("video controls selected token")
    };
    crate::ui::controls::surface(ButtonVariant::Quiet)
        .flex_shrink_0()
        .bg(nsh_core::Color::TRANSPARENT)
        .min_h(px(if is_desktop() { 32.0 } else { 48.0 }))
        .px_2()
        .py_1()
        .text_color(player_ink)
        .hover(|style| style.bg(highlight))
        .selected_style(|style| style.text_color(selected_ink))
        .focus_visible(|style| {
            let selected = |style: StyleRefinement| style.bg(highlight).text_color(selected_ink);
            style
                .bg(highlight)
                .text_color(player_ink)
                .selected(selected)
                .checked(selected)
                .aria_pressed(selected)
        })
        .disabled_style(|style| {
            style
                .bg(nsh_core::Color::TRANSPARENT)
                .text_color(player_ink)
                .opacity(DISABLED_CONTROL_OPACITY)
        })
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PlayerComposerVariant {
    Toolbar,
    Landscape,
    Popover,
}

pub(crate) fn player_send_surface(variant: Memo<PlayerComposerVariant>) -> View {
    view()
        .relative()
        .h(move || {
            px(if variant.get() == PlayerComposerVariant::Landscape {
                36.0
            } else if is_desktop() {
                32.0
            } else {
                48.0
            })
        })
        .w(px(208.0))
        .ml_2()
        .style_when(
            move || variant.get() == PlayerComposerVariant::Landscape,
            |style| style.w_full().max_w(px(260.0)).ml_0().pl_3().pr_1(),
        )
        .min_w(move || {
            px(if variant.get() == PlayerComposerVariant::Toolbar {
                208.0
            } else {
                0.0
            })
        })
        .flex_row()
        .items_center()
        .gap_0p5()
        .pl_2()
        .pr_1()
        .rounded_full()
        .bg(move || {
            if variant.get() == PlayerComposerVariant::Popover {
                theme().muted
            } else {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
                    .opacity(if variant.get() == PlayerComposerVariant::Landscape {
                        0.12
                    } else {
                        0.15
                    })
            }
        })
}

pub(crate) fn player_send_action(
    label: impl IntoReactive<SharedString>,
    variant: Memo<PlayerComposerVariant>,
) -> nsh_base::ButtonElement {
    let landscape = computed(move || variant.get() == PlayerComposerVariant::Landscape);
    player_surface()
        .min_h(move || {
            px(if variant.get() == PlayerComposerVariant::Landscape {
                28.0
            } else {
                24.0
            })
        })
        .h(move || {
            px(if variant.get() == PlayerComposerVariant::Landscape {
                28.0
            } else {
                24.0
            })
        })
        .px_2()
        .py_0()
        .rounded_full()
        .style_when(landscape, |style| {
            style.min_w(move || px(if is_desktop() { 0.0 } else { 48.0 }))
        })
        .hit_slop(move || {
            EdgeInsets::all(px(if !is_desktop() && landscape.get() {
                10.0
            } else {
                0.0
            }))
        })
        .text_color(move || {
            if variant.get() == PlayerComposerVariant::Popover {
                theme().primary_foreground
            } else {
                player_ink()
            }
        })
        .bg(move || {
            if variant.get() == PlayerComposerVariant::Popover {
                theme().primary
            } else {
                theme()
                    .color("video-controls")
                    .expect("video controls token")
                    .opacity(0.15)
            }
        })
        .hover(|style| {
            style.bg(move || {
                if variant.get() == PlayerComposerVariant::Popover {
                    theme().primary.opacity(0.9)
                } else {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                        .opacity(0.25)
                }
            })
        })
        .disabled_style(|style| {
            style
                .opacity(1.0)
                .bg(move || {
                    if variant.get() == PlayerComposerVariant::Popover {
                        theme().muted
                    } else {
                        player_ink().opacity(0.06)
                    }
                })
                .text_color(move || {
                    if variant.get() == PlayerComposerVariant::Popover {
                        theme().muted_foreground
                    } else {
                        player_ink().opacity(0.4)
                    }
                })
        })
        .child(
            text(label)
                .text_xs()
                .line_height(px(16.0))
                .font_weight(FontWeight::NORMAL),
        )
}

pub(crate) fn player_chrome(shown: impl IntoReactive<bool>) -> View {
    let shown = shown.into_reactive();
    let visible = shown.clone();
    view()
        .absolute()
        .inset_0()
        .pointer_events(move || {
            if visible.get() {
                nsh_core::PointerEvents::BoxNone
            } else {
                nsh_core::PointerEvents::None
            }
        })
        .opacity(move || if shown.get() { 1.0_f32 } else { 0.0_f32 })
        .transition()
        .duration(move || {
            if reduce_motion() {
                0.0
            } else {
                crate::ui::motion::CHROME_MS
            }
        })
        .ease_out()
        .child(when(
            move || !is_desktop() && window().height.0 > window().width.0,
            || {
                view()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h_80()
                    .pointer_events(PointerEvents::None)
                    .bg_linear_to_t()
                    .gradient_from(move || {
                        theme()
                            .color("video-surface")
                            .expect("video surface token")
                            .opacity(0.85)
                    })
                    .gradient_to(move || {
                        theme()
                            .color("video-surface")
                            .expect("video surface token")
                            .opacity(0.0)
                    })
            },
        ))
}

/// 横屏顶栏右侧的集数胶囊（官方横屏样式）。
pub(crate) fn player_episode_chip(label: impl IntoReactive<SharedString>) -> View {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    view()
        .flex_shrink_0()
        .style_when(move || label.get().is_empty(), |style| style.hidden())
        .px_2p5()
        .py_0p5()
        .rounded_full()
        .bg(move || {
            theme()
                .color("video-controls")
                .expect("video controls")
                .opacity(0.14)
        })
        .child(
            text(label)
                .text_sm()
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        )
}

/// 手机独立播放页底部的选集条：官方竖屏样式（深灰圆角条，左侧选集信息、右侧收起箭头）。
pub(crate) fn player_mobile_episodes_bar(
    label: impl IntoReactive<SharedString>,
    expanded: impl IntoReactive<bool>,
) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    let expanded = expanded.into_reactive();
    let expanded = computed(move || expanded.get());
    player_surface()
        .flex_1()
        .min_w_0()
        .h(px(48.0))
        .min_h(px(48.0))
        .px_4()
        .py_0()
        .rounded(px(12.0))
        .bg(move || {
            theme()
                .color("video-controls")
                .expect("video controls token")
                .opacity(0.14)
        })
        .flex_row()
        .items_center()
        .justify_start()
        .gap_2()
        .accessibility_label(move || label.get())
        .child(
            text(label)
                .text_base()
                .line_height(px(22.0))
                .font_weight(FontWeight::MEDIUM)
                .min_w_0()
                .flex_1()
                .number_of_lines(1),
        )
        .child(
            icon(Icon::Dropdown)
                .size_5()
                .flex_shrink_0()
                .rotate(move || deg(if expanded.get() { 180.0 } else { 0.0 })),
        )
}

/// 手机独立播放页右下角的方框全屏按钮（官方竖屏样式）。
pub(crate) fn player_mobile_fullscreen() -> nsh_base::ButtonElement {
    player_surface()
        .size(px(48.0))
        .min_h(px(48.0))
        .p_0()
        .rounded(px(14.0))
        .accessibility_label(move || crate::i18n::tr("player.fullscreen"))
        .child(icon(Icon::ScreenFullscreen).size(px(24.0)))
}

pub(crate) fn player_icon_button(
    glyph: Icon,
    label: impl IntoReactive<SharedString>,
) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    player_surface()
        .accessibility_label(move || label.get())
        .size(move || px(if is_desktop() { 32.0 } else { 48.0 }))
        .p_0()
        .child(crate::features::player::presentation::player_hint(
            move || label.get(),
        ))
        .child(icon(glyph).size(px(16.0)))
}

pub(crate) fn player_privacy_button(active: Memo<bool>) -> nsh_base::ButtonElement {
    player_icon_button(Icon::Eye, move || crate::i18n::tr("player.incognito"))
        .selected(active)
        .text_color(move || {
            theme()
                .color("video-controls")
                .expect("video controls token")
                .opacity(if active.get() { 1.0 } else { 0.55 })
        })
        .selected_style(|style| {
            style
                .bg(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                        .opacity(0.0)
                })
                .text_color(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls token")
                })
        })
}

pub(crate) fn player_rail_item(
    glyph: Icon,
    label: impl IntoReactive<SharedString>,
    count: impl IntoReactive<SharedString>,
) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    player_surface()
        .accessibility_label(move || label.get())
        .flex_col()
        .gap_0p5()
        .min_h(px(if is_desktop() { 0.0 } else { 48.0 }))
        .min_w(px(if is_desktop() { 44.0 } else { 48.0 }))
        .p_0()
        .child(rail_icon(glyph))
        .child(
            text(count)
                .text_xs()
                .line_height(px(16.0))
                .font_weight(FontWeight::NORMAL),
        )
}

fn rail_icon(glyph: Icon) -> Svg {
    let markup = match glyph {
        Icon::Liked => Some(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/ui/icons/douyin-heart.svg"
        ))),
        Icon::Collections => Some(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/ui/icons/douyin-star.svg"
        ))),
        Icon::Comments => Some(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/ui/icons/douyin-comment.svg"
        ))),
        Icon::Forward => Some(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/ui/icons/douyin-share.svg"
        ))),
        _ => None,
    };
    if let Some(markup) = markup {
        svg(nsh_core::element::ImageSrc::svg_markup(markup))
            .size(px(if matches!(glyph, Icon::Comments) {
                32.0
            } else {
                28.0
            }))
            .fill_current()
            .stroke_current()
    } else {
        icon(glyph).size(px(28.0))
    }
}

pub(crate) fn player_seek(
    value: Signal<f64>,
    maximum: impl IntoReactive<f64>,
    in_card: impl IntoReactive<bool>,
) -> nsh_base::SliderElement {
    let in_card = in_card.into_reactive();
    let in_card = computed(move || in_card.get());
    let height = move || px(if is_desktop() { 16.0 } else { 48.0 });
    nsh_base::slider()
        .min(0.0)
        .max(maximum)
        .step(1.0)
        .accessibility_label("Playback position")
        .value(move || nsh_base::SliderValue::Single(value.get()))
        .on_change(move |next: &nsh_base::SliderValue| value.set(next.start()))
        .w_full()
        .min_h(height)
        .h(height)
        .justify_center()
        .track_style(move |style| style.w_full().h(height).justify_center())
        .indicator_style(move |style| {
            style
                .w_full()
                .h(move || px(if in_card.get() { 1.0 } else { 2.0 }))
                .rounded_full()
                .bg(move || player_ink().opacity(0.2))
        })
        .range_style(move |style| {
            style
                .h(move || px(if in_card.get() { 1.0 } else { 2.0 }))
                .rounded_full()
                .bg(move || player_ink().opacity(0.6))
        })
        .thumb_class(if is_desktop() {
            "opacity-0 hover:opacity-100 focus:opacity-100"
        } else {
            "opacity-100"
        })
        .thumb_style(move |style| {
            style
                .size(move || px(if in_card.get() { 4.0 } else { 12.0 }))
                .rounded_full()
                .bg(player_ink)
        })
}
