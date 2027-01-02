use super::{
    compact,
    menus::{self, MenuAction, MenuState},
};
use crate::{
    i18n::{format_duration as duration, tr},
    ui::{self, Icon},
};
use nsh_core::prelude::*;

const DESKTOP_SHORT_LABEL_WIDTH: f32 = 1024.0;

#[derive(Clone, Copy)]
pub(crate) struct AdvancedState {
    pub enhancement: Memo<bool>,
    pub window_modes: Memo<bool>,
    pub incognito: Memo<bool>,
}

#[derive(Clone, Copy)]
pub(crate) struct ControlState {
    pub(crate) geometry: crate::features::player::presentation::PlayerGeometry,
    pub(crate) caption: Memo<crate::features::player::presentation::WindowCaption>,
    pub(crate) paused: Signal<bool>,
    pub(crate) rate: Signal<f32>,
    pub(crate) position: Signal<(f64, f64)>,
    pub(crate) display_duration: Memo<f64>,
    pub(crate) quality: Memo<SharedString>,
    pub(crate) busy: Memo<bool>,
    pub(crate) error: Memo<bool>,
    pub(crate) episode_busy: Memo<bool>,
    pub(crate) seek_pending: Memo<bool>,
    pub(crate) has_previous: Memo<bool>,
    pub(crate) has_next: Memo<bool>,
    pub(crate) episode_count: Memo<u32>,
    pub(crate) is_highlight: Memo<bool>,
    pub(crate) playlist: bool,
    pub(crate) local_file: bool,
    pub(crate) related_drama: Memo<Option<hongguo_common::model::RelatedDrama>>,
    pub(crate) linked_pending: Memo<bool>,

    pub(crate) can_binge: bool,
    pub(crate) in_binge: Memo<bool>,
    /// 独立播放页（非首页沉浸流、非本地视频）：手机隐藏导航头后自带返回条。
    pub(crate) standalone: bool,
    pub(crate) advanced: AdvancedState,
    pub(crate) danmaku_settings: crate::features::player::presentation::DanmakuSettingsState,
    pub(crate) danmaku_enabled: Signal<bool>,
    pub(crate) menus: MenuState,
}

