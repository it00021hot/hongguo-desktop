//! 起点决策：这一剧从第几集、什么位置开始播。「看过 > [`RESUME_THRESHOLD_SECS`]」的单一实现。
//! 本地断点（播放期 5 秒一写）与云端观看历史（约 1 分钟一报）**谁更新用谁**——本地只覆盖
//! 本应用，云端跨端但有延迟，比较 `updated_at` 取新者；都没有回落第 1 集。

use hongguo_api::history::WatchHistoryItem;
use hongguo_common::AppResult;
use hongguo_common::model::playback::{RESUME_THRESHOLD_SECS, resume_position};

/// 起点决策，返回 `(集号, 起播秒)`；无断点时 `(1, 0.0)`。云端行的 vid_index 0/1 基混杂
///（早期客户端上报 0 基），按既有口径对 0 钳 1。
pub fn resolve_recent_entry(
    state: &crate::AppState,
    series_id: &str,
    history: &[WatchHistoryItem],
) -> AppResult<(u32, f64)> {
    Ok(recent_position(state, series_id, history)?.unwrap_or((1, 0.0)))
}

pub fn recent_position(
    state: &crate::AppState,
    series_id: &str,
    history: &[WatchHistoryItem],
) -> AppResult<Option<(u32, f64)>> {
    let local = state
        .store
        .series_last_position(series_id)?
        .filter(|(_, p)| p.current_time > RESUME_THRESHOLD_SECS)
        .map(|(idx, p)| (idx, p.current_time, p.duration, p.updated_at));
    let threshold_ms = (RESUME_THRESHOLD_SECS * 1000.0) as i64;
    let cloud = history
        .iter()
        .find(|h| h.series_id == series_id && h.position_ms > threshold_ms);
    Ok(decide_entry(local, cloud))
}

/// 纯决策（`resolve_recent_entry` 的可测内核，`local` = `(集号, 起播秒, 时长, 更新时刻)`）：
/// 本地与云端都过「看过」闸后比较更新时间取新者；同刻（理论罕见）本地的集内位置更新，归本地。
fn decide_entry(
    local: Option<(u32, f64, f64, i64)>,
    cloud: Option<&WatchHistoryItem>,
) -> Option<(u32, f64)> {
    let cloud = cloud.and_then(|item| {
        let index = u32::try_from(item.vid_index.max(1)).ok()?;
        Some((index, item))
    });
    if let Some((index, at, duration, updated_at)) = local
        && cloud.is_none_or(|(_, item)| updated_at >= item.updated_at_ms)
    {
        return Some((index, resume_position(at, duration)));
    }
    let (index, item) = cloud?;
    Some((
        index,
        resume_position(
            item.position_ms as f64 / 1000.0,
            item.duration_ms as f64 / 1000.0,
        ),
    ))
}
