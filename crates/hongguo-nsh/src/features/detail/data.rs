use super::{DetailPrefill, MetaData, SeriesData};
use crate::{bridge, features::SessionHandle, navigation::Navigation};
use hongguo_service::catalog_service::{self, SeriesMetaContext, SeriesMetaViewport};
use nsh_core::prelude::*;
use std::convert::Infallible;
use std::num::NonZeroU32;

const EPISODE_WIDGET_WIDTH_POINTS: f32 = 36.0;

type SearchDetailResult = Result<catalog_service::SearchSeriesDetail, bridge::Failure>;
type SearchDetailData = Resource<(u64, SearchDetailResult), Infallible>;

#[derive(Clone)]
pub(super) struct Resume {
    pub generation: u64,
    pub episode: Option<u32>,
    pub history_error: Option<bridge::Failure>,
}

pub(super) type ResumeData = Resource<Resume, bridge::Failure>;

pub(super) struct Requests {
    pub result: SeriesData,
    pub metadata: MetaData,
    pub resolving: Memo<bool>,
    pub resume: ResumeData,
}

pub(super) fn load(
    session: SessionHandle,
    nav: Navigation,
    id: String,
    seed: Option<DetailPrefill>,
) -> Requests {
    let from_search = seed.as_ref().is_some_and(|prefill| prefill.from_search);
    let request_context = move || SeriesMetaContext {
        from_search,
        viewport: detail_viewport(),
    };
    let resume = load_resume(session, nav, id.clone());
    let search_detail =
        from_search.then(|| load_search_detail(session, id.clone(), request_context));
    let meta_id = id.clone();
    let metadata = resource(
        move || {
            let generation = session.identity();
            select_search_detail(search_detail, generation, |detail| match detail {
                Ok(detail) => Ok(detail.metadata.clone()),
                Err(error) => Err(error.clone()),
            })
            .map(|shared| (meta_id.clone(), generation, shared))
        },
        move |(id, _, shared), _| {
            let state = session.with(|session| session.state.clone());
            let fallback = seed.as_ref().map(DetailPrefill::metadata);
            let context = request_context();
            async move {
                let metadata = match shared {
                    Some(metadata) => metadata,
                    None => {
                        bridge::request(async move {
                            catalog_service::metadata_with_context(&id, context, &state).await
                        })
                        .await
                    }
                };
                metadata.or_else(|error| fallback.ok_or(error))
            }
        },
    );
    let result = resource(
        move || {
            select_search_detail(search_detail, session.identity(), |detail| {
                detail
                    .as_ref()
                    .ok()
                    .and_then(|detail| detail.series.clone())
            })
            .map(|shared| (id.clone(), shared.flatten()))
        },
        move |(id, shared), _| {
            let state = session.with(|session| session.state.clone());
            let context = request_context();
            bridge::request(async move {
                let series = match shared {
                    Some(series) => series,
                    None => {
                        hongguo_service::series_service::resolve_with_context(&id, context, &state)
                            .await?
                    }
                };
                hongguo_service::series_service::registry::upsert_and_persist(
                    &state,
                    series.clone(),
                )?;
                Ok(series)
            })
        },
    );
    let resolving =
        computed(move || result.loading() || search_detail.is_some_and(|detail| detail.loading()));
    Requests {
        result,
        metadata,
        resolving,
        resume,
    }
}

fn load_search_detail(
    session: SessionHandle,
    id: String,
    request_context: impl Fn() -> SeriesMetaContext + 'static,
) -> SearchDetailData {
    resource(
        move || Some((id.clone(), session.identity())),
        move |(id, generation), _| {
            let state = session.with(|session| session.state.clone());
            let context = request_context();
            async move {
                let detail = bridge::request(async move {
                    catalog_service::search_series_detail(&id, context, &state).await
                })
                .await;
                Ok((generation, detail))
            }
        },
    )
}

fn select_search_detail<T>(
    request: Option<SearchDetailData>,
    generation: u64,
    select: impl FnOnce(&SearchDetailResult) -> T,
) -> Option<Option<T>> {
    match request {
        Some(request) => request.with(|response| {
            let (response_generation, detail) = response?;
            (*response_generation == generation).then(|| Some(select(detail)))
        }),
        None => Some(None),
    }
}

fn load_resume(session: SessionHandle, nav: Navigation, position_id: String) -> ResumeData {
    resource(
        move || {
            nav.routes()
                .with(|routes| {
                    routes
                        .last()
                        .is_some_and(|route| route.detail_id() == Some(position_id.as_str()))
                })
                .then(|| (position_id.clone(), session.identity(), session.library()))
        },
        move |(id, generation, _), _| {
            let state = session.with(|session| session.clone());
            bridge::request(async move {
                let account = hongguo_service::history_service::account(&state.state);
                let sources = state.personal.recent(&state.state)?;
                let (history, history_error) =
                    match hongguo_service::history_service::list(&state.state, account.clone())
                        .await
                    {
                        Ok(page) => (page.items, None),
                        Err(error) => (sources.history.clone(), Some(bridge::Failure::from(error))),
                    };
                let working = state.state.clone();
                let series_id = id.clone();
                let position = hongguo_service::runtime::spawn_blocking(move || {
                    hongguo_service::play_service::resume::recent_position(
                        &working, &series_id, &history,
                    )
                })
                .await
                .map_err(|error| hongguo_common::AppError::Internal(error.to_string()))??;
                if account != hongguo_service::history_service::account(&state.state) {
                    return Err(hongguo_common::AppError::Auth(
                        "playback entry identity changed".into(),
                    ));
                }
                if let Some((episode, at)) = position {
                    state
                        .personal
                        .remember(&state.state, &sources, id, episode, at)?;
                }
                Ok(Resume {
                    generation,
                    episode: position.map(|(episode, _)| episode),
                    history_error,
                })
            })
        },
    )
}

fn detail_viewport() -> Option<SeriesMetaViewport> {
    let scale = pixel_ratio();
    let to_pixels = |span: Points| {
        let width = u32::try_from(span.to_device_pixels(scale).0).ok()?;
        NonZeroU32::new(width)
    };
    Some(SeriesMetaViewport {
        screen_width_px: to_pixels(window().width)?,
        widget_width_px: to_pixels(px(EPISODE_WIDGET_WIDTH_POINTS))?,
    })
}
