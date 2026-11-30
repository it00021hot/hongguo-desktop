use crate::{
    features::player::presentation,
    i18n::{format_duration, tr},
    ui::Icon,
};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(in crate::features::player) enum Sequence {
    Episodes,
    Clips,
    Files,
}

impl Sequence {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Episodes => ("player.prevEpisode", "player.nextEpisode"),
            Self::Clips => ("player.prevClip", "player.nextClip"),
            Self::Files => ("localVideo.previous", "localVideo.next"),
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::features::player) enum Intent {
    Toggle,
    Previous,
    Next,
}

#[derive(Clone, Copy)]
pub(in crate::features::player) struct State {
    pub paused: Signal<bool>,
    pub play_disabled: Memo<bool>,
    pub sequence_hidden: Memo<bool>,
    pub previous_disabled: Memo<bool>,
    pub next_disabled: Memo<bool>,
    pub position: Memo<f64>,
    pub duration: Memo<f64>,
    pub sequence: Sequence,
    pub focus: [ElementRef; 3],
}

pub(in crate::features::player) fn row(
    state: State,
    send: impl Fn(Intent) + Copy + 'static,
    trailing: impl IntoElement,
) -> View {
    let [play, previous, next] = state.focus;
    let (previous_label, next_label) = state.sequence.labels();
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            presentation::player_toggle_icon(
                Icon::Play,
                Icon::Pause,
                move || !state.paused.get(),
                move || {
                    tr(if state.paused.get() {
                        "player.play"
                    } else {
                        "player.pause"
                    })
                },
            )
            .element_ref(&play)
            .disabled(state.play_disabled)
            .on_press(move || send(Intent::Toggle)),
        )
        .child(
            presentation::player_icon_button(Icon::Previous, move || tr(previous_label))
                .element_ref(&previous)
                .style_when(state.sequence_hidden, |style| style.hidden())
                .disabled(state.previous_disabled)
                .on_press(move || send(Intent::Previous)),
        )
        .child(
            presentation::player_icon_button(Icon::Next, move || tr(next_label))
                .element_ref(&next)
                .style_when(state.sequence_hidden, |style| style.hidden())
                .disabled(state.next_disabled)
                .on_press(move || send(Intent::Next)),
        )
        .child(
            text(move || {
                format!(
                    "{} / {}",
                    format_duration(state.position.get()),
                    format_duration(state.duration.get())
                )
            })
            .font_family(move || {
                nsh_base::theme()
                    .font_mono
                    .clone()
                    .unwrap_or_else(|| "monospace".into())
            })
            .text_xs()
            .line_height(px(16.0))
            .font_weight(FontWeight::NORMAL)
            .ml_1(),
        )
        .child(trailing)
}

#[derive(Clone, Copy)]
pub(in crate::features::player) struct SeekRail {
    pub position: Signal<f64>,
    pub duration: Memo<f64>,
    pub disabled: Memo<bool>,
    pub dragging: Signal<bool>,
    pub landscape: Memo<bool>,
    pub card: Memo<bool>,
}

pub(in crate::features::player) fn seek_rail(
    state: SeekRail,
    commit: impl Fn(f64) + Copy + 'static,
) -> View {
    presentation::player_seek_rail(
        presentation::player_seek(state.position, state.duration, state.card)
            .accessibility_label(move || tr("common.progress"))
            .disabled(move || state.disabled.get() || state.duration.get() <= 0.0)
            .on_change(move |value: &nsh_base::SliderValue| {
                state.dragging.set(true);
                state.position.set(value.start());
            })
            .on_change_end(move |value: &nsh_base::SliderValue| {
                let duration = state.duration.get_untracked();
                let target = value.start();
                if !state.disabled.get_untracked()
                    && duration.is_finite()
                    && duration > 0.0
                    && target.is_finite()
                {
                    commit(target.clamp(0.0, duration));
                }
                state.dragging.set(false);
            }),
        state.landscape,
        state.card,
    )
}
