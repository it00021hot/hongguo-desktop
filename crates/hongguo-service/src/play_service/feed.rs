use crate::{AppState, contracts::history::WatchHistoryItem, runtime, series_service};
use futures_util::future::join_all;
use hongguo_api::params::PlayerModelScene;
use hongguo_common::{AppError, AppResult};

struct FeedEntry {
    id: String,
    episode: u32,
}

pub async fn prefetch(
    state: &AppState,
    series_ids: Vec<String>,
    history: Vec<WatchHistoryItem>,
) -> AppResult<()> {
    let budget = super::prefetch_budget(state).await;
    let ids: Vec<String> = series_ids.into_iter().take(budget.count as usize).collect();
    log::info!(
        "[Prefetch] 首页候选开始 ids={} budget_count={} budget_bytes={}",
        ids.len(),
        budget.count,
        budget.bytes
    );
    let resolved = join_all(
        ids.into_iter()
            .map(|id| resolve_entry(state, id, history.clone())),
    )
    .await;
    let mut entries = Vec::new();
    for result in resolved {
        match result {
            Ok(Some(entry)) => entries.push(entry),
            Ok(None) => {}
            Err(error) => log::warn!("[Prefetch] 首页候选档案解析失败: {error}"),
        }
    }
    // 官方首页预取先把候选剧的入口集合并进一次批量模型请求，再按同一组
    // 候选启动媒体头预取。媒体流仍由 online::prefetch_stream 的既有信号量限流。
    let gathered = join_all(entries.into_iter().map(|entry| async move {
        let candidates = super::local::collect_prefetch_candidates(
            state,
            &entry.id,
            entry.episode..=entry.episode,
            super::local::PlaybackOrigin::Feed,
        )
        .await;
        (entry, candidates)
    }))
    .await;
    let mut candidates = Vec::new();
    let mut jobs = Vec::new();
    for (entry, found) in gathered {
        if found.is_empty() {
            continue;
        }
        candidates.extend(found);
        jobs.push(entry);
    }
    log::info!(
        "[Prefetch] 首页候选批量开始 entries={} models={} jobs={}",
        jobs.len(),
        candidates.len(),
        jobs.len()
    );
    if candidates.is_empty() {
        return Ok(());
    }
    let env = state.api_env();
    let policy = super::model_request_policy(state).await;
    match hongguo_api::play_url::fetch_play_scene(
        &candidates,
        PlayerModelScene::Preload,
        None,
        crate::device::stream_cap(),
        policy,
        &env,
    )
    .await
    {
        Ok(stored) => log::info!(
            "[Prefetch] 首页候选批量模型完成 requested={} stored={stored}",
            candidates.len()
        ),
        Err(error) => log::warn!("[Prefetch] 首页候选批量模型预取失败: {error}"),
    }
    let results = join_all(jobs.into_iter().filter_map(|entry| {
        let vid = super::local::episode_vid(&state.store, &entry.id, entry.episode)?;
        Some(async move {
            super::online::prefetch_stream(
                state,
                &vid,
                &format!("{}:{}", entry.id, entry.episode),
                budget.bytes,
            )
            .await
        })
    }))
    .await;
    if let Some(error) = results.into_iter().find_map(Result::err) {
        return Err(error);
    }
    Ok(())
}

async fn resolve_entry(
    state: &AppState,
    id: String,
    history: Vec<WatchHistoryItem>,
) -> AppResult<Option<FeedEntry>> {
    let working = state.clone();
    let series_id = id.clone();
    let archived = runtime::spawn_blocking(move || working.store.series_by_id(&series_id))
        .await
        .map_err(|error| AppError::Internal(error.to_string()))??;
    let series = match archived {
        Some(series) => series,
        None => series_service::resolve(&id, state).await?,
    };
    let working = state.clone();
    let episode = runtime::spawn_blocking(move || {
        let (preferred, _) =
            super::resume::resolve_recent_entry(&working, &series.series_id, &history)?;
        let episode = series
            .episodes
            .iter()
            .find(|episode| episode.vid_index == preferred)
            .or_else(|| {
                series
                    .episodes
                    .iter()
                    .min_by_key(|episode| episode.vid_index)
            })
            .map(|episode| episode.vid_index);
        series_service::registry::upsert_and_persist(&working, series)?;
        Ok::<_, AppError>(episode)
    })
    .await
    .map_err(|error| AppError::Internal(error.to_string()))??;
    let Some(episode) = episode else {
        return Ok(None);
    };
    if state
        .queue()
        .completed_path(&id, episode)
        .is_some_and(|path| std::path::Path::new(&path).is_file())
    {
        return Ok(None);
    }
    Ok(Some(FeedEntry { id, episode }))
}
