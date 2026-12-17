use crate::AppState;
use hongguo_api::{calendar::CalendarPage, reservation};
use hongguo_common::{AppError, AppResult};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::LazyLock;

/// 单季预约/取消的服务端结果（对应官方 `subscribe_series_album_detail[item_id]`）。
/// 调用方只在返回 `Ok` 后重新读取/刷新服务端状态，不做乐观写入。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReservationOutcome {
    /// 响应是否带本条的 `subscribe_series_album_detail` 条目；
    /// 取消预约时官方据此区分「系列预约已取消」与普通取消提示。
    pub has_series_album_detail: bool,
    /// `RelatedAlbumID`（去首尾空白；缺失/空白为 `None`；非数字保留原文，
    /// 是否可弹整季确认看 `needs_whole_series_confirmation`）。
    pub related_album_id: Option<String>,
    /// 有效季号：仅服务端 `SeasonIndex > 0` 时带出，否则 `None`（官方季号展示口径）。
    pub season_index: Option<u32>,
    /// 是否应弹「本季预约成功，为你预约该系列全部季？」确认：仅单季预约成功、条目存在且
    /// `RelatedAlbumID` 为正整数时为 `true`。
    pub needs_whole_series_confirmation: bool,
}

fn outcome_from_api(reserve: bool, outcome: reservation::SubscribeOutcome) -> ReservationOutcome {
    let detail = outcome.series_album_detail;
    let has_series_album_detail = detail.is_some();
    let related_album_id = detail.as_ref().and_then(|d| d.related_album_id.clone());
    let season_index = detail.as_ref().and_then(|d| d.season_number());
    let needs_whole_series_confirmation = reserve
        && detail
            .as_ref()
            .is_some_and(|d| d.related_item_id().is_some());
    ReservationOutcome {
        has_series_album_detail,
        related_album_id,
        season_index,
        needs_whole_series_confirmation,
    }
}

fn require_account(state: &AppState) -> AppResult<()> {
    state
        .settings()
        .account
        .as_ref()
        .ok_or_else(|| AppError::Auth("未登录".into()))?;
    Ok(())
}

pub async fn list(online: bool, state: &AppState) -> AppResult<CalendarPage> {
    require_account(state)?;
    reservation::fetch_reservations(online, &state.api_env()).await
}

pub async fn memberships(state: &AppState) -> AppResult<HashSet<String>> {
    require_account(state)?;
    let env = state.api_env();
    let (offline, online) = tokio::try_join!(
        reservation::fetch_reservations(false, &env),
        reservation::fetch_reservations(true, &env),
    )?;
    Ok(offline
        .items
        .into_iter()
        .chain(online.items)
        .map(|item| item.series_id)
        .collect())
}

pub async fn contains(id: &str, state: &AppState) -> AppResult<bool> {
    require_account(state)?;
    let env = state.api_env();
    let offline = reservation::fetch_reservations(false, &env).await?;
    let online = reservation::fetch_reservations(true, &env).await?;
    Ok(offline
        .items
        .iter()
        .chain(&online.items)
        .any(|item| item.series_id == id))
}

/// 单季预约（`reserve=true`）或取消预约（`reserve=false`）并带回整季确认信息。
/// 不写本地状态：只在 `Ok` 后由调用方刷新列表/成员关系。
pub async fn set_reserved(
    id: &str,
    reserve: bool,
    state: &AppState,
) -> AppResult<ReservationOutcome> {
    require_account(state)?;
    let outcome = reservation::subscribe_series(id, reserve, &state.api_env()).await?;
    Ok(outcome_from_api(reserve, outcome))
}

/// 兼容既有调用方：单季切换只关心成功/失败。
pub async fn toggle(id: &str, selected: bool, state: &AppState) -> AppResult<()> {
    set_reserved(id, selected, state).await.map(|_| ())
}

static WHOLE_SERIES_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

struct FlightGuard {
    key: String,
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        WHOLE_SERIES_IN_FLIGHT.lock().remove(&self.key);
    }
}

fn begin_whole_series_confirmation(related_album_id: &str) -> AppResult<FlightGuard> {
    let item_id = reservation::parse_related_album_id(related_album_id)?;
    let key = item_id.to_string();
    if !WHOLE_SERIES_IN_FLIGHT.lock().insert(key.clone()) {
        return Err(AppError::Busy("整季预约正在处理中，请稍候".into()));
    }
    Ok(FlightGuard { key })
}

