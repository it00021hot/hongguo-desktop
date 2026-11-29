//! 断点续播读写。存储切到数据库后全是对 [`hongguo_store::Store`] 的单行/单表操作：
//! 保存是单行 UPSERT，历史是「每部剧最新一集」的聚合查询 + 档案表取剧名封面。

use crate::app_state::AppState;
use hongguo_common::model::{LocalHistoryItem, PlaybackPosition};

pub fn save_local_history(
    state: &AppState,
    history: &LocalHistoryItem,
    current_time: f64,
    duration: f64,
) -> hongguo_common::AppResult<()> {
    state.store.save_playback_position(
        &history.series_id,
        history.vid_index,
        &PlaybackPosition::new(current_time, duration),
    )?;
    state.store.upsert_local_history(history)
}

/// 读取未完成集的有效断点，已完成的集从头播放。
pub fn load(state: &AppState, series_id: &str, vid_index: u32) -> hongguo_common::AppResult<f64> {
    let saved = state.store.playback_position(series_id, vid_index)?;
    let start = saved
        .as_ref()
        .filter(|p| p.is_resumable())
        .map(|p| p.current_time)
        .unwrap_or(0.0);
    log::debug!(
        "resume seriesId={series_id} episode={vid_index} savedPositionSeconds={:?} durationSeconds={:?} startPositionSeconds={start}",
        saved.as_ref().map(|position| position.current_time),
        saved.as_ref().map(|position| position.duration),
    );
    Ok(start)
}
