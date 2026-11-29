use crate::shortcuts::{Action, Shortcuts};
use nsh_core::{keymap::When, prelude::*};

pub(super) fn bind_immersive_exit(
    visible: Memo<bool>,
    panels_open: Memo<bool>,
    gestures: super::navigation::Controller,
    window_modes: Option<crate::window_modes::WindowModes>,
    chrome: super::chrome::Chrome,
) {
    let in_binge = gestures.in_binge();
    effect(move || {
        if !is_desktop()
            && visible.get()
            && !panels_open.get()
            && (in_binge.get() || window_modes.is_some_and(|modes| modes.state().landscape))
        {
            on_back_press(move || {
                chrome.wake();
                if let Some(modes) = window_modes.filter(|modes| modes.state().landscape) {
                    modes.set_landscape(false);
                } else {
                    gestures.exit_binge();
                }
                true
            });
        }
    });
    effect(move || {
        if !visible.get()
            || panels_open.get()
            || crate::shortcuts::Shortcuts::current().is_some_and(|keys| keys.is_capturing())
            || (!in_binge.get() && !window_modes.is_some_and(|modes| modes.immersive()))
        {
            return;
        }
        on_key_with(
            "escape",
            KeyOptions {
                when: nsh_core::keymap::When::NotEditing,
                repeat: false,
                ..Default::default()
            },
            move |_| {
                chrome.wake();
                if let Some(modes) = window_modes.filter(|modes| modes.immersive()) {
                    modes.exit();
                } else {
                    gestures.exit_binge();
                }
            },
        );
    });
}

#[derive(Clone, Copy)]
pub(super) struct PlaybackKeys {
    pub(super) chrome: super::chrome::Chrome,
    pub(super) gestures: super::navigation::Controller,
    pub(super) paused: Signal<bool>,
    pub(super) busy: Memo<bool>,
    pub(super) position: Signal<(f64, f64)>,
    pub(super) pending_seek: Signal<Option<f64>>,
}

impl PlaybackKeys {
    pub(super) fn bind(self, enabled: Memo<bool>) {
        bind(&Action::ALL, enabled, move |action| self.dispatch(action));
    }

    fn dispatch(self, action: Action) {
        self.chrome.wake();
        match action {
            Action::PlayPause if !self.busy.get() => {
                self.paused.update(|paused| *paused = !*paused)
            }
            Action::PlayPause => {}
            Action::SeekBack | Action::SeekForward => self.seek(action == Action::SeekForward),
            Action::StepNext => self.gestures.step_keyboard(1),
            Action::StepPrev => self.gestures.step_keyboard(-1),
        }
    }

    fn seek(self, forward: bool) {
        if self.busy.get() || self.pending_seek.get_untracked().is_some() {
            return;
        }
        let (at, duration) = self.position.get_untracked();
        if let Some(target) = super::transport::skip_target(at, duration, forward) {
            self.pending_seek.set(Some(target));
        }
    }
}

pub(crate) fn bind(
    actions: &'static [Action],
    enabled: Memo<bool>,
    dispatch: impl Fn(Action) + Copy + 'static,
) {
    let Some(shortcuts) = Shortcuts::current() else {
        return;
    };
    effect(move || {
        if !enabled.get() || shortcuts.is_capturing() {
            return;
        }
        for &action in actions {
            on_key_with(
                &shortcuts.key(action),
                KeyOptions {
                    when: When::NotEditing,
                    repeat: false,
                    ..Default::default()
                },
                move |_| {
                    if enabled.get_untracked() && !shortcuts.is_capturing() {
                        dispatch(action);
                    }
                },
            );
        }
    });
}
