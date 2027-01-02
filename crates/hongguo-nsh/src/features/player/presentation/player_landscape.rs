use crate::features::player::presentation::WindowCaption;
use crate::i18n::tr;
use crate::ui::Icon;
use crate::ui::icon;
use nsh_base::theme;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct PlayerGeometry {
    pub source: Signal<(f64, f64)>,
    pub viewport: Signal<(f32, f32)>,
    pub stage: Signal<(f32, f32)>,
    pub toolbar_height: Signal<f32>,
    pub binge_height: Signal<f32>,
    pub comments_open: Signal<bool>,
    pub info_expanded: Signal<bool>,
    pub info_top: Signal<f32>,
    pub comment_anchor: ElementRef,
    pub comment_trigger: ElementRef,
    pub feed_overlay: bool,
    /// 独立播放页（非首页沉浸流、非本地视频）：手机自带选集条与全屏按钮。
    pub standalone: bool,
}

impl PlayerGeometry {
    pub(crate) fn info_bottom(self, binge_visible: bool) -> f32 {
        self.toolbar_height.get()
            + if binge_visible {
                self.binge_height.get() + 16.0
            } else {
                8.0
            }
    }

    pub(crate) fn comment_width(self) -> f32 {
        if is_desktop() && self.comments_open.get() {
            320.0_f32.min(self.stage.get().0 * 0.45)
        } else {
            0.0
        }
    }
}

pub(crate) fn player_narrow() -> bool {
    let size = window();
    size.width.0 < 768.0 || (size.width.0 > size.height.0 && size.height.0 <= 500.0)
}

pub(crate) fn player_resize_mode(
    source: Signal<(f64, f64)>,
    mini: Memo<bool>,
    feed_overlay: bool,
) -> Memo<hongguo_nsh_video_api::ResizeMode> {
    computed(move || {
        let (width, height) = source.get();
        let wide = width > 0.0 && height > 0.0 && width > height;
        if mini.get() || (!is_desktop() && feed_overlay && !wide) {
            hongguo_nsh_video_api::ResizeMode::Cover
        } else {
            hongguo_nsh_video_api::ResizeMode::Contain
        }
    })
}

pub(crate) fn player_watch_fullscreen(
    geometry: PlayerGeometry,
    fullscreen: Memo<bool>,
    enter: impl Fn() + 'static,
) -> View {
    let enter = stored(Box::new(enter) as Box<dyn Fn()>);
    let wide = computed(move || {
        let (width, height) = geometry.source.get();
        width > height
    });
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || {
                !is_desktop() && wide.get() && !fullscreen.get() && !geometry.info_expanded.get()
            },
            move || {
                view()
                    .absolute()
                    .left_0()
                    .right_0()
                    .items_center()
                    .top(move || {
                        let (width, height) = geometry.viewport.get();
                        let (video_width, video_height) = geometry.source.get();
                        let rendered_height =
                            (f64::from(width) * video_height / video_width).min(f64::from(height));
                        let mut top = (f64::from(height) + rendered_height) as f32 * 0.5 + 10.0;
                        let info_top = geometry.info_top.get();
                        if info_top > 0.0 {
                            let button_height = if matches!(os(), nsh_core::platform::Os::Android) {
                                48.0
                            } else {
                                44.0
                            };
                            top = top.min(info_top - button_height - 8.0);
                        }
                        px(top.max(8.0))
                    })
                    .child(
                        crate::features::player::presentation::video::player_surface()
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            .rounded_full()
                            .px(px(14.0))
                            .py_2()
                            .min_h(move || {
                                px(if matches!(os(), nsh_core::platform::Os::Android) {
                                    48.0
                                } else {
                                    44.0
                                })
                            })
                            .bg(move || {
                                theme()
                                    .color("video-surface")
                                    .expect("video surface")
                                    .opacity(0.55)
                            })
                            .accessibility_label(move || Some(tr("player.watchFullscreen")))
                            .child(icon(Icon::MonitorPlay).size_4())
                            .child(text(move || tr("player.watchFullscreen")).text_sm())
                            .on_press(move || enter.with(|enter| enter())),
                    )
            },
        ))
}

