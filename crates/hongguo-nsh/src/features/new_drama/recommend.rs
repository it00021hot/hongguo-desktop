use super::{
    SessionHandle,
    model::{Audience, Query, finish_recommendation},
};
use crate::{bridge, i18n::tr, navigation::Navigation, ui};
use hongguo_common::model::TaskStatus;
use hongguo_service::contracts::rank::RankPage;
use nsh_core::prelude::*;
use std::future::Future;

pub(super) fn content(session: SessionHandle, nav: Navigation, active: Memo<bool>) -> View {
    let (query, feed) = data(
        active,
        move || session.identity(),
        move |query| {
            let state = session.with(|session| session.state.clone());
            bridge::request(async move {
                let page = hongguo_service::catalog_service::new_drama(
                    query.audience.value(),
                    query.offset,
                    (!query.session.is_empty()).then_some(query.session.as_str()),
                    &state,
                )
                .await?;
                Ok(finish_recommendation(page, query))
            })
        },
    );
    let cards = computed(move || {
        session.downloads();
        let completed = session
            .with(|session| session.state.queue().all())
            .into_iter()
            .filter(|task| task.status == TaskStatus::Completed)
            .fold(
                std::collections::HashMap::<String, usize>::new(),
                |mut counts, task| {
                    *counts.entry(task.series_id).or_default() += 1;
                    counts
                },
            );
        feed.with(|page| {
            page.map(|page| {
                page.items
                    .iter()
                    .cloned()
                    .map(|item| {
                        let downloaded = completed.get(&item.series_id).copied().unwrap_or(0);
                        super::model::card(item, downloaded)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    });
    let initial = computed(move || feed.loading() && cards.with(Vec::is_empty));
    let fetching_more = computed(move || feed.loading() && query.with(|query| query.offset > 0));
    let grid = view()
        .flex_1()
        .min_h(px(0.0))
        .child(when(initial, move || {
            scroll().flex_1().child(
                view()
                    .px_4()
                    .child(crate::features::browse::presentation::browse_loading()),
            )
        }))
        .child(when(
            move || feed.error().is_some(),
            move || {
                view().px_4().child(super::super::error_state(
                    move || {
                        feed.error()
                            .map_or_else(SharedString::default, |error| error.text())
                    },
                    move || feed.refetch(),
                ))
            },
        ))
        .child(when(
            move || {
                !feed.loading()
                    && feed.error().is_none()
                    && feed.with(|page| page.is_some_and(|page| page.items.is_empty()))
            },
            move || {
                view()
                    .px_4()
                    .child(crate::features::browse::presentation::browse_empty(
                        move || tr("newDrama.emptyRecommend"),
                    ))
            },
        ))
        .child(
            ui::refresh_shade(move || feed.loading() && !initial.get() && !fetching_more.get())
                .style_when(
                    move || feed.error().is_some() || cards.with(Vec::is_empty),
                    |style| style.hidden(),
                )
                .child(crate::features::new_drama::presentation::new_drama_grid(
                    cards,
                    move || {
                        feed.with(|page| {
                            page.is_some_and(|page| !page.has_more && !page.items.is_empty())
                        })
                    },
                    fetching_more,
                    move |id| {
                        let item = feed.with(|page| {
                            page.and_then(|page| {
                                page.items.iter().find(|item| item.series_id == id).cloned()
                            })
                        });
                        if let Some(item) = item {
                            nav.detail(crate::navigation::DetailPrefill::from_rank(&item));
                        }
                    },
                    move || {
                        if !active.get_untracked() || feed.loading() || feed.error().is_some() {
                            return;
                        }
                        if let Some(page) = feed.get() {
                            if !page.has_more {
                                return;
                            }
                            query.update(|query| {
                                query.offset = page.next_offset;
                                query.session = page.session_id;
                                query.previous = page.items;
                                query.identity = session.identity();
                            });
                        }
                    },
                    move || query.with(|query| query.audience.value()),
                )),
        );
    presentation(
        move || query.with(|query| query.audience),
        move |audience| {
            query.set(Query {
                audience,
                identity: session.identity(),
                ..Default::default()
            })
        },
        grid,
    )
}

pub(super) fn data<Fut: Future<Output = Result<RankPage, bridge::Failure>> + 'static>(
    active: Memo<bool>,
    identity: impl Fn() -> u64 + Copy + 'static,
    fetch: impl Fn(Query) -> Fut + 'static,
) -> (Signal<Query>, Resource<RankPage, bridge::Failure>) {
    crate::view_memory::cached("new-recommend", move || {
        let query = crate::view_memory::scope("new").projected(
            "recommend",
            Query {
                identity: identity(),
                ..Default::default()
            },
            |query| Query {
                audience: query.audience,
                ..Default::default()
            },
        );
        crate::view_memory::track_identity(identity, query, |query, identity| {
            query.identity = identity;
            query.offset = 0;
            query.session.clear();
            query.previous.clear();
        });
        let feed = resource(
            move || active.get().then(|| (query.get(), identity())),
            move |(mut query, identity), _| {
                if query.identity != identity {
                    query.offset = 0;
                    query.session.clear();
                    query.previous.clear();
                }
                fetch(query)
            },
        );
        (query, feed)
    })
}

pub(super) fn presentation(
    audience: impl IntoReactive<Audience>,
    select: impl Fn(Audience) + Clone + 'static,
    content: impl IntoElement,
) -> View {
    let audience = audience.into_reactive();
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(
            view()
                .px_4()
                .flex_row()
                .items_center()
                .justify_end()
                .flex_wrap()
                .gap_2()
                .style_when(move || !is_desktop(), |style| style.gap_x(px(20.0)))
                .children(
                    [
                        (Audience::All, "newDrama.gender.all"),
                        (Audience::Male, "newDrama.gender.male"),
                        (Audience::Female, "newDrama.gender.female"),
                    ]
                    .into_iter()
                    .map(move |(value, label)| {
                        let current = audience.clone();
                        let select = select.clone();
                        crate::features::library::presentation::history_filter(
                            move || tr(label),
                            computed(move || current.get() == value),
                        )
                        .on_press(move || select(value))
                    }),
                ),
        )
        .child(content)
}
