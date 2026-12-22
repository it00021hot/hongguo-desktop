use super::reservation_gateway as gateway;
use crate::{
    bridge,
    features::SessionHandle,
    i18n::tr,
    navigation::{Navigation, Route},
};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(super) struct Reservation {
    pub selected: Memo<bool>,
    pub busy: Signal<bool>,
    pub feedback: Signal<SharedString>,
    pub load_error: Memo<SharedString>,
    pub confirm_open: Signal<bool>,
    submit: Stored<Box<dyn Fn()>>,
    confirm: Stored<Box<dyn Fn()>>,
    retry: Stored<Box<dyn Fn()>>,
}

impl Reservation {
    pub fn submit(self) {
        self.submit.with(|submit| submit());
    }
    pub fn confirm(self) {
        self.confirm.with(|confirm| confirm());
    }
    pub fn retry(self) {
        self.retry.with(|retry| retry());
    }
}

pub(super) fn observe(
    session: SessionHandle,
    nav: Navigation,
    id: Stored<String>,
    active: Memo<bool>,
) -> Reservation {
    let loaded = resource(
        move || {
            let identity = session.identity();
            let revision = session.library();
            (active.get() && session.with(|session| session.state.settings().account.is_some()))
                .then(|| (id.get(), identity, revision))
        },
        move |(id, _, _), _| {
            let state = session.with(|session| session.state.clone());
            bridge::request(async move {
                hongguo_service::reservation_service::contains(&id, &state).await
            })
        },
    );
    controller(
        loaded,
        computed(move || session.identity()),
        move || {
            if session.with(|session| session.state.settings().account.is_some()) {
                true
            } else {
                nav.push(Route::Account);
                false
            }
        },
        move |selected| {
            let state = session.with(|session| session.state.clone());
            let id = id.get();
            bridge::request(async move { gateway::toggle(&id, selected, &state).await })
        },
        move |album_id: String| {
            let state = session.with(|session| session.state.clone());
            bridge::request(async move { gateway::reserve_series(&album_id, &state).await })
        },
        move || session.notify_library(),
    )
}

pub(super) fn controller<
    F: std::future::Future<Output = Result<gateway::ToggleOutcome, bridge::Failure>> + 'static,
    G: std::future::Future<Output = Result<(), bridge::Failure>> + 'static,
>(
    loaded: Resource<bool, bridge::Failure>,
    identity: Memo<u64>,
    authorize: impl Fn() -> bool + 'static,
    write: impl Fn(bool) -> F + 'static,
    write_series: impl Fn(String) -> G + 'static,
    changed: impl Fn() + 'static,
) -> Reservation {
    let override_value = signal(None);
    let busy = signal(false);
    let notice = signal(SharedString::default());
    let confirm_open = signal(false);
    let confirm_target = signal(None::<String>);

    let generation = stored(identity.get_untracked());
    effect(move || {
        let next = identity.get();
        if generation.replace(next) != next {
            override_value.set(None);
            busy.set(false);
            notice.set(SharedString::default());
            confirm_open.set(false);
            confirm_target.set(None);
        }
    });
    effect(move || {
        if !loaded.loading() && loaded.error().is_none() && loaded.get().is_some() {
            override_value.set(None);
        }
    });
    let selected = computed(move || {
        override_value.get().unwrap_or_else(|| {
            if loaded.loading() || loaded.error().is_some() {
                false
            } else {
                loaded.get().unwrap_or(false)
            }
        })
    });
    let authorize = stored(authorize);
    let write = stored(write);
    let write_series = stored(write_series);
    let changed = stored(changed);
    let submit = stored(Box::new(move || {
        if !authorize.with(|authorize| authorize())
            || busy.get_untracked()
            || confirm_open.get_untracked()
        {
            return;
        }
        let next = !selected.get_untracked();
        let expected_identity = identity.get_untracked();
        confirm_target.set(None);
        busy.set(true);
        notice.set(SharedString::default());
        let pending = write.with(|write| write(next));
        spawn(async move {
            let result = pending.await;
            if identity.get_untracked() != expected_identity {
                return;
            }
            busy.set(false);
            match result {
                Ok(outcome) => {
                    override_value.set(Some(next));
                    if next {
                        if let Some(album_id) = outcome.series_confirm_target().map(str::to_owned) {
                            confirm_target.set(Some(album_id));
                            confirm_open.set(true);
                        } else {
                            notice.set(tr("player.interact.reserved"));
                        }
                    } else {
                        notice.set(tr(if outcome.cancels_series() {
                            "detail.seriesReserveCancelled"
                        } else {
                            "player.interact.unreserved"
                        }));
                    }
                    changed.with(|changed| changed());
                }
                Err(error) => notice.set(error.text()),
            }
        });
    }) as Box<dyn Fn()>);
    let confirm = stored(Box::new(move || {
        if busy.get_untracked() {
            return;
        }
        let Some(album_id) = confirm_target.get_untracked() else {
            return;
        };
        confirm_target.set(None);
        confirm_open.set(false);
        let expected_identity = identity.get_untracked();
        busy.set(true);
        notice.set(SharedString::default());
        let pending = write_series.with(|write_series| write_series(album_id));
        spawn(async move {
            let result = pending.await;
            if identity.get_untracked() != expected_identity {
                return;
            }
            busy.set(false);
            match result {
                Ok(()) => {
                    override_value.set(Some(true));
                    notice.set(tr("detail.seriesReserveDone"));
                    changed.with(|changed| changed());
                }
                Err(error) => notice.set(error.text()),
            }
        });
    }) as Box<dyn Fn()>);
    Reservation {
        selected,
        busy,
        feedback: notice,
        load_error: computed(move || {
            loaded
                .error()
                .map_or_else(SharedString::default, |error| error.text())
        }),
        confirm_open,
        submit,
        confirm,
        retry: stored(Box::new(move || {
            notice.set(SharedString::default());
            loaded.refetch();
        }) as Box<dyn Fn()>),
    }
}