pub(crate) fn player_landscape_header(
    caption: Memo<WindowCaption>,
    exit: impl Fn() + 'static,
) -> View {
    view()
        .opacity(move || {
            if keyboard_height().0 > 0.0 {
                0.0_f32
            } else {
                1.0_f32
            }
        })
        .pointer_events(move || {
            if keyboard_height().0 > 0.0 {
                PointerEvents::None
            } else {
                PointerEvents::BoxNone
            }
        })
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .z_index(30)
        .flex_row()
        .items_center()
        .gap_3()
        .h(px(60.0))
        .px_4()
        .bg_linear_to_b()
        .gradient_from(move || {
            theme()
                .color("video-surface")
                .expect("video surface")
                .opacity(0.72)
        })
        .gradient_to(move || {
            theme()
                .color("video-surface")
                .expect("video surface")
                .opacity(0.0)
        })
        .child(
            crate::features::player::presentation::video::player_surface()
                .size(px(44.0))
                .min_h(px(44.0))
                .p_0()
                .rounded_full()
                .bg(move || {
                    theme()
                        .color("video-controls")
                        .expect("video controls")
                        .opacity(0.14)
                })
                .accessibility_label(move || Some(tr("player.exitWatchFullscreen")))
                .child(icon(Icon::ChevronLeft).size(px(22.0)))
                .on_press(exit),
        )
        .child(
            text(move || {
                let caption = caption.get();
                if caption.highlight.is_some() {
                    return super::super::info::clip_caption(&caption.title, caption.episode);
                }
                caption.title
            })
            .flex_1()
            .min_w_0()
            .truncate()
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .text_shadow([nsh_core::TextShadow {
                color: theme()
                    .color("video-surface")
                    .expect("video surface")
                    .light
                    .into(),
                offset_x: px(0.0),
                offset_y: px(1.0),
                radius: px(3.0),
            }]),
        )
        .child(
            crate::features::player::presentation::video::player_episode_chip(move || {
                let caption = caption.get();
                if caption.highlight.is_some() || caption.episode == 0 {
                    return SharedString::default();
                }
                tr("player.episodeNo")
                    .replace("{index}", &caption.episode.to_string())
                    .into()
            }),
        )
}

pub(crate) fn player_landscape_row() -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(48.0))
        .min_h(px(48.0))
        .px_4()
        .pb_2()
}

pub(crate) fn player_landscape_label(
    glyph: Icon,
    label: impl IntoReactive<SharedString>,
) -> nsh_base::ButtonElement {
    crate::features::player::presentation::video::player_surface()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap_1p5()
        .px_3p5()
        .py_0()
        .rounded_full()
        .h(px(36.0))
        .min_h(px(36.0))
        .hit_slop(EdgeInsets::all(px(6.0)))
        .bg(move || {
            theme()
                .color("video-controls")
                .expect("video controls")
                .opacity(0.12)
        })
        .child(icon(glyph).size_4().flex_shrink_0())
        .child(
            text(label)
                .text_sm()
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        )
}

pub(crate) fn player_landscape_danmaku(selected: Signal<bool>) -> nsh_base::ButtonElement {
    crate::features::player::presentation::video::player_surface()
        .size(px(36.0))
        .min_h(px(36.0))
        .hit_slop(EdgeInsets::all(px(6.0)))
        .p_0()
        .rounded_full()
        .accessibility_label(move || Some(tr("player.danmaku")))
        .selected(selected)
        .bg(move || {
            theme()
                .color("video-controls")
                .expect("video controls")
                .opacity(if selected.get() { 0.24 } else { 0.12 })
        })
        .text_color(move || {
            theme()
                .color("video-controls")
                .expect("video controls")
                .opacity(if selected.get() { 1.0 } else { 0.55 })
        })
        .selected_style(|style| {
            style.text_color(move || theme().color("video-controls").expect("video controls"))
        })
        .child(icon(Icon::Danmaku).size_5())
}

pub(crate) fn player_landscape_footer(footer: View, active: Memo<bool>) -> View {
    footer.style_when(
        move || active.get(),
        |style| {
            style
                .px_0()
                .pt_12()
                .pb_0()
                .gap_1()
                .bg_linear_to_t()
                .gradient_from(move || {
                    theme()
                        .color("video-surface")
                        .expect("video surface")
                        .opacity(0.72)
                })
                .gradient_to(move || {
                    theme()
                        .color("video-surface")
                        .expect("video surface")
                        .opacity(0.0)
                })
        },
    )
}

pub(crate) fn player_seek_rail(
    slider: nsh_base::SliderElement,
    landscape: Memo<bool>,
    in_card: Memo<bool>,
) -> View {
    view()
        .relative()
        .w_full()
        .style_when(move || landscape.get(), |style| style.h_4())
        .style_when(in_card, |style| style.h_2())
        .child(
            view()
                .w_full()
                .focusable(false)
                .accessible(false)
                // The slider responder handles seeking; consume the same native tap here.
                .on_press(|| {})
                .style_when(
                    move || landscape.get() && !is_desktop(),
                    |style| style.absolute().left_0().right_0().top(px(-16.0)),
                )
                .style_when(in_card, |style| {
                    style.absolute().left_0().right_0().top(px(-20.0))
                })
                .child(slider),
        )
}
