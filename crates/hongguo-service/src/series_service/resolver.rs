//! 剧集 ID → 完整档案解析。全部走官方 App 接口，失败就报错——不静默返回空列表。
//! 官方接口签名失效时返回 **HTTP 200 + 0 字节**而非错误码：失败日志必须打印，
//! 否则「接口挂了」会表现成「没数据」。输入只收剧集 ID。

use hongguo_common::model::Series;
use hongguo_common::{AppError, AppResult};

/// 解析剧集：输入是纯数字剧集 ID。
pub(super) async fn resolve_series(
    input: &str,
    context: hongguo_api::params::SeriesMetaContext,
    state: &crate::AppState,
) -> AppResult<Series> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidArgs("请输入剧集 ID".into()));
    }
    if !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::InvalidArgs(
            "无法识别剧集 ID（只收纯数字）".into(),
        ));
    }

    let policy = crate::play_service::detail_request_policy(
        state,
        hongguo_api::params::DetailScene::Preload,
    )
    .await;
    let list = hongguo_api::detail::fetch_episode_list_with_context(
        trimmed,
        policy,
        context,
        &state.api_env(),
    )
    .await?;
    log::info!(
        "[Series] 官方接口命中《{}》共 {} 集",
        list.title,
        list.episodes.len()
    );
    Ok(series_from_list(list))
}

/// `EpisodeList` → store 的 `Series`（单剧解析与批量预取落库共用）。
pub fn series_from_list(list: hongguo_api::detail::EpisodeList) -> Series {
    Series {
        series_id: list.series_id,
        title: list.title,
        cover: list.cover,
        episode_count: list.episodes.len() as u32,
        followed_cnt: list.followed_cnt,
        content_type: list.content_type,
        highlight: list.highlight.map(Box::new),
        episodes: list.episodes,
        tags: Vec::new(),
        dismissed: false,
    }
}