/// 预约整季：对应官方确认框后的第二次请求（`item_type=18`、`op_type=1`、
/// `wish_list_all_del=0`）。`RelatedAlbumID` 空白/非数字/非正整数直接
/// [`AppError::InvalidArgs`]；同一条目的并发重复确认返回 [`AppError::Busy`]，
/// 首次调用结束（无论成败）即释放，可重试。成功仅表示服务端受理，状态刷新仍以
/// `memberships` / `contains` 或列表重读为准。
pub async fn reserve_whole_series(related_album_id: &str, state: &AppState) -> AppResult<()> {
    require_account(state)?;
    let _flight = begin_whole_series_confirmation(related_album_id)?;
    reservation::subscribe_whole_series(related_album_id, &state.api_env()).await
}

pub use reservation::{
    SelectorId, SelectorOption, SelectorRow, SelectorSelection, UpcomingAudience, UpcomingFilters,
    UpcomingItem, UpcomingPage,
};

pub async fn upcoming(
    filters: &UpcomingFilters,
    offset: i64,
    session_id: Option<&str>,
    state: &AppState,
) -> AppResult<UpcomingPage> {
    reservation::fetch_upcoming(filters, offset, session_id, &state.api_env()).await
}

pub async fn upcoming_panel(state: &AppState) -> AppResult<Vec<SelectorRow>> {
    reservation::fetch_upcoming_panel(&state.api_env()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELATED_ID: &str = "7708022468123839513";

    fn detail(related: Option<&str>, season: i64) -> reservation::SeriesAlbumDetail {
        reservation::SeriesAlbumDetail {
            related_album_id: related.map(str::to_owned),
            season_index: season,
        }
    }

    fn outcome(detail: Option<reservation::SeriesAlbumDetail>) -> reservation::SubscribeOutcome {
        reservation::SubscribeOutcome {
            series_album_detail: detail,
        }
    }

    #[test]
    fn subscribe_outcome_exposes_server_detail_for_whole_series_confirmation() {
        let result = outcome_from_api(true, outcome(Some(detail(Some(RELATED_ID), 2))));
        assert!(result.has_series_album_detail);
        assert_eq!(result.related_album_id.as_deref(), Some(RELATED_ID));
        assert_eq!(result.season_index, Some(2));
        assert!(result.needs_whole_series_confirmation);
    }

    #[test]
    fn cancel_keeps_series_detail_but_never_asks_for_confirmation() {
        let result = outcome_from_api(false, outcome(Some(detail(Some(RELATED_ID), 2))));
        assert!(result.has_series_album_detail);
        assert_eq!(result.related_album_id.as_deref(), Some(RELATED_ID));
        assert_eq!(result.season_index, Some(2));
        assert!(!result.needs_whole_series_confirmation);
    }

    #[test]
    fn unusable_related_album_ids_and_seasons_do_not_offer_confirmation() {
        let result = outcome_from_api(true, outcome(None));
        assert_eq!(result, ReservationOutcome::default());

        for (related, season) in [
            (None, 0),
            (Some(""), 0),
            (Some("   "), 2),
            (Some("abc"), 2),
            (Some("0"), 2),
            (Some("-7"), 2),
            (Some("12x"), 2),
            (Some("1.5"), 2),
        ] {
            let result = outcome_from_api(true, outcome(Some(detail(related, season))));
            assert!(result.has_series_album_detail);
            assert!(
                !result.needs_whole_series_confirmation,
                "{related:?}/{season}"
            );
            if season <= 0 {
                assert_eq!(result.season_index, None);
            }
        }
        // 官方只看 RelatedAlbumID 是否空白决定弹窗；SeasonIndex <= 0 仅表示季号未知。
        for season in [0, -1] {
            let result = outcome_from_api(true, outcome(Some(detail(Some(RELATED_ID), season))));
            assert!(result.needs_whole_series_confirmation);
            assert_eq!(result.season_index, None);
        }
    }

    #[test]
    fn whole_series_confirmation_validates_id_and_blocks_duplicate_in_flight() {
        for invalid in ["", "   ", "abc", "0", "-5", "1.2"] {
            assert!(
                matches!(
                    begin_whole_series_confirmation(invalid),
                    Err(AppError::InvalidArgs(_))
                ),
                "{invalid}"
            );
        }
        let id = "1200000000000001017";
        let first = begin_whole_series_confirmation(&format!(" {id} ")).expect("first claim");
        assert!(matches!(
            begin_whole_series_confirmation(id),
            Err(AppError::Busy(_))
        ));
        drop(first);
        let retry = begin_whole_series_confirmation(id).expect("retry after first finished");
        drop(retry);
    }
}