impl ControlState {
    pub(crate) fn binge_bar_visible(self) -> bool {
        !super::landscape::active()
            && if self.is_highlight.get() {
                self.related_drama.with(Option::is_some)
            } else {
                self.can_binge && self.episode_count.get() > 0 && !self.in_binge.get()
            }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum AdvancedControl {
    Enhancement,
    MiniWindow,
    DanmakuSettings,
    Incognito,
    Portrait,
    WebFullscreen,
}
#[derive(Clone)]
pub(crate) enum ControlAction {
    Previous,
    Next,
    SetRate(f32),
    SetDefinition(Option<u32>),
    SelectEpisode(u32),
    SetVolume(f32),
    ToggleMute,
    Download,
    Fullscreen,
    Danmaku,
    Advanced(AdvancedControl),
    Seek(f64),
    SwitchSeason(String),
    ReserveSeason(String),
    RetrySeasons,
    EnterBinge,
    OpenRelatedDrama,
    ExitBinge,
    Back,
}

pub(crate) fn controls<E: IntoElement>(
    state: ControlState,
    action: impl Fn(ControlAction) + 'static,
    composer: impl Fn(Memo<ElementRef>) -> E + 'static,
) -> View {
    let composer = stored(Box::new(move |previous| composer(previous).into_element())
        as Box<dyn Fn(Memo<ElementRef>) -> AnyElement>);
    let play_stop = element_ref();
    let more_stop = element_ref();
    let previous_stop = element_ref();
    let next_stop = element_ref();
    let before_composer = computed(move || {
        if state.has_next.get() {
            next_stop
        } else if state.has_previous.get() {
            previous_stop
        } else {
            play_stop
        }
    });
    let action = stored(Box::new(action) as Box<dyn Fn(ControlAction)>);
    let dragging = signal(false);
    let seek = signal(state.position.get_untracked().0);
    let feed_card = computed(move || !is_desktop() && compact() && state.binge_bar_visible());
    let tight = computed(move || {
        is_desktop() && state.geometry.viewport.get().0 < DESKTOP_SHORT_LABEL_WIDTH
    });
    effect(move || {
        let position = state.position.get();
        if state.busy.get() {
            dragging.set(false);
        }
        if !dragging.get() && !state.seek_pending.get() {
            seek.set(position.0);
        }
    });
    let extra = move |control| action.with(|action| action(ControlAction::Advanced(control)));
    let binge = move || {
        dynamic(move || {
            let trigger = crate::features::player::presentation::player_binge(move || {
                if let Some(related) = state.related_drama.get() {
                    let label = tr(if state.linked_pending.get() {
                        "player.switching"
                    } else if related.kind == hongguo_common::model::RelatedKind::Album {
                        "player.playHighlightAlbum"
                    } else {
                        "player.linkedDrama"
                    });
                    return if related.label.is_empty() {
                        format!("{label}  ›")
                    } else {
                        format!("{label} · {}  ›", related.label)
                    };
                }
                if is_desktop() {
                    format!(
                        "{} · {}  ›",
                        tr("player.watchFullSeries"),
                        tr("player.totalEpisodes")
                            .replace("{count}", &state.episode_count.get().to_string())
                    )
                } else {
                    let caption = state.caption.get();
                    format!(
                        "{} · {}",
                        caption.title,
                        tr("player.totalEpisodes").replace("{count}", &caption.total.to_string())
                    )
                }
            })
            .disabled(move || state.busy.get() || state.linked_pending.get())
            .on_press(move || {
                action.with(|action| {
                    action(if state.is_highlight.get_untracked() {
                        ControlAction::OpenRelatedDrama
                    } else {
                        ControlAction::EnterBinge
                    })
                })
            });
            view()
                .on_layout(move |bounds: &Bounds<Points>| {
                    state.geometry.binge_height.set(bounds.size.height.0);
                })
                .child(trigger)
        })
    };
    effect(move || {
        if !compact() && state.danmaku_settings.open.get() {
            state.menus.open.set(None);
        }
    });
    effect(move || {
        if !compact() && state.menus.open.get().is_some() {
            state.danmaku_settings.open.set(false);
        }
    });
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(move || !is_desktop() && !state.error.get(), move || {
            crate::features::player::presentation::video::player_pause_indicator(state.paused)
        }))
        .child(crate::features::player::presentation::player_watch_fullscreen(
            state.geometry,
            computed(|| {
                crate::window_modes::WindowModes::current()
                    .is_some_and(|modes| modes.state().landscape)
            }),
            move || action.with(|action| action(ControlAction::Fullscreen)),
        ))
        .child(when(super::landscape::active, move || {
            crate::features::player::presentation::player_landscape_header(state.caption, move || {
                action.with(|action| action(ControlAction::Fullscreen))
            })
        }))
        .child(when(
            move || {
                !is_desktop()
                    && (state.in_binge.get() || state.standalone)
                    && !super::landscape::active()
            },
            move || {
                view()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .z_index(30)
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .pt_2()
                    .pb_6()
                    .bg_linear_to_b()
                    .gradient_from(move || {
                        nsh_base::theme()
                            .color("video-surface")
                            .expect("video surface token")
                            .opacity(0.55)
                    })
                    .gradient_to(AdaptiveColor::TRANSPARENT)
                    .child(
                        crate::features::player::presentation::player_icon_button(
                            Icon::Back,
                            move || tr("nav.back"),
                        )
                        .on_press(move || {
                            action.with(|action| {
                                action(if state.in_binge.get_untracked() {
                                    ControlAction::ExitBinge
                                } else {
                                    ControlAction::Back
                                })
                            })
                        }),
                    )
                    .child(
                        text(move || {
                            tr("player.episodeNo").replace(
                                "{index}",
                                &state.caption.get().episode.to_string(),
                            )
                        })
                        .text_base()
                        .font_weight(FontWeight::MEDIUM),
                    )
            },
        ))
        .child(when(
            move || compact() && !state.geometry.feed_overlay,
            move || {
            view()
                .absolute()
                .top_3()
                .right_3()
                .child(crate::features::player::presentation::mobile_player_more(
                    crate::features::player::presentation::MobilePlayerMoreState {
                        open: computed(move || state.menus.open.get() == Some(super::Panel::Rate)),
                        rate: state.rate,
                        rates: &super::menu_model::RATES,
                        definitions: state.menus.definitions,
                        selected_definition: state.menus.selected_definition,
                        danmaku_on: state.danmaku_enabled,
                        danmaku: state.danmaku_settings,
                        volume: state.menus.volume,
                        muted: state.menus.muted,
                        busy: state.busy,
                        episode_count: state.episode_count,
                        enhancement_available: state.advanced.enhancement,
                    },
                    crate::features::player::presentation::MobilePlayerMoreEvents {
                        change: Box::new(move |open| {
                            state.menus.set_open(super::Panel::Rate, open);
                        }),
                        action: Box::new(move |intent| {
                            use crate::features::player::presentation::MobilePlayerMoreAction as Intent;
                            match intent {
                                Intent::SetRate(value) => {
                                    action.with(|action| action(ControlAction::SetRate(value)))
                                }
                                Intent::SetDefinition(value) => action
                                    .with(|action| action(ControlAction::SetDefinition(value))),
                                Intent::ToggleDanmaku => {
                                    action.with(|action| action(ControlAction::Danmaku))
                                }
                                Intent::SetVolume(value) => {
                                    action.with(|action| action(ControlAction::SetVolume(value)))
                                }
                                Intent::ToggleMute => {
                                    action.with(|action| action(ControlAction::ToggleMute))
                                }
                                Intent::Episodes => {
                                    state.menus.open.set(Some(super::Panel::Episodes))
                                }
                                Intent::Download => {
                                    action.with(|action| action(ControlAction::Download))
                                }
                                Intent::Enhancement => extra(AdvancedControl::Enhancement),
                            }
                        }),
                    },
                    crate::features::player::presentation::player_phone_rate(move || format!("{}x", state.rate.get()))
                        .accessibility_label(move || tr("player.playbackRate")),
                    more_stop,
                ))
        }
        ))
        .child(
            view()
                .absolute()
                .left_0()
                .right_0()
                .bottom(move || {
                    px(if state.geometry.feed_overlay && !super::landscape::active() {
                        48.0 + safe_area().bottom.0
                    } else {
                        0.0
                    })
                })
                .on_layout(move |bounds: &Bounds<Points>| {
                    state.geometry.toolbar_height.set(bounds.size.height.0);
                })
                .z_index(30)
                .style_when(is_desktop, |style| style.bg(move || nsh_base::theme().color("video-surface").expect("video surface token").opacity(0.85)))
                .style_when(super::landscape::active, |style| style.mb_keyboard())
                .px(move || px(if compact() { 12.0 } else { 16.0 }))
                .pt(move || px(if compact() { 16.0 } else { 0.0 }))
                .pb(move || px(if compact() { 6.0 } else { 12.0 }))
                .gap(move || px(if compact() { 2.0 } else { 8.0 }))
                .style_when(super::landscape::active, |style| {
                    style.px_0().pt_0().pb_0()
                })
                .style_when(
                    move || !is_desktop() && compact() && !super::landscape::active(),
                    |style| style.px_0().pt_0().pb_0().gap_0(),
                )
                .pointer_events(PointerEvents::BoxNone)
                .style_when(feed_card, |style| {
                    style.left_2().right_2().rounded_lg().bg(move || {
                        crate::features::player::presentation::video::player_ink().opacity(0.18)
                    })
                })
                .child(when(
                    move || !is_desktop() && compact() && state.binge_bar_visible(),
                    binge,
                ))
                .child(when(
                    move || (compact() && (is_desktop() || dragging.get())) || super::landscape::active(),
                    move || {
                        view()
                            .flex_row()
                            .justify_between()
                            .style_when(move || !is_desktop() && compact() && !super::landscape::active(), |style| style.px_3())
                            .style_when(super::landscape::active, |style| style.px_4())
                            .child(crate::features::player::presentation::player_phone_time(move || {
                                duration(state.position.get().0)
                            }))
                            .child(crate::features::player::presentation::player_phone_time(move || {
                                duration(state.display_duration.get())
                            }))
                    },
                ))
                .child(super::desktop_transport::seek_rail(
                    super::desktop_transport::SeekRail {
                        position: seek,
                        duration: computed(move || state.position.get().1),
                        disabled: state.busy,
                        dragging,
                        landscape: computed(super::landscape::active),
                        card: feed_card,
                    },
                    move |target| action.with(|action| action(ControlAction::Seek(target))),
                ).style_when(move || !is_desktop() && compact() && !super::landscape::active(), |style| style.px_3())
                    .style_when(super::landscape::active, |style| style.px_4()))
                .child(when(
                    move || {
                        !is_desktop()
                            && compact()
                            && state.geometry.standalone
                            && !state.is_highlight.get()
                            && !super::landscape::active()
                    },
                    move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pb(px(10.0))
                            .child(
                                crate::features::player::presentation::player_mobile_episodes_bar(
                                    move || {
                                        tr(if state.episode_count.get() > 0 {
                                            "player.episodesBar"
                                        } else {
                                            "player.episodes"
                                        })
                                        .replace(
                                            "{count}",
                                            &state.episode_count.get().to_string(),
                                        )
                                    },
                                    computed(move || {
                                        state.menus.open.get() == Some(super::Panel::Episodes)
                                    }),
                                )
                                .disabled(move || {
                                    state.episode_busy.get()
                                        || state.episode_count.get() == 0
                                })
                                .on_press(move || {
                                    state.menus.open.set(Some(super::Panel::Episodes))
                                }),
                            )
                            .child(
                                crate::features::player::presentation::player_mobile_fullscreen()
                                    .on_press(move || {
                                        action
                                            .with(|action| action(ControlAction::Fullscreen))
                                    }),
                            )
                    },
                ))
                .child(when(
                    move || (state.local_file || !compact()) && !super::landscape::active(),
                    move || {
                        use super::desktop_transport::{Intent, Sequence, State, row};
                        row(
                            State {
                                paused: state.paused,
                                play_disabled: state.busy,
                                sequence_hidden: computed(move || state.is_highlight.get() && !state.playlist),
                                previous_disabled: computed(move || state.episode_busy.get() || !state.has_previous.get()),
                                next_disabled: computed(move || state.episode_busy.get() || !state.has_next.get()),
                                position: computed(move || state.position.get().0),
                                duration: state.display_duration,
                                sequence: if state.local_file { Sequence::Files } else if state.playlist { Sequence::Clips } else { Sequence::Episodes },
                                focus: [play_stop, previous_stop, next_stop],
                            },
                            move |intent| match intent {
                                Intent::Toggle => state.paused.update(|paused| *paused = !*paused),
                                Intent::Previous => action.with(|action| action(ControlAction::Previous)),
                                Intent::Next => action.with(|action| action(ControlAction::Next)),
                            },
                                view()
                                    .ml(auto())
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .child(composer.with(|render| render(before_composer)))
                                    .child(menus::rate(
                                        state.menus,
                                        state.rate,
                                        state.busy,
                                        rate_trigger(state.rate),
                                        move |intent| action.with(|action| action(intent.into())),
                                    ))
                                    .child(when(move || !state.local_file, move || menus::quality(
                                        state.menus,
                                        state.busy,
                                        labelled(Icon::Quality, move || state.quality.get())
                                        .accessibility_label(move || tr("player.definition")),
                                        move |intent| action.with(|action| action(intent.into())),
                                    )))
                                    .child(enhancement_control(state.advanced.enhancement))
                                    .child(when(move || !state.local_file && !state.is_highlight.get(), move || menus::episodes(
                                        state.menus,
                                        state.episode_busy,
                                        labelled(Icon::Episodes, move || {
                                            if tight.get() {
                                                return tr("player.episodes").to_string();
                                            }
                                            format!(
                                                "{} · {}",
                                                tr("player.episodes"),
                                                tr("player.totalEpisodes").replace(
                                                    "{count}",
                                                    &state.episode_count.get().to_string()
                                                )
                                            )
                                        }),
                                        move |intent| action.with(|action| action(intent.into())),
                                    )))
                                    .child(
                                        labelled(Icon::Download, move || {
                                            if tight.get() {
                                                SharedString::default()
                                            } else {
                                                tr("player.download")
                                            }
                                        })
                                        .accessibility_label(move || tr("player.download"))
                                        .style_when(move || state.local_file || state.is_highlight.get(), |style| style.hidden())
                                        .on_press(
                                            move || {
                                                action
                                                    .with(|action| action(ControlAction::Download))
                                            },
                                        ),
                                    )
                                    .child(
                                        crate::features::player::presentation::player_icon_button(Icon::MiniWindow, move || {
                                            tr("player.miniWindow")
                                        })
                                        .disabled(move || !state.advanced.window_modes.get())
                                        .on_press(move || extra(AdvancedControl::MiniWindow)),
                                    )
                                    .child(when(move || !state.local_file, move || crate::features::player::presentation::player_danmaku_panel(
                                        move || state.danmaku_settings.open.get(),
                                        move |open| {
                                            if open != state.danmaku_settings.open.get_untracked() {
                                                extra(AdvancedControl::DanmakuSettings);
                                            }
                                        },
                                        crate::features::player::presentation::player_danmaku_settings(state.danmaku_settings.open),
                                        move || crate::features::player::presentation::danmaku_settings(state.danmaku_settings),
                                    )))
                                    .child(when(
                                        move || !state.local_file,
                                        move || crate::features::player::presentation::player_danmaku_toggle(state.danmaku_enabled).on_press(
                                            move || {
                                                action.with(|action| action(ControlAction::Danmaku))
                                            },
                                        ),
                                    ))
                                    .child(menus::volume(
                                        state.menus,
                                        crate::features::player::presentation::player_toggle_icon(
                                            Icon::Volume,
                                            Icon::Muted,
                                            move || {
                                                state.menus.muted.get()
                                                    || state.menus.volume.get() <= 0.0
                                            },
                                            move || tr("player.volume"),
                                        ),
                                        move |intent| action.with(|action| action(intent.into())),
                                    ))
                                    .child(
                                        crate::features::player::presentation::player_privacy_button(state.advanced.incognito)
                                            .disabled(move || !state.advanced.window_modes.get())
                                            .on_press(move || extra(AdvancedControl::Incognito)),
                                    )
                                    .child(
                                        crate::features::player::presentation::player_icon_button(Icon::Portrait, move || {
                                            tr("player.portrait")
                                        })
                                        .disabled(move || !state.advanced.window_modes.get())
                                        .on_press(move || extra(AdvancedControl::Portrait)),
                                    )
                                    .child(
                                        crate::features::player::presentation::player_icon_button(Icon::WebFullscreen, move || {
                                            tr("player.frameless")
                                        })
                                        .disabled(move || !state.advanced.window_modes.get())
                                        .on_press(move || extra(AdvancedControl::WebFullscreen)),
                                    )
                                    .child(
                                        crate::features::player::presentation::player_icon_button(Icon::Fullscreen, move || {
                                            tr("player.fullscreen")
                                        })
                                        .on_press(
                                            move || {
                                                action.with(|action| {
                                                    action(ControlAction::Fullscreen)
                                                })
                                            },
                                        ),
                                    ),
                            )
                    },
                ))
                .child(when(super::landscape::active, move || {
                    super::landscape::row(
                        state,
                        move |intent| action.with(|action| action(intent)),
                        move |previous| composer.with(|render| render(previous)),
                    )
                }))
                .map(|toolbar| {
                    let toolbar =
                        crate::features::player::presentation::player_landscape_footer(toolbar, computed(super::landscape::active));
                    if let Some(chrome) = crate::features::player::chrome::Chrome::current() {
                        chrome.bind_toolbar(toolbar)
                    } else {
                        toolbar
                    }
                }),
        )
        .child(
            view()
                .absolute()
                .left_3()
                .right_3()
                .z_index(10)
                .bottom(move || {
                    px(if is_desktop() {
                        state.geometry.toolbar_height.get() + 8.0
                    } else if compact() {
                        40.0 + if state.geometry.feed_overlay && !super::landscape::active() {
                            48.0 + safe_area().bottom.0
                        } else {
                            0.0
                        }
                    } else {
                        56.0 + if state.geometry.feed_overlay && !super::landscape::active() {
                            48.0 + safe_area().bottom.0
                        } else {
                            0.0
                        }
                    })
                })
                .style_when(
                    move || !is_desktop() && compact(),
                    |style| style.hidden(),
                )
                .child(when(move || state.binge_bar_visible(), binge)),
        )
        .child(when(move || compact() && !state.local_file && !state.is_highlight.get(), move || {
            menus::episode_sheet(state.menus, state.episode_busy, more_stop, move |intent| {
                action.with(|action| action(intent.into()))
            })
        }))
        .child(when(move || !is_desktop() && compact(), move || {
            enhancement_sheet(more_stop)
        }))
}

