use super::mobile_preferences::Preferences;
use super::{Navigation, Route};
use crate::{i18n::tr, ui};
use nsh_base::theme;
use nsh_core::prelude::*;

enum MenuRow {
    Entry {
        title: &'static str,
        icon: ui::Icon,
        route: Route,
    },
    Divider,
}

/// Secondary destinations that the four bottom tabs do not reach in one tap.
/// Every row is a real route; groups mirror the section pages' own sub-tabs.
const MENU_ROWS: &[MenuRow] = &[
    MenuRow::Entry {
        title: "nav.rank.title",
        icon: ui::Icon::Trophy,
        route: Route::Rank,
    },
    MenuRow::Entry {
        title: "nav.new.title",
        icon: ui::Icon::New,
        route: Route::New,
    },
    MenuRow::Divider,
    MenuRow::Entry {
        title: "nav.history.title",
        icon: ui::Icon::History,
        route: Route::History,
    },
    MenuRow::Entry {
        title: "nav.collections.title",
        icon: ui::Icon::Collections,
        route: Route::Collections,
    },
    MenuRow::Entry {
        title: "nav.liked.title",
        icon: ui::Icon::Liked,
        route: Route::Liked,
    },
    MenuRow::Entry {
        title: "nav.follows.title",
        icon: ui::Icon::Follows,
        route: Route::Follows,
    },
    MenuRow::Entry {
        title: "nav.reservations.title",
        icon: ui::Icon::Reservations,
        route: Route::Reservations,
    },
    MenuRow::Divider,
    MenuRow::Entry {
        title: "localVideo.title",
        icon: ui::Icon::VideoPlay,
        route: Route::LocalVideos,
    },
    MenuRow::Entry {
        title: "nav.merge.title",
        icon: ui::Icon::Combine,
        route: Route::Merge,
    },
    MenuRow::Entry {
        title: "nav.storage.title",
        icon: ui::Icon::Storage,
        route: Route::Storage,
    },
    MenuRow::Divider,
    MenuRow::Entry {
        title: "nav.settings.title",
        icon: ui::Icon::Settings,
        route: Route::Settings,
    },
];

const ENTRY_HEIGHT: f32 = 48.0;
const DIVIDER_HEIGHT: f32 = 1.0;
const ROW_GAP: f32 = 4.0;
/// Everything above and below the scrolling list: top/bottom padding, the
/// title row, the two 12px gaps, the fixed preferences footer, and a few
/// points of headroom for text metrics.
const MENU_CHROME_HEIGHT: f32 = 212.0;

fn menu_list_height() -> f32 {
    let rows: f32 = MENU_ROWS
        .iter()
        .map(|row| match row {
            MenuRow::Entry { .. } => ENTRY_HEIGHT,
            MenuRow::Divider => DIVIDER_HEIGHT,
        })
        .sum();
    rows + (MENU_ROWS.len().saturating_sub(1) as f32) * ROW_GAP
}

/// The tallest list that fits `max_height` without cutting a row or a
/// divider in half; shorter screens scroll whole rows only.
fn menu_list_visible_height(max_height: f32) -> f32 {
    let mut height = 0.0_f32;
    for row in MENU_ROWS {
        let row_height = match row {
            MenuRow::Entry { .. } => ENTRY_HEIGHT,
            MenuRow::Divider => DIVIDER_HEIGHT,
        };
        let next = if height > 0.0 {
            height + ROW_GAP + row_height
        } else {
            row_height
        };
        if next > max_height + 0.01 && height > 0.0 {
            break;
        }
        height = next;
    }
    height.max(ENTRY_HEIGHT.min(menu_list_height()))
}

#[derive(Clone, Copy)]
pub(crate) struct MainMenu {
    nav: Navigation,
    open: Signal<bool>,
    origin: Stored<Option<Route>>,
    opener: Stored<Option<ElementRef>>,
    restore_focus: Stored<bool>,
}

impl MainMenu {
    pub fn provide(nav: Navigation) -> Self {
        let menu = Self {
            nav,
            open: signal(false),
            origin: stored(None),
            opener: stored(None),
            restore_focus: stored(true),
        };
        provide_context(menu);
        effect(move || {
            let current = nav.routes().with(|routes| routes.last().cloned());
            if menu.open.get() && current != menu.origin.get() {
                menu.restore_focus.replace(false);
                menu.open.set(false);
            }
        });
        menu
    }

    pub fn current() -> Option<Self> {
        use_context()
    }

    pub fn trigger(self) -> nsh_base::ButtonElement {
        let reference = element_ref();
        let target = if os() == nsh_core::platform::Os::Ios {
            44.0
        } else {
            48.0
        };
        let extent = move || px(target);
        ui::controls::surface_height(ui::ButtonVariant::Quiet, target)
            .element_ref(&reference)
            .accessibility_label(move || tr("nav.mainMenu"))
            .selected(self.open)
            .size(extent)
            .min_h(extent)
            .p_0()
            .child(ui::icon(ui::Icon::Menu).size_5())
            .on_press(move || {
                if self.open.get_untracked() {
                    self.open.set(false);
                } else {
                    self.origin
                        .replace(self.nav.routes().with(|routes| routes.last().cloned()));
                    self.opener.replace(Some(reference));
                    self.restore_focus.replace(true);
                    self.open.set(true);
                }
            })
    }

    pub fn sheet(self, preferences: Preferences) -> nsh_base::SheetElement {
        let natural_height = menu_list_height();
        ui::sheet_fit(
            self.open,
            move || tr("nav.mainMenu"),
            move || {
                let rows = MENU_ROWS.iter().map(move |row| match row {
                    MenuRow::Divider => view()
                        .w_full()
                        .h(px(DIVIDER_HEIGHT))
                        .bg(move || theme().border)
                        .accessible(false)
                        .into_element(),
                    MenuRow::Entry { title, icon, route } => {
                        let selected = route.clone();
                        let destination = route.clone();
                        ui::controls::surface_height(ui::ButtonVariant::Quiet, ENTRY_HEIGHT)
                            .accessibility_label(move || tr(title))
                            .w_full()
                            .px_3()
                            .py_2()
                            .flex_row()
                            .items_center()
                            .justify_start()
                            .gap_3()
                            .selected(move || self.nav.is_selected(&selected))
                            .child(ui::icon(*icon).size_5())
                            .child(
                                text(move || tr(title))
                                    .text_base()
                                    .font_weight(FontWeight::NORMAL),
                            )
                            .on_press(move || {
                                self.restore_focus.replace(false);
                                self.open.set(false);
                                self.nav.push(destination.clone());
                            })
                            .into_element()
                    }
                });
                let navigation = scroll()
                    .h(move || {
                        let max = (window().height.0 * ui::sheet::MOBILE_FIT_MAX_RATIO
                            - MENU_CHROME_HEIGHT
                            - safe_area().bottom.0)
                            .max(0.0);
                        px(menu_list_visible_height(max).min(natural_height))
                    })
                    .fading_edge_length(move || nsh_core::FadingEdge {
                        start: px(0.0),
                        end: px(12.0),
                    })
                    .keyboard_taps(KeyboardTaps::Always)
                    .child(view().gap_1().children(rows));
                view().gap_3().child(navigation).child(preferences.footer())
            },
        )
        .on_close(move || {
            if self.restore_focus.get()
                && let Some(reference) = self.opener.get()
            {
                after_answer(move || reference.focus());
            }
        })
    }
}
