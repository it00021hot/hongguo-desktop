//! 播放地址解析：显式文件、本地播放与在线清晰度选择。

use super::{online, position};
use crate::app_state::AppState;
use hongguo_api::params::PlayerModelScene;
use hongguo_common::model::{PlayRequest, PlayResponse};
use hongguo_common::{AppError, AppResult};
use hongguo_store::Store;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlaybackIntent {
    Active(PlaybackOrigin),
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

    // 兜底走在线流。vid 取自**剧集档案的分集表**（解析剧集时写入）——任务表只记下载进度，
    // 没下过的集在那里查不到 vid。档案里查不到就当场解析一次：播放页会同时发「拉分集」
    // 和「起播」两个请求，起播先到是常态，不补一次解析第一下点开必然报「缺少 vid」。
    let known = episode_vid(&state.store, &request.series_id, request.vid_index);
    let vid = match known {
        Some(vid) => vid,
        None => {
            log::info!(
                "[Play] {} 还没解析过，先解析出第 {} 集的 vid",
                request.series_id,
                request.vid_index
            );
            let env = state.api_env();
            let series =
                crate::series_service::resolver::resolve_series(&request.series_id, &env).await?;
            crate::series_service::registry::upsert_and_persist(state, series)?;
            episode_vid(&state.store, &request.series_id, request.vid_index).ok_or_else(|| {
                AppError::NotFound(format!("解析后仍找不到第 {} 集的 vid", request.vid_index))
            })?
        }
    };

    let series = state.store.series_by_id(&request.series_id)?;
    if let Some(series) = series.as_ref().filter(|series| series.content_type != 0) {
        for ep in &series.episodes {
            hongguo_api::play_url::register_content_type(&ep.vid, series.content_type);
        }
    }

    super::start_play_strategy_poller(state);

    // 进度事件的 key 用前端认的 `{seriesId}:{vidIndex}` 形态
    let progress_key = format!("{}:{}", request.series_id, request.vid_index);
    let (prefetch_bytes, origin) = match intent {
        PlaybackIntent::Active(origin) => {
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
            if budget.count == 0 || budget.bytes == 0 {
                return Err(AppError::Media("下一集预取已关闭".into()));
            }
            (Some(budget.bytes), origin)
        }
    };
    let selected_model = series
        .filter(|series| series.content_type != 0)
        .map(|series| (series.content_type, origin.model_scene()));
    match online::prepare(
        state,
        &vid,
        &progress_key,
        request.definition,
        prefetch_bytes,
        selected_model,
    )
    .await
    {
        Ok(prepared) => {
            if matches!(intent, PlaybackIntent::Active(_)) {
                super::schedule_following_episodes(
                    state,
                    &request.series_id,
                    request.vid_index,
                    origin,
                );
            }
            let direct = crate::capability_service::plays_direct(&prepared.codec);
            Ok(PlayResponse {
                url: prepared.url,
                online: true,
                resume_at,
                error: String::new(),
                error_kind: String::new(),
                definition: prepared.definition,
                automatic_definition: prepared.automatic_definition,
                definitions: prepared.definitions,
                codec: prepared.codec,
                direct,
            })
        }
        Err(e) => Ok(PlayResponse {
            url: String::new(),
            online: true,
            resume_at,
            error: e.to_string(),
            error_kind: e.i18n_key().to_owned(),
            definition: 0,
            automatic_definition: false,
            definitions: Vec::new(),
            codec: String::new(),
            direct: false,
        }),
    }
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
        online::resume_fill(state, vid, definition, &format!("{series_id}:{episode}"));
        super::schedule_following_episodes(state, series_id, episode, origin);
    }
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
        error: String::new(),
        error_kind: String::new(),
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
    let store = state.store.clone();
    let id = series_id.to_owned();
    let Ok(Ok(Some(series))) =
        crate::runtime::spawn_blocking(move || store.series_by_id(&id)).await
    else {
        return;
    };
    if series.content_type == 0 {
        return;
    }
    let vids: Vec<_> = series
        .episodes
        .into_iter()
        .filter(|ep| episodes.contains(&ep.vid_index))
        .map(|ep| ep.vid)
        .collect();
    let map = std::collections::BTreeMap::from([(series.content_type.to_string(), vids)]);
    if let Err(error) = crate::cold_start::wait(state).await {
        log::warn!("[Play] 模型预取等待设备身份失败: {error}");
        return;
    }
    let env = state.api_env();
    let scene = origin.model_scene();
    if let Err(error) =
        hongguo_api::play_url::fetch_play_scene(&map, scene, crate::device::stream_cap(), &env)
            .await
    {
        log::warn!("[Play] {scene:?} 模型预取失败: {error}");
    }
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