fn enhancement_control(available: Memo<bool>) -> View {
    let trigger = crate::features::player::presentation::player_icon_button(Icon::New, move || {
        tr("player.enhanceSettings")
    })
    .disabled(move || !available.get());
    let Some(state) = crate::features::player::enhancement::Controller::current() else {
        return view().child(trigger);
    };
    crate::features::player::presentation::player_enhancement_panel(
        state.open,
        move |open| state.open.set(open),
        trigger.selected(move || {
            state.open.get() || state.settings.get().anime4k_on || state.settings.get().sharpen_on
        }),
        move || {
            crate::features::player::presentation::enhancement_settings(
                state.settings,
                state.phase,
                state.message,
            )
        },
    )
}

fn enhancement_sheet(return_focus: ElementRef) -> View {
    let Some(state) = crate::features::player::enhancement::Controller::current() else {
        return view();
    };
    crate::features::player::presentation::player_enhancement_sheet(
        state.open,
        move |open| state.open.set(open),
        return_focus,
        move || {
            view().child(scroll().flex_1().min_h_0().child(
                crate::features::player::presentation::enhancement_settings(
                    state.settings,
                    state.phase,
                    state.message,
                ),
            ))
        },
    )
}

pub(in crate::features::player) fn rate_trigger(rate: Signal<f32>) -> nsh_base::ButtonElement {
    labelled(Icon::Speed, move || format!("{}x", rate.get()))
        .accessibility_label(move || tr("player.playbackRate"))
}

