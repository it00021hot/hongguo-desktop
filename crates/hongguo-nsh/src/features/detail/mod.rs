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
    let seeded_online = prefill.as_ref().is_some_and(|prefill| prefill.is_online);
    let upcoming_source =
        computed(move || metadata.with(|meta| upcoming_source_active(meta, seeded, seeded_online)));
    let awaiting_metadata =
        computed(move || !seeded && metadata.loading() && result.error().is_some());
    let upcoming = computed(move || {
        matches!(
            failure_branch(
                upcoming_source.get(),
                resolving.get(),
                result.with(|series| series.is_some()),
                result.error().is_some(),
                awaiting_metadata.get(),
            ),
            FailureBranch::Upcoming
        )
    });
    let reservation = reservation::observe(
        session,
        nav,
        detail_id,
        computed(move || upcoming_source.get() && active.get() && result.error().is_some()),
    );
    presentation::render(DetailState {
        nav,
        result,
        metadata,
        resolving,
        upcoming,
        awaiting_metadata,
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

/// 是否按「未上线」来源态处理（二态：不是已上线一律按未上线）。
/// 元信息有值（解析成功，或失败后由来源 prefill 兜底构造）时以 `!meta.is_online` 为准；
/// 元信息尚未返回时才暂用来源页显式态。
fn upcoming_source_active(
    meta: Option<&hongguo_service::contracts::detail::SeriesMeta>,
    seeded: bool,
    seeded_online: bool,
) -> bool {
    meta.map_or(seeded && !seeded_online, |meta| !meta.is_online)
}

/// 分集请求失败时的页面分支（二态：不是已上线都按未上线处理）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureBranch {
    /// 有分集结果、尚无错误，或仍在加载：保持普通详情/加载中。
    Normal,
    /// 分集失败但无 prefill 的元信息尚未返回：等待上线态判定，不误闪错误或未上线。
    Deciding,
    /// 未上线/无法确认：显示「即将上线」与预约，不显示错误态。
    Upcoming,
    /// 可确认已上线却加载失败：保留错误与重试。
    Error,
}

fn failure_branch(
    upcoming_source: bool,
    resolving: bool,
    has_series: bool,
    has_error: bool,
    awaiting_metadata: bool,
) -> FailureBranch {
    if has_series || !has_error {
        return FailureBranch::Normal;
    }
    if resolving || awaiting_metadata {
        return FailureBranch::Deciding;
    }
    if upcoming_source {
        FailureBranch::Upcoming
    } else {
        FailureBranch::Error
    }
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
    upcoming: Memo<bool>,
    awaiting_metadata: Memo<bool>,
    social: crate::features::player::detail_social::DetailSocial,
    resume: data::ResumeData,
    selected_episode: Memo<Option<u32>>,
    related: Resource<hongguo_service::contracts::detail::RelatedSeries, bridge::Failure>,
    session: SessionHandle,
    id: Stored<String>,
    prefill: Option<DetailPrefill>,
    reservation: reservation::Reservation,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(is_online: bool) -> hongguo_service::contracts::detail::SeriesMeta {
        hongguo_service::contracts::detail::SeriesMeta {
            series_id: "7717711678774709310".into(),
            title: "长生狱主，一念镇九幽第十二季".into(),
            cover: "https://example.invalid/cover.jpg".into(),
            tags: vec!["玄幻".into()],
            intro: "简介".into(),
            is_online,
            ..Default::default()
        }
    }

    #[test]
    fn upcoming_source_uses_parsed_is_online_for_direct_links() {
        // 无 prefill 直链：只看元信息的 is_online，不再用 online_time 兜底。
        let future = hongguo_service::contracts::detail::SeriesMeta {
            online_time: hongguo_common::utils::time::now_ms() + 60_000,
            ..meta(false)
        };
        assert!(upcoming_source_active(Some(&future), false, false));
        assert!(upcoming_source_active(Some(&meta(false)), false, false));
        assert!(!upcoming_source_active(Some(&meta(true)), false, false));
        // 元信息未成功也没有来源快照：保留原错误与重试，不进入未上线态。
        assert!(!upcoming_source_active(None, false, false));
    }

    #[test]
    fn upcoming_source_uses_prefill_hint_until_metadata_arrives() {
        // 元信息尚未返回：暂用来源页显式态。
        assert!(upcoming_source_active(None, true, false));
        assert!(!upcoming_source_active(None, true, true));
        // 元信息成功：以解析结果为准，即使与来源页显式态相反。
        assert!(!upcoming_source_active(Some(&meta(true)), true, false));
        assert!(upcoming_source_active(Some(&meta(false)), true, true));
    }

    #[test]
    fn metadata_fallback_snapshot_keeps_header_fields_and_online_state() {
        let prefill = DetailPrefill::from_metadata(&meta(true));
        let series = prefill.series();
        assert_eq!(series.series_id, "7717711678774709310");
        assert_eq!(series.title, "长生狱主，一念镇九幽第十二季");
        assert_eq!(series.cover, "https://example.invalid/cover.jpg");
        assert_eq!(series.tags, vec!["玄幻".to_string()]);
        // 元信息失败兜底：`metadata()` 必须带出来源 prefill 的显式上线态。
        let online_seed = DetailPrefill {
            series_id: "7717711678774709310".into(),
            is_online: true,
            ..Default::default()
        };
        assert!(online_seed.metadata().is_online);
        assert!(!DetailPrefill::default().metadata().is_online);
    }

    #[test]
    fn direct_link_without_online_time_or_with_future_schedule_is_upcoming() {
        let no_time = meta(false);
        assert_eq!(no_time.online_time, 0);
        assert!(upcoming_source_active(Some(&no_time), false, false));
        let future = hongguo_service::contracts::detail::SeriesMeta {
            online_time: hongguo_common::utils::time::now_ms() + 60_000,
            ..meta(false)
        };
        assert!(upcoming_source_active(Some(&future), false, false));
        assert_eq!(
            failure_branch(true, false, false, true, false),
            FailureBranch::Upcoming
        );
    }

    #[test]
    fn confirmed_online_failure_keeps_error_and_retry() {
        assert!(!upcoming_source_active(Some(&meta(true)), false, false));
        assert_eq!(
            failure_branch(false, false, false, true, false),
            FailureBranch::Error
        );
        assert_eq!(
            failure_branch(true, false, false, true, false),
            FailureBranch::Upcoming
        );
        // 已有分集优先，不因刷新失败切换为未上线。
        assert_eq!(
            failure_branch(true, false, true, true, false),
            FailureBranch::Normal
        );
    }

    #[test]
    fn waiting_for_metadata_defers_branch_and_prefill_two_states_hold() {
        // 无 prefill 且元信息尚未返回：等待，不提前显示错误或未上线。
        assert_eq!(
            failure_branch(false, false, false, true, true),
            FailureBranch::Deciding
        );
        // prefill 显式已上线：分集失败直接保留错误+重试。
        let online = DetailPrefill {
            is_online: true,
            ..Default::default()
        };
        assert_eq!(
            failure_branch(
                upcoming_source_active(Some(&online.metadata()), true, online.is_online),
                false,
                false,
                true,
                false,
            ),
            FailureBranch::Error
        );
        // prefill 未上线/无法确认：进入即将上线，不显示错误态。
        let upcoming = DetailPrefill::default();
        assert_eq!(
            failure_branch(
                upcoming_source_active(Some(&upcoming.metadata()), true, upcoming.is_online),
                false,
                false,
                true,
                false,
            ),
            FailureBranch::Upcoming
        );
    }
}
