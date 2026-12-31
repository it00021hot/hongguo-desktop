//! 播放地址解析：显式文件、本地播放与在线清晰度选择。

use super::{online, position};
use crate::app_state::AppState;
use hongguo_api::params::{ModelPrefetchEntrance, PlayerModelScene};
use hongguo_common::model::{Episode, PlayRequest, PlayResponse, Series};
use hongguo_common::{AppError, AppResult};
use hongguo_store::Store;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlaybackIntent {
    Active(PlaybackOrigin),
    Reload(PlaybackOrigin),
    StageNext(PlaybackOrigin),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlaybackOrigin {
    Feed,
    Player,
}

impl PlaybackOrigin {
    const fn model_scene(self) -> PlayerModelScene {
        match self {
            Self::Feed => PlayerModelScene::Preload,
            Self::Player => PlayerModelScene::Player,
        }
    }
}

/// 显式文件路径优先；`preferOnline` 起播返回在线流及可选档位。
pub async fn resolve_play(
    state: &AppState,
    request: &PlayRequest,
    intent: PlaybackIntent,
) -> AppResult<PlayResponse> {
    let resume_at = position::load(state, &request.series_id, request.vid_index)?;
    if let Some(path) = local_playback_path(state, request) {
        if let Some(response) = prepare_local_response(request, &path, resume_at)? {
            return Ok(response);
        }
    } else if !request.prefer_online {
        return Err(AppError::NotFound(format!(
            "第 {} 集尚未下载",
            request.vid_index
        )));
    }

    crate::cold_start::wait(state).await?;

    let (series, cached_archive) = resolve_episode_archive(state, request).await?;
    let mut episode = playback_episode(&series, request.vid_index)?.clone();
    register_episode_playback(&series);

    super::start_play_strategy_poller(state);

    // 进度事件的 key 用前端认的 `{seriesId}:{vidIndex}` 形态
    let progress_key = format!("{}:{}", request.series_id, request.vid_index);
    let (prefetch_bytes, origin) = match intent {
        PlaybackIntent::Active(origin) | PlaybackIntent::Reload(origin) => {
            super::resolution::remember(
                state,
                &request.series_id,
                request.definition,
                request.reset_definition,
            )?;
            (None, origin)
        }
        PlaybackIntent::StageNext(origin) => {
            let budget = super::prefetch_budget(state).await;
            if origin == PlaybackOrigin::Player && (budget.count == 0 || budget.bytes == 0) {
                return Err(AppError::Media("下一集预取已关闭".into()));
            }
            (Some(budget.bytes), origin)
        }
    };
    let device_generation = state.device_generation();
    let mut archive_is_stale = cached_archive;
    let mut rotated_identity = false;
    let prepared = loop {
        let error = match online::prepare(
            state,
            &episode.vid,
            &progress_key,
            request.definition,
            prefetch_bytes,
            online::ModelRequest {
                staged_content_type: staged_content_type(intent, &episode),
                scene: origin.model_scene(),
                episode_metadata: episode.playback,
                from_video_id: request.from_video_id.as_deref(),
                force_reload: matches!(intent, PlaybackIntent::Reload(_)),
            },
        )
        .await
        {
            Ok(prepared) => break prepared,
            Err(error) => error,
        };
        if archive_is_stale && archive_may_be_stale(&error) {
            archive_is_stale = false;
            log::warn!(
                "[Play] 第 {} 集取流失败（{}），刷新分集档案后重试",
                request.vid_index,
                error
            );
            match refresh_playback_archive(state, &request.series_id).await {
                Ok(refreshed) => {
                    let updated = playback_episode(&refreshed, request.vid_index)?;
                    if updated.vid != episode.vid {
                        log::info!(
                            "[Play] 第 {} 集 VID 已更新 {} -> {}，使用最新档案重试",
                            request.vid_index,
                            episode.vid,
                            updated.vid
                        );
                        episode = updated.clone();
                        register_episode_playback(&refreshed);
                        continue;
                    }
                }
                Err(refresh_error) => {
                    log::warn!("[Play] 刷新分集档案失败: {refresh_error}");
                }
            }
        }
        // Background next-episode prefetch shares this resolver, but its failure
        // must not rotate the identity playing the current episode. The server
        // can transiently miss one staged model; switching identities also
        // invalidates caches and can disturb in-flight progressive fills.
        // Only a foreground start or reload is evidence that playback itself
        // cannot proceed with this identity.
        let foreground = !matches!(intent, PlaybackIntent::StageNext(_));
        if foreground && !rotated_identity && playback_identity_may_be_rejected(&error) {
            rotated_identity = true;
            if crate::device::recover_playback_identity(state, device_generation).await {
                log::info!(
                    "[Play] 第 {} 集已换用新设备身份重试（vid={}）",
                    request.vid_index,
                    episode.vid
                );
                continue;
            }
        }
        return Err(error);
    };
    let direct = crate::capability_service::plays_direct(&prepared.codec);
    Ok(PlayResponse {
        url: prepared.url,
        online: true,
        resume_at,
        definition: prepared.definition,
        automatic_definition: prepared.automatic_definition,
        definitions: prepared.definitions,
        codec: prepared.codec,
        direct,
    })
}

fn playback_episode(series: &Series, vid_index: u32) -> AppResult<&Episode> {
    let episode = series
        .episodes
        .iter()
        .find(|ep| ep.vid_index == vid_index && !ep.vid.trim().is_empty())
        .ok_or_else(|| AppError::NotFound(format!("找不到第 {vid_index} 集的 vid")))?;
    if episode
        .playback
        .is_some_and(|metadata| metadata.disable_play)
    {
        return Err(AppError::Rejected("详情标记该分集不可播放".into()));
    }
    Ok(episode)
}

fn register_episode_playback(series: &Series) {
    for ep in &series.episodes {
        if let Some(metadata) = ep.playback {
            hongguo_api::play_url::register_episode_playback(&ep.vid, metadata);
        }
    }
}

fn staged_content_type(intent: PlaybackIntent, episode: &Episode) -> Option<i64> {
    match intent {
        PlaybackIntent::StageNext(PlaybackOrigin::Player) => Some(
            episode
                .playback
                .and_then(|metadata| metadata.content_type)
                .unwrap_or(1),
        ),
        PlaybackIntent::Active(_)
        | PlaybackIntent::Reload(_)
        | PlaybackIntent::StageNext(PlaybackOrigin::Feed) => None,
    }
}

/// 只有取流本身失败才可能是本地分集映射过期；鉴权、网络和签名错误直接返回。
fn archive_may_be_stale(error: &AppError) -> bool {
    matches!(
        error,
        AppError::EmptyResponse(_)
            | AppError::StreamMiss(_)
            | AppError::Media(_)
            | AppError::ContentTypeUnknown(_)
    )
}

/// 所有取流通道均未给出可播流时，当前匿名设备可能已被官方静默拒绝。
fn playback_identity_may_be_rejected(error: &AppError) -> bool {
    matches!(
        error,
        AppError::EmptyResponse(_) | AppError::StreamMiss(_) | AppError::Media(_)
    )
}

async fn resolve_episode_archive(
    state: &AppState,
    request: &PlayRequest,
) -> AppResult<(Series, bool)> {
    if let Some(series) = state.store.series_by_id(&request.series_id)?
        && series.episodes.iter().any(|ep| {
            ep.vid_index == request.vid_index && !ep.vid.trim().is_empty() && ep.playback.is_some()
        })
    {
        return Ok((series, true));
    }
    let series = refresh_playback_archive(state, &request.series_id).await?;
    Ok((series, false))
}

async fn refresh_playback_archive(state: &AppState, series_id: &str) -> AppResult<Series> {
    let series = crate::series_service::resolve(series_id, state).await?;
    crate::series_service::registry::replace_and_persist(state, series)?;
    state
        .store
        .series_by_id(series_id)?
        .ok_or_else(|| AppError::NotFound(series_id.to_owned()))
}

pub async fn prefetch_homepage_next_model(
    state: &AppState,
    series_id: &str,
    current_index: u32,
    next_index: u32,
) -> AppResult<bool> {
    let Some(series) = crate::series_service::registry::cached(state, series_id).await? else {
        return Ok(false);
    };
    let Some(current) = series
        .episodes
        .iter()
        .find(|ep| ep.vid_index == current_index)
    else {
        return Ok(false);
    };
    let Some(next) = series
        .episodes
        .iter()
        .filter(|ep| ep.vid_index > current_index)
        .min_by_key(|ep| ep.vid_index)
        .filter(|ep| ep.vid_index == next_index && !ep.vid.trim().is_empty())
    else {
        return Ok(false);
    };
    if next.playback.is_some_and(|metadata| metadata.disable_play) {
        return Ok(false);
    }
    let Some(content_type) = hongguo_api::play_url::feed_content_type(&current.vid)
        .or_else(|| current.playback.and_then(|metadata| metadata.content_type))
    else {
        return Ok(false);
    };
    crate::cold_start::wait(state).await?;
    let rules = super::prefetch::policy(state).await.rules;
    if rules.homepage_next_interval.is_none() {
        return Ok(false);
    }
    let policy = super::request_policy_at(state, &rules);
    let cap = crate::device::stream_cap();
    hongguo_api::play_url::fetch_play_scene(
        &[(content_type, next.vid.clone())],
        PlayerModelScene::Preload,
        Some(ModelPrefetchEntrance::HomepageNext),
        cap,
        policy,
        &state.api_env(),
    )
    .await?;
    Ok(hongguo_api::play_url::cached_play(&next.vid, None, cap).is_some())
}

/// An already warmed stream gains foreground priority only when selected.
pub fn activate_staged(
    state: &AppState,
    vid: &str,
    definition: u32,
    series_id: &str,
    episode: u32,
    origin: PlaybackOrigin,
) {
    let cache = hongguo_stream::cache();
    if cache.current() != vid {
        cache.set_current(vid);
        if origin == PlaybackOrigin::Player {
            super::schedule_following_episodes(state, series_id, episode);
        }
    }
    online::resume_fill(state, vid, definition, &format!("{series_id}:{episode}"));
}

/// Reclaim a retained stream for foreground playback. Without its cache entry
/// the caller needs a fresh media lease, not a retry of the old loopback URL.
pub fn resume_retained_stream(
    state: &AppState,
    vid: &str,
    definition: u32,
    series_id: &str,
    episode: u32,
) -> bool {
    let cache = hongguo_stream::cache();
    if !cache.exists(vid, definition) {
        return false;
    }
    if cache.current() != vid {
        cache.set_current(vid);
    }
    online::resume_fill(state, vid, definition, &format!("{series_id}:{episode}"));
    true
}

fn local_playback_path(state: &AppState, request: &PlayRequest) -> Option<String> {
    if !request.file_path.trim().is_empty() {
        return Some(request.file_path.clone());
    }
    if request.prefer_online {
        return None;
    }
    state
        .queue()
        .completed_path(&request.series_id, request.vid_index)
}

fn prepare_local_response(
    request: &PlayRequest,
    path: &str,
    resume_at: f64,
) -> AppResult<Option<PlayResponse>> {
    let result = hongguo_common::media_url::local_play_url(path)
        .ok_or_else(|| AppError::InvalidArgs("文件路径无效".into()))
        .and_then(|url| local_file_response(path, url, resume_at));
    match result {
        Ok(response) => Ok(Some(response)),
        Err(error) if request.file_path.trim().is_empty() => {
            log::info!("[Play] 本地下载不可播放，重新获取在线原流: {error}");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// 本地成品和显式 filePath 都探测编码，以便选中内置软解直播放。
fn local_file_response(path: &str, url: String, resume_at: f64) -> AppResult<PlayResponse> {
    let codec = local_playback_codec(path)?;
    Ok(PlayResponse {
        url,
        online: false,
        resume_at,
        definition: 0,
        automatic_definition: false,
        definitions: Vec::new(),
        codec,
        direct: true,
    })
}

pub fn local_playback_codec(path: &str) -> AppResult<String> {
    let demuxed = hongguo_media::demux::demux_file(std::path::Path::new(path))?;
    let track = demuxed
        .video_track()
        .ok_or_else(|| AppError::Media("本地文件没有视频轨道".into()))?;
    let codec = track.info.codec.clone();
    let direct = crate::capability_service::plays_direct(&codec);
    if !direct {
        return Err(AppError::CodecUnsupported(codec));
    }
    Ok(codec)
}

/// 预取指定分集范围的播放模型。
pub(super) async fn prefetch_episode_models(
    state: &AppState,
    series_id: &str,
    episodes: std::ops::RangeInclusive<u32>,
    origin: PlaybackOrigin,
) {
    let candidates = collect_prefetch_candidates(state, series_id, episodes, origin).await;
    if candidates.is_empty() {
        return;
    }
    let env = state.api_env();
    let scene = origin.model_scene();
    let policy = super::model_request_policy(state).await;
    let entrance = (origin == PlaybackOrigin::Player).then_some(ModelPrefetchEntrance::PlayerNext);
    if let Err(error) = hongguo_api::play_url::fetch_play_scene(
        &candidates,
        scene,
        entrance,
        crate::device::stream_cap(),
        policy,
        &env,
    )
    .await
    {
        log::warn!("[Play] {scene:?} 模型预取失败: {error}");
    }
}

pub(super) async fn collect_prefetch_candidates(
    state: &AppState,
    series_id: &str,
    episodes: std::ops::RangeInclusive<u32>,
    _origin: PlaybackOrigin,
) -> Vec<(i64, String)> {
    let Ok(Some(mut series)) = crate::series_service::registry::cached(state, series_id).await
    else {
        return Vec::new();
    };
    if let Err(error) = crate::cold_start::wait(state).await {
        log::warn!("[Play] 模型预取等待设备身份失败: {error}");
        return Vec::new();
    }
    if series
        .episodes
        .iter()
        .any(|episode| episodes.contains(&episode.vid_index) && episode.playback.is_none())
    {
        match refresh_playback_archive(state, series_id).await {
            Ok(updated) => series = updated,
            Err(error) => log::warn!("[Play] 预取更新分集档案失败: {error}"),
        }
    }
    series
        .episodes
        .into_iter()
        .filter(|ep| episodes.contains(&ep.vid_index))
        .filter_map(|ep| {
            ep.playback
                .filter(|metadata| !metadata.disable_play)
                .map(|metadata| (metadata.content_type.unwrap_or(1), ep.vid))
        })
        .collect()
}

/// 未下载集的 vid 也来自剧集档案。
pub(crate) fn episode_vid(store: &Store, series_id: &str, vid_index: u32) -> Option<String> {
    store
        .series_by_id(series_id)
        .ok()
        .flatten()?
        .episodes
        .iter()
        .find(|e| e.vid_index == vid_index)
        .map(|e| e.vid.clone())
        .filter(|v| !v.trim().is_empty())
}
