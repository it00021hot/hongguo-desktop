mod appearance;
mod bootstrap;
mod boss_key;
mod bridge;
mod events;
mod features;
mod file_access;
mod i18n;
mod image_url;
mod logging;
mod media;
mod native_window;
mod navigation;
mod notifications;
use hongguo_service::personal_service as personal_sources;
mod shell;
mod shortcuts;
mod startup;
mod ui;
mod update;
mod view_memory;
mod window_modes;

pub use bootstrap::configure_mobile_data_root;
pub use logging::init as init_logging;
mod metadata;
pub use metadata::metadata;

use i18n::tr;
use nsh_base::theme;
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

#[native_module("hongguo/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[native_components(macos)]
fn native_components(components: &nsh_platform_macos::Components) {
    hongguo_nsh_video_macos::register(components);
    window_modes::register(components);
}

#[native_components(windows)]
fn native_components(components: &nsh_platform_windows::Components) {
    hongguo_nsh_video_windows::register(components);
    window_modes::register(components);
}

#[native_components(ios)]
fn native_components(components: &nsh_platform_ios::Components) {
    hongguo_nsh_video_ios::register(components);
    window_modes::register(components);
    file_access::register(components);
}

#[component]
/// The Rust application root shared by the desktop and mobile hosts.
pub fn App() -> impl IntoElement {
    i18n::install();
    update::check_on_startup();
    view_memory::provide();
    shell::PlayerOverlay::provide();
    set_tokens(
        nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("validated NSH theme"),
    );
    let session = resource(|| Some(()), |_, _| bridge::request(bootstrap::open()));
    app_window().id("main").content(move || {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            window_modes::show_main_window();
            let window = nsh_core::element::desktop::current_window();
            nsh_core::element::desktop::on_reopen(move || window.focus());
        }
        view()
            .flex_1()
            .pt_safe_area()
            .px_safe_area()
            .bg(move || {
                if shell::PlayerOverlay::fullscreen() {
                    theme().color("video-surface").expect("video surface token")
                } else {
                    theme().background
                }
            })
            .text_color(move || theme().foreground)
            .child(when(
                move || session.loading(),
                move || ui::loading::indicator("common.loading").flex_1(),
            ))
            .child(when(
                move || session.error().is_some(),
                move || {
                    features::error_state(
                        move || {
                            session
                                .error()
                                .map_or_else(SharedString::default, |error| error.text())
                        },
                        move || session.refetch(),
                    )
                },
            ))
            .child(when(
                move || session.with(|session| session.is_some()),
                move || {
                    notifications::install();
                    let handle = events::SessionHandle::new(session.get().expect("loaded session"));
                    boss_key::install(handle.with(|session| session.state.settings().boss_key));
                    let window_modes = window_modes::install(computed(move || {
                        handle.settings_revision();
                        is_desktop()
                            && handle.with(|session| session.state.settings().pause_on_minimize)
                    }));
                    let file_access = file_access::install();
                    let appearance = handle.with(|session| session.state.settings().theme);
                    set_color_scheme(match appearance.as_str() {
                        "light" => nsh_core::platform::Appearance::Light,
                        "dark" => nsh_core::platform::Appearance::Dark,
                        _ => nsh_core::platform::Appearance::System,
                    });
                    let nav = startup::navigation(handle);
                    features::settings::provide_tasks();
                    view_memory::provide_models();
                    features::browse::GlobalSearch::provide();
                    shortcuts::Shortcuts::provide();
                    crate::shell::provide_account_label(
                        computed(move || {
                            handle.identity();
                            handle.with(|session| {
                                session
                                    .state
                                    .settings()
                                    .account
                                    .map(|account| account.user_name.trim().to_owned())
                                    .filter(|name| !name.is_empty())
                                    .map_or_else(|| tr("nav.accountFallback"), SharedString::from)
                            })
                        }),
                        computed(move || {
                            handle.identity();
                            handle.with(|session| session.state.settings().account.is_some())
                        }),
                    );
                    let theme_pending = signal(false);
                    let account_dialogs = features::account_dialogs(handle);
                    crate::shell::shell_with_theme(
                        nav,
                        features::browse::search_toolbar(handle, nav),
                        crate::shell::stack().child(each(
                            nav.routes(),
                            |route: &navigation::Route| format!("{:?}", route.section_root()),
                            move |route, index| {
                                features::render(route.get_untracked(), handle, nav)
                                    .on_dismiss(move || nav.dismiss(index.get_untracked()))
                            },
                        )),
                        theme_pending,
                        move || {
                            theme_pending.get();
                            handle.with(|session| session.state.settings().theme)
                        },
                        move |appearance| appearance::save(handle, appearance, theme_pending),
                    )
                    .child(account_dialogs)
                    .child(update::available_dialog())
                    .child(window_modes)
                    .children(
                        window_modes::WindowModes::current()
                            .map(|modes| ui::transient_notice(modes.error())),
                    )
                    .child(file_access)
                    .child(ui::transient_notice(ui::window_notice()))
                },
            ))
    })
}