fn labelled(glyph: Icon, label: impl IntoReactive<SharedString>) -> nsh_base::ButtonElement {
    let label = label.into_reactive();
    let label = computed(move || label.get());
    crate::features::player::presentation::player_control("")
        .flex_row()
        .gap_1p5()
        .child(crate::features::player::presentation::player_hint(
            move || match glyph {
                Icon::Speed => tr("player.playbackRate"),
                Icon::Quality => tr("player.definition"),
                Icon::Episodes => tr("player.episodes"),
                Icon::Download => tr("player.download"),
                _ => label.get(),
            },
        ))
        .child(ui::icon(glyph))
        .child(when(
            move || !label.get().is_empty(),
            move || {
                text(move || label.get())
                    .text_sm()
                    .line_height(px(20.0))
                    .font_weight(FontWeight::NORMAL)
            },
        ))
}
impl From<MenuAction> for ControlAction {
    fn from(action: MenuAction) -> Self {
        match action {
            MenuAction::SetRate(rate) => Self::SetRate(rate),
            MenuAction::SetDefinition(definition) => Self::SetDefinition(definition),
            MenuAction::SelectEpisode(episode) => Self::SelectEpisode(episode),
            MenuAction::SetVolume(volume) => Self::SetVolume(volume),
            MenuAction::ToggleMute => Self::ToggleMute,
            MenuAction::SwitchSeason(id) => Self::SwitchSeason(id),
            MenuAction::ReserveSeason(id) => Self::ReserveSeason(id),
            MenuAction::RetrySeasons => Self::RetrySeasons,
        }
    }
}
