use crate::ui::loading::skeleton;
use crate::ui::radii;
use nsh_core::prelude::*;

const ROWS: usize = 8;

pub(crate) fn rank_loading() -> View {
    view()
        .flex_1()
        .min_h_0()
        .child(scroll().flex_1().child(loading_rows()))
}

pub(crate) fn loading_rows() -> View {
    view().gap_2().children((0..ROWS).map(|_| {
        view()
            .h(move || px(if is_desktop() { 133.0 } else { 144.0 }))
            .flex_row()
            .items_center()
            .gap_3()
            .p(move || px(if is_desktop() { 12.0 } else { 10.0 }))
            .rounded(radii::card())
            .border_1()
            .border_color(move || nsh_base::theme().border)
            .child(
                skeleton()
                    .w(move || px(if is_desktop() { 80.0 } else { 72.0 }))
                    .h(move || px(if is_desktop() { 106.0 } else { 96.0 }))
                    .flex_shrink_0(),
            )
            .child(
                view()
                    .flex_1()
                    .gap_2()
                    .child(skeleton().h_4().w(percentage(0.45)))
                    .child(skeleton().h_3().w(percentage(0.28)))
                    .child(skeleton().h_3().w(percentage(0.65))),
            )
    }))
}
