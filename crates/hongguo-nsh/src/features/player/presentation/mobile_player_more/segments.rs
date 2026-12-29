use super::{MobilePlayerMoreAction, MobilePlayerMoreState};
use crate::i18n::tr;
use crate::ui::{Icon, icon};
use nsh_base::{SliderValue, theme};
use nsh_core::prelude::*;

const RATE_MATCH_TOLERANCE: f32 = 0.01;
const DEFAULT_RATE: f32 = 1.0;

pub(crate) fn rates(
    state: MobilePlayerMoreState,
    action: impl Fn(MobilePlayerMoreAction) + Copy + 'static,
) -> View {
    view()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(heading(move || tr("player.playbackRate")))
                .child(view().flex_1())
                .child(
                    text(move || format!("{}x", state.rate.get()))
                        .font_family("monospace")
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            nsh_base::radio_group().child(
                more_choices()
                    .labels(
                        state
                            .rates
                            .iter()
                            .map(|value| format!("{value}x").into())
                            .collect::<Vec<SharedString>>(),
                    )
                    .selected(move || {
                        state
                            .rates
                            .iter()
                            .position(|value| {
                                (*value - state.rate.get()).abs() < RATE_MATCH_TOLERANCE
                            })
                            .or_else(|| state.rates.iter().position(|value| *value == DEFAULT_RATE))
                            .map(|index| index as u32)
                    })
                    .columns(3_u16)
                    .busy(state.busy)
                    .on_change(move |index: &u32| {
                        if let Some(rate) = state.rates.get(*index as usize) {
                            action(MobilePlayerMoreAction::SetRate(*rate));
                        }
                    }),
            ),
        )
}

pub(crate) fn definitions(
    state: MobilePlayerMoreState,
    action: impl Fn(MobilePlayerMoreAction) + Copy + 'static,
) -> View {
    view()
        .gap_2()
        .child(heading(move || tr("player.definition")))
        .child(when(
            move || state.definitions.with(Vec::is_empty),
            move || {
                text(move || tr("player.definitionLocalOnly"))
                    .text_xs()
                    .text_color(move || theme().muted_foreground)
            },
        ))
        .child(when(
            move || !state.definitions.with(Vec::is_empty),
            move || {
                nsh_base::radio_group().child(
                    more_choices()
                        .labels(move || {
                            std::iter::once(tr("player.definitionAuto"))
                                .chain(
                                    state
                                        .definitions
                                        .get()
                                        .iter()
                                        .map(|definition| format!("{}P", definition.value).into()),
                                )
                                .collect::<Vec<SharedString>>()
                        })
                        .selected(move || match state.selected_definition.get() {
                            None => Some(0),
                            Some(value) => state
                                .definitions
                                .with(|definitions| {
                                    definitions
                                        .iter()
                                        .position(|definition| definition.value == value)
                                })
                                .map(|index| index as u32 + 1),
                        })
                        .columns(move || {
                            (((window().width.0 - 64.0 + 6.0) / 78.0).floor().max(1.0) as usize)
                                .min(state.definitions.with(Vec::len) + 1)
                                as u16
                        })
                        .busy(state.busy)
                        .on_change(move |index: &u32| {
                            if *index == 0 {
                                action(MobilePlayerMoreAction::SetDefinition(None));
                            } else if let Some(value) = state.definitions.with(|definitions| {
                                definitions
                                    .get(*index as usize - 1)
                                    .map(|definition| definition.value)
                            }) {
                                action(MobilePlayerMoreAction::SetDefinition(Some(value)));
                            }
                        }),
                )
            },
        ))
}

