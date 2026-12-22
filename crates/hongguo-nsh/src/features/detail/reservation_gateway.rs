//! 详情页预约与 Core（hongguo-service）之间的适配层。
//!
//! 对接 `hongguo_service::reservation_service`：
//! - 单季预约 / 取消走 `set_reserved`，响应是否带 `subscribe_series_album_detail`
//!   映射为 `ToggleOutcome::detail`，供取消提示区分系列与单季；
//! - 是否弹出整季确认框以 Core 的 `needs_whole_series_confirmation` 为准，同时要求
//!   `related_album_id` 去空白后非空（官方仅对有效正整数 RelatedAlbumID 发整季请求）；
//! - 整季预约走 `reserve_whole_series`（`item_type=18, op_type=1`）。

use hongguo_common::AppResult;
use hongguo_service::{AppState, reservation_service};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SeriesAlbumDetail {
    pub related_album_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ToggleOutcome {
    pub detail: Option<SeriesAlbumDetail>,
    pub needs_whole_series_confirmation: bool,
}

impl ToggleOutcome {
    /// 单季预约成功后是否需要弹出「预约该系列全部季」确认。
    /// 必须以 Core 的 `needs_whole_series_confirmation` 为准，且 `related_album_id`
    /// 去空白后非空；响应无 detail 或 `related_album_id` 不可用时不弹，保持原有单季提示。
    pub(super) fn series_confirm_target(&self) -> Option<&str> {
        if !self.needs_whole_series_confirmation {
            return None;
        }
        self.detail
            .as_ref()
            .map(|detail| detail.related_album_id.trim())
            .filter(|album_id| !album_id.is_empty())
    }

    /// 取消预约按响应是否带 `subscribe_series_album_detail` 区分系列与单季。
    pub(super) fn cancels_series(&self) -> bool {
        self.detail.is_some()
    }
}

fn map_outcome(outcome: reservation_service::ReservationOutcome) -> ToggleOutcome {
    let reservation_service::ReservationOutcome {
        has_series_album_detail,
        related_album_id,
        season_index: _,
        needs_whole_series_confirmation,
    } = outcome;
    ToggleOutcome {
        detail: has_series_album_detail.then(|| SeriesAlbumDetail {
            related_album_id: related_album_id.unwrap_or_default(),
        }),
        needs_whole_series_confirmation,
    }
}

/// 单季预约 / 取消（`item_type=1`）。
pub(super) async fn toggle(id: &str, selected: bool, state: &AppState) -> AppResult<ToggleOutcome> {
    reservation_service::set_reserved(id, selected, state)
        .await
        .map(map_outcome)
}

/// 整季预约（`item_id=related_album_id`，`item_type=18`，`op_type=1`）。
pub(super) async fn reserve_series(album_id: &str, state: &AppState) -> AppResult<()> {
    reservation_service::reserve_whole_series(album_id, state).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core_outcome(
        has_series_album_detail: bool,
        related_album_id: Option<&str>,
        needs_whole_series_confirmation: bool,
    ) -> reservation_service::ReservationOutcome {
        reservation_service::ReservationOutcome {
            has_series_album_detail,
            related_album_id: related_album_id.map(str::to_owned),
            season_index: None,
            needs_whole_series_confirmation,
        }
    }

    fn outcome(
        related_album_id: Option<&str>,
        needs_whole_series_confirmation: bool,
    ) -> ToggleOutcome {
        ToggleOutcome {
            detail: related_album_id.map(|album_id| SeriesAlbumDetail {
                related_album_id: album_id.to_owned(),
            }),
            needs_whole_series_confirmation,
        }
    }

    #[test]
    fn maps_series_album_detail_presence_and_confirmation_flag() {
        let missing = map_outcome(core_outcome(false, None, false));
        assert_eq!(missing, ToggleOutcome::default());
        assert!(!missing.cancels_series());
        assert_eq!(missing.series_confirm_target(), None);

        let reservable = map_outcome(core_outcome(true, Some(" 12345 "), true));
        assert_eq!(
            reservable,
            ToggleOutcome {
                detail: Some(SeriesAlbumDetail {
                    related_album_id: " 12345 ".into(),
                }),
                needs_whole_series_confirmation: true,
            }
        );
        assert!(reservable.cancels_series());
        assert_eq!(reservable.series_confirm_target(), Some("12345"));

        let blank_related = map_outcome(core_outcome(true, None, false));
        assert_eq!(
            blank_related.detail,
            Some(SeriesAlbumDetail {
                related_album_id: String::new(),
            })
        );
        assert!(blank_related.cancels_series());
        assert_eq!(blank_related.series_confirm_target(), None);

        let unusable_related = map_outcome(core_outcome(true, Some("abc"), false));
        assert_eq!(
            unusable_related.detail,
            Some(SeriesAlbumDetail {
                related_album_id: "abc".into(),
            })
        );
        assert!(unusable_related.cancels_series());
        assert_eq!(unusable_related.series_confirm_target(), None);
    }

    #[test]
    fn confirm_target_requires_core_flag_and_non_blank_album_id() {
        assert_eq!(outcome(None, false).series_confirm_target(), None);
        assert_eq!(outcome(None, true).series_confirm_target(), None);
        assert_eq!(outcome(Some("12345"), false).series_confirm_target(), None);
        assert_eq!(outcome(Some(""), true).series_confirm_target(), None);
        assert_eq!(outcome(Some("   "), true).series_confirm_target(), None);
        assert_eq!(
            outcome(Some(" 12345 "), true).series_confirm_target(),
            Some("12345")
        );
    }

    #[test]
    fn cancel_reports_series_whenever_response_carries_detail() {
        assert!(!outcome(None, false).cancels_series());
        assert!(outcome(Some(""), false).cancels_series());
        assert!(outcome(Some(" 12345 "), false).cancels_series());
        let cancel_with_detail = map_outcome(core_outcome(true, Some("12345"), false));
        assert!(cancel_with_detail.cancels_series());
        assert_eq!(cancel_with_detail.series_confirm_target(), None);
    }
}
