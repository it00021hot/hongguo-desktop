use hongguo_common::{
    AppError, AppResult,
    model::{Highlight, Series},
};
use hongguo_service::{runtime, series_service::registry};
use std::sync::Arc;

pub(crate) async fn resolve_start(
    session: Arc<crate::bootstrap::Session>,
    id: String,
) -> AppResult<(String, u32)> {
    let state = session.state.clone();
    let (series, sources) = tokio::try_join!(
        resolve_archive(session.clone(), id),
        session.personal.read(&state),
    )?;
    resolve_entry(session, series, sources, None).await
}

/// 关注卡片指定作品视频，不用剧集历史覆盖它。
pub(crate) async fn resolve_feed_start(
    session: Arc<crate::bootstrap::Session>,
    id: String,
    vid: Option<String>,
    highlight: Option<Highlight>,
) -> AppResult<(String, u32)> {
    let sources = session.personal.recent(&session.state)?;
    let mut series = resolve_archive(session.clone(), id).await?;
    if let Some(highlight) = highlight {
        series.highlight = Some(Box::new(highlight));
    }
    resolve_entry(session, series, sources, vid).await
}

async fn resolve_entry(
    session: Arc<crate::bootstrap::Session>,
    series: Series,
    sources: Arc<hongguo_service::personal_service::Sources>,
    vid: Option<String>,
) -> AppResult<(String, u32)> {
    let state = session.state.clone();
    let snapshot = sources.clone();
    let working = state.clone();
    let (id, episode, at) = runtime::spawn_blocking(move || {
        let (preferred, at) = hongguo_service::play_service::resume::resolve_recent_entry(
            &working,
            &series.series_id,
            &snapshot.history,
        )?;
        let episode = match vid {
            Some(vid) => series
                .episodes
                .iter()
                .find(|item| item.vid == vid)
                .map(|item| item.vid_index)
                .ok_or_else(|| AppError::NotFound("作品暂无可播放视频".into()))?,
            None => start_episode(&series, Some(preferred))?,
        };
        let id = series.series_id.clone();
        registry::upsert_and_persist(&working, series)?;
        Ok::<_, AppError>((id, episode, if episode == preferred { at } else { 0.0 }))
    })
    .await
    .map_err(|error| AppError::Internal(error.to_string()))??;
    session
        .personal
        .remember(&state, &sources, id.clone(), episode, at)?;
    Ok((id, episode))
}

/// Keep an explicitly selected history episode without recording a feed resume point.
pub(crate) async fn resolve_history_start(
    session: Arc<crate::bootstrap::Session>,
    id: String,
    episode: u32,
) -> AppResult<String> {
    let series = resolve_archive(session.clone(), id).await?;
    let state = session.state.clone();
    runtime::spawn_blocking(move || {
        if !series.episodes.iter().any(|item| item.vid_index == episode) {
            return Err(AppError::NotFound(format!("历史记录中的第 {episode} 集")));
        }
        let id = series.series_id.clone();
        registry::upsert_and_persist(&state, series)?;
        Ok(id)
    })
    .await
    .map_err(|error| AppError::Internal(error.to_string()))?
}

/// Resolve the archive without applying a history starting point. Explicit
/// season relay consumes the same archive and chooses its first real episode.
pub(super) async fn resolve_archive(
    session: Arc<crate::bootstrap::Session>,
    id: String,
) -> AppResult<Series> {
    let state = &session.state;
    let cached = registry::cached(state, &id).await?;
    match cached.filter(|series| !series.episodes.is_empty()) {
        Some(series) => Ok(series),
        None => hongguo_service::series_service::resolve(&id, state).await,
    }
}

pub(crate) fn start_episode(series: &Series, last: Option<u32>) -> AppResult<u32> {
    let playable = series.episodes.iter().filter(|episode| {
        episode.vid_index > 0
            && !episode.vid.trim().is_empty()
            && episode
                .playback
                .is_none_or(|metadata| !metadata.disable_play)
    });
    last.and_then(|index| playable.clone().find(|episode| episode.vid_index == index))
        .or_else(|| playable.min_by_key(|episode| episode.vid_index))
        .map(|episode| episode.vid_index)
        .ok_or_else(|| AppError::NotFound("剧集暂无可播放分集".into()))
}
