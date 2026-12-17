use super::SessionHandle;
use crate::{bridge, i18n::tr, navigation::Navigation};
use nsh_core::prelude::*;
mod creators;
mod data;
mod hero;
mod prefill;
pub(crate) mod presentation;
mod related;
mod reservation;
mod reservation_gateway;
pub(crate) use prefill::DetailPrefill;

pub(super) fn page(session: SessionHandle, nav: Navigation, id: String) -> NavPage {
    crate::shell::page(nav, move || tr("nav.detail.title")).child(content(session, nav, id, None))
}

pub(super) fn seeded_page(
    session: SessionHandle,
    nav: Navigation,
    prefill: DetailPrefill,
) -> NavPage {
    crate::shell::page(nav, move || tr("nav.detail.title")).child(content(
        session,
        nav,
        prefill.series_id.clone(),
        Some(prefill),
    ))
}

fn content(
    session: SessionHandle,
    nav: Navigation,
    id: String,
    prefill: Option<DetailPrefill>,
) -> impl IntoElement {
    let detail_id = stored(id.clone());
    let data::Requests {
        result,
        metadata,
        resolving,
        resume,
    } = data::load(session, nav, id.clone(), prefill.clone());
    let selected_episode = computed(move || {
        if resolving.get() || result.error().is_some() {
            return None;
        }
        result.with(|series| {
            let series = series?;
            let recent = match resume.state() {
                ResourceState::Ready => {
                    let index = resume.with(|value| {
                        value
                            .filter(|value| value.generation == session.identity())
                            .map(|value| value.episode)
                    })?;
                    (ResourceState::Ready, index)
                }
                state => (state, None),
            };
            metadata.with(|meta| preferred_episode(series, recent, metadata.state(), meta))
        })
    });
    let social =
        crate::features::player::detail_social::observe(session, nav, result, selected_episode);
    let active = computed(move || {
        nav.routes().with(|routes| {
            routes
                .last()
                .is_some_and(|route| route.detail_id() == Some(detail_id.get().as_str()))
        })
    });
    let seeded = prefill.is_some();
    let reservation = reservation::observe(
        session,
        nav,
        detail_id,
        computed(move || seeded && active.get() && result.error().is_some()),
    );
    presentation::render(DetailState {
        nav,
        result,
        metadata,
        resolving,
        social,
        resume,
        selected_episode,
        related: related::load(session, id),
        session,
        id: detail_id,
        prefill,
        reservation,
    })
}

type SeriesData = Resource<hongguo_common::model::Series, bridge::Failure>;
type MetaData = Resource<hongguo_service::contracts::detail::SeriesMeta, bridge::Failure>;

fn preferred_episode(
    series: &hongguo_common::model::Series,
    recent: (ResourceState, Option<u32>),
    metadata_state: ResourceState,
    metadata: Option<&hongguo_service::contracts::detail::SeriesMeta>,
) -> Option<u32> {
    let recent = match recent {
        (ResourceState::Ready, index) => index,
        (ResourceState::Errored, _) => None,
        _ => return None,
    };
    if let Some(index) =
        recent.filter(|index| series.episodes.iter().any(|ep| ep.vid_index == *index))
    {
        return crate::features::player::start_episode(series, Some(index)).ok();
    }
    let anchor = match metadata_state {
        ResourceState::Ready => metadata.filter(|meta| {
            meta.series_id == series.series_id && !meta.latest_consumed_vid.is_empty()
        }),
        ResourceState::Errored => None,
        _ => return None,
    };
    let anchor_index = anchor
        .and_then(|meta| {
            series
                .episodes
                .iter()
                .find(|ep| ep.vid == meta.latest_consumed_vid)
        })
        .map(|episode| episode.vid_index);
    crate::features::player::start_episode(series, anchor_index).ok()
}

struct DetailState {
    nav: Navigation,
    result: SeriesData,
    metadata: MetaData,
    resolving: Memo<bool>,
    social: crate::features::player::detail_social::DetailSocial,
    resume: data::ResumeData,
    selected_episode: Memo<Option<u32>>,
    related: Resource<hongguo_service::contracts::detail::RelatedSeries, bridge::Failure>,
    session: SessionHandle,
    id: Stored<String>,
    prefill: Option<DetailPrefill>,
    reservation: reservation::Reservation,
}