pub(crate) fn volume(
    state: MobilePlayerMoreState,
    action: impl Fn(MobilePlayerMoreAction) + Copy + 'static,
) -> View {
    let muted = computed(move || state.muted.get() || state.volume.get() <= 0.0);
    view()
        .gap_2()
        .child(heading(move || tr("player.volume")))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    nsh_base::button()
                        .accessibility_label(move || {
                            Some(tr(if muted.get() {
                                "player.unmute"
                            } else {
                                "player.mute"
                            }))
                        })
                        .size(px(48.0))
                        .min_h(px(48.0))
                        .p_0()
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .text_color(move || theme().foreground)
                        .hover(|style| style.bg(move || theme().accent))
                        .active(move |style| {
                            style.opacity(0.8).scale(move || {
                                if reduce_motion() {
                                    1.0
                                } else {
                                    crate::ui::motion::PRESS_SCALE
                                }
                            })
                        })
                        .focus_visible(crate::ui::palette::keyboard_focus)
                        .disabled_style(|style| style.opacity(0.4))
                        .on_press(move || action(MobilePlayerMoreAction::ToggleMute))
                        .child(dynamic(move || {
                            icon(if muted.get() {
                                Icon::Muted
                            } else {
                                Icon::Volume
                            })
                            .size_5()
                            .into_element()
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .pointer_events(PointerEvents::BoxNone)
                        .child(
                            nsh_base::slider()
                                .accessibility_label(move || Some(tr("player.volume")))
                                .min(0.0)
                                .max(1.0)
                                .step(0.01)
                                .value(move || {
                                    Some(SliderValue::from(if state.muted.get() {
                                        0.0
                                    } else {
                                        f64::from(state.volume.get())
                                    }))
                                })
                                .on_change(move |value: &SliderValue| {
                                    let next = value.start() as f32;
                                    if next.is_finite() {
                                        action(MobilePlayerMoreAction::SetVolume(
                                            next.clamp(0.0, 1.0),
                                        ));
                                    }
                                })
                                .w_full()
                                .h(px(48.0))
                                .track_style(|style| style.h(px(48.0)).justify_center())
                                .indicator_style(|style| {
                                    style
                                        .h_1()
                                        .rounded_full()
                                        .bg(move || theme().muted_foreground.opacity(0.35))
                                })
                                .range_style(|style| {
                                    style.h_1().rounded_full().bg(move || theme().primary)
                                })
                                .thumb_style(|style| {
                                    style.size_3().rounded_full().bg(move || theme().primary)
                                })
                                .thumb_class("focus-visible:opacity-75"),
                        ),
                )
                .child(
                    view().min_w(px(40.0)).justify_end().child(
                        text(move || {
                            format!(
                                "{}%",
                                (if state.muted.get() {
                                    0.0
                                } else {
                                    state.volume.get()
                                } * 100.0)
                                    .round() as u32
                            )
                        })
                        .font_family("monospace")
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                    ),
                ),
        )
}

fn heading(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .text_sm()
        .line_height(px(20.0))
        .text_color(move || theme().foreground)
}

#[derive(Debug, Clone, PartialEq, Props)]
struct MoreChoicesProps {
    labels: Prop<Vec<SharedString>>,
    selected: Prop<Option<u32>>,
    columns: Prop<u16>,
    busy: Prop<bool>,
}

#[derive(Debug, Clone, PartialEq, Event)]
enum MoreChoicesEvent {
    Change(u32),
}

#[component]
fn MoreChoices(props: MoreChoicesProps, cx: Scope<MoreChoicesEvent>) -> impl IntoElement {
    view().grid().grid_cols(props.columns).gap_1p5().child(each(
        move || props.labels.get(),
        Clone::clone,
        move |label, index| {
            let node = element_ref();
            nsh_base::radio()
                .element_ref(&node)
                .accessibility_label(move || Some(label.get()))
                .checked(move || props.selected.get() == Some(index.get() as u32))
                .disabled(props.busy)
                .on_change(move |_: &bool| {
                    cx.emit(MoreChoicesEvent::Change(index.get_untracked() as u32));
                    after_answer(move || node.focus());
                })
                .min_h(move || px(if is_desktop() { 32.0 } else { 48.0 }))
                .px_2()
                .py_2()
                .rounded(move || nsh_base::theme().radius)
                .items_center()
                .justify_center()
                .bg(move || theme().secondary)
                .text_color(move || theme().secondary_foreground)
                .checked_style(crate::ui::palette::selected)
                .hover(crate::ui::palette::highlighted)
                .active(|style| style.opacity(0.8))
                .focus_visible(crate::ui::palette::keyboard_focus)
                .disabled_style(|style| style.opacity(0.4))
                .transition()
                .duration(move || if reduce_motion() { 0.0 } else { super::FAST_MS })
                .child(
                    text(move || label.get())
                        .font_family("monospace")
                        .text_xs()
                        .line_height(px(16.0)),
                )
        },
    ))
}
