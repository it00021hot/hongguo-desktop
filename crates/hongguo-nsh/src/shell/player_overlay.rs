use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct PlayerOverlay {
    state: Signal<Option<State>>,
    binge: Signal<bool>,
}

#[derive(Clone, Copy, PartialEq)]
struct State {
    comments: Signal<bool>,
    fullscreen: Memo<bool>,
}

impl PlayerOverlay {
    pub(crate) fn provide() {
        provide_context(Self {
            state: signal(None),
            binge: signal(false),
        });
    }

    pub(crate) fn comments_open() -> bool {
        use_context::<Self>()
            .and_then(|overlay| overlay.state.get())
            .is_some_and(|state| state.comments.get())
    }

    pub(crate) fn fullscreen() -> bool {
        use_context::<Self>()
            .and_then(|overlay| overlay.state.get())
            .is_some_and(|state| state.fullscreen.get())
    }

    pub(crate) fn binge() -> bool {
        use_context::<Self>().is_some_and(|overlay| overlay.binge.get())
    }

    pub(crate) fn bind_binge(active: Memo<bool>) {
        let overlay = use_context::<Self>().expect("player overlay owner");
        effect(move || overlay.binge.set(active.get()));
        cleanup(move || {
            overlay.binge.try_set(false);
        });
    }

    pub(crate) fn bind(active: Memo<bool>, comments: Signal<bool>, fullscreen: Memo<bool>) {
        let overlay = use_context::<Self>().expect("player overlay owner");
        let state = State {
            comments,
            fullscreen,
        };
        effect(move || {
            if active.get() {
                overlay.state.set(Some(state));
            } else if overlay.state.get_untracked() == Some(state) {
                overlay.state.set(None);
            }
        });
        cleanup(move || {
            if overlay.state.try_get().flatten() == Some(state) {
                overlay.state.try_set(None);
            }
        });
    }
}
