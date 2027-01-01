//! 取流地址：平台把每集的可用流放在 `video_model`（**JSON 字符串**）里二次解析，
//! 挑哪一条由 [`super::stream_pick`] 决定；单集与批量统一走官方 APK 的
//! MetaSec v5 签名播放链路。
//! ⚠️ 服务端不发货时返回 **HTTP 200 + 0 字节**——排查「接口没数据」先看字节数，不是状态码。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde_json::Value;
use tokio::sync::watch;

use super::client::{PlaybackResponse, PlaybackServerClock};
use super::params::{
    ModelPrefetchEntrance, ModelRequestPolicy, ModelWaitPolicy, PlayerModelScene,
    SingleModelRequest, SingleModelSource,
};
use super::stream_pick::{Definition, list_definitions, pick_stream_at};
use hongguo_common::model::EpisodePlaybackMetadata;
use hongguo_common::utils::json::check_code;
use hongguo_common::{AppError, AppResult};

static BATCH_CACHE: OnceLock<Mutex<ModelCache>> = OnceLock::new();
const FALLBACK_MODEL_TTL: Duration = Duration::from_secs(600);
const USER_NOT_LOGIN_CODE: i64 = 101_108;

struct ResponseModel {
    value: Value,
    expires_at: Option<SystemTime>,
    clock: Option<PlaybackServerClock>,
}

impl ResponseModel {
    fn is_expired(&self, now: Instant, wall_time: SystemTime) -> bool {
        let Some(deadline) = self.expires_at else {
            return false;
        };
        match self.clock {
            Some(clock) => {
                now.duration_since(clock.received_at)
                    >= deadline
                        .duration_since(clock.at_response)
                        .unwrap_or_default()
            }
            None => wall_time >= deadline,
        }
    }
}

#[derive(Clone)]
struct CachedModel {
    stored_at: Instant,
    model: Arc<ResponseModel>,
}

impl CachedModel {
    fn is_fresh(&self, now: Instant, wall_time: SystemTime) -> bool {
        !self.model.is_expired(now, wall_time)
            && (self.model.expires_at.is_some()
                || now.duration_since(self.stored_at) < FALLBACK_MODEL_TTL)
    }
}

#[derive(Default)]
struct ModelCache {
    epoch: u64,
    models: HashMap<String, CachedModel>,
}

fn batch_cache() -> &'static Mutex<ModelCache> {
    BATCH_CACHE.get_or_init(Mutex::default)
}

fn single_model_flight(vid: &str) -> Arc<tokio::sync::Mutex<()>> {
    type Flights = Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>;
    static FLIGHTS: OnceLock<Flights> = OnceLock::new();
    let mut flights = FLIGHTS.get_or_init(Mutex::default).lock();
    flights.retain(|_, flight| flight.strong_count() > 0);
    if let Some(flight) = flights.get(vid).and_then(Weak::upgrade) {
        return flight;
    }

    let flight = Arc::new(tokio::sync::Mutex::new(()));
    flights.insert(vid.to_owned(), Arc::downgrade(&flight));
    flight
}

struct PendingModelClaim {
    entrance: Option<ModelPrefetchEntrance>,
    completed: watch::Receiver<()>,
}

fn pending_model_prefetches() -> &'static Mutex<HashMap<String, PendingModelClaim>> {
    static PENDING: OnceLock<Mutex<HashMap<String, PendingModelClaim>>> = OnceLock::new();
    PENDING.get_or_init(Mutex::default)
}

struct PendingModelPrefetch {
    vids: Vec<String>,
    completed: watch::Sender<()>,
}

impl PendingModelPrefetch {
    fn begin(
        episodes: &mut Vec<(i64, String)>,
        entrance: Option<ModelPrefetchEntrance>,
    ) -> Option<Self> {
        let (completed, updates) = watch::channel(());
        let mut pending = pending_model_prefetches().lock();
        episodes.retain(|(_, vid)| {
            if pending.contains_key(vid) || has_play_cached(vid) {
                return false;
            }
            pending.insert(
                vid.clone(),
                PendingModelClaim {
                    entrance,
                    completed: updates.clone(),
                },
            );
            true
        });
        (!episodes.is_empty()).then(|| Self {
            vids: episodes.iter().map(|(_, vid)| vid.clone()).collect(),
            completed,
        })
    }
}

impl Drop for PendingModelPrefetch {
    fn drop(&mut self) {
        let mut pending = pending_model_prefetches().lock();
        for vid in &self.vids {
            pending.remove(vid);
        }
        drop(pending);
        self.completed.send_replace(());
    }
}

fn pending_model_prefetch(vid: &str, policy: ModelWaitPolicy) -> Option<watch::Receiver<()>> {
    let pending = pending_model_prefetches().lock();
    let claim = pending.get(vid)?;
    let enabled = match claim.entrance {
        Some(ModelPrefetchEntrance::HomepageNext) => policy.homepage_next,
        Some(ModelPrefetchEntrance::PlayerNext) => policy.player_next,
        None => false,
    };
    enabled.then(|| claim.completed.clone())
}

fn cached_model(vid: &str) -> Option<CachedModel> {
    batch_cache().lock().fresh_model(vid)
}

fn select_prefetched_after_empty(
    response: &PlaybackResponse,
    cache: &Mutex<ModelCache>,
    request_epoch: u64,
    request: SingleModelRequest<'_>,
    vid: &str,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
) -> Option<PlayInfo> {
    if request.force_reload || !response.bytes.is_empty() {
        return None;
    }
    let prefetched = {
        let mut cache = cache.lock();
        if cache.epoch != request_epoch {
            return None;
        }
        cache.fresh_model(vid)?
    };
    select_play(&prefetched.model.value, definition, cap)
}

pub fn cached_play(
    vid: &str,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
) -> Option<PlayInfo> {
    select_play(&cached_model(vid)?.model.value, definition, cap)
}

/// 已取到的这一集有流、但没有一条内置解码器能解时，返回服务端实际给的编码（供报错）。
pub fn refused_codecs(vid: &str, cap: super::stream_pick::DecoderCapability) -> Option<String> {
    super::stream_pick::refused_codecs(&cached_model(vid)?.model.value, cap)
}

pub fn playback_candidates(
    vid: &str,
    cap: super::stream_pick::DecoderCapability,
) -> Option<(Instant, Vec<crate::resolution_policy::Candidate>)> {
    let cached = cached_model(vid)?;
    let model = &cached.model.value;
    let available = list_definitions(model, cap);
    let candidates = super::stream_pick::video_candidates(model, cap)
        .into_iter()
        .filter_map(|stream| {
            let score = stream.score();
            if !available.iter().any(|value| value.value == score.def_num) {
                return None;
            }
            Some(crate::resolution_policy::Candidate {
                definition: score.def_num,
                bitrate: score.bitrate,
                file_hash: stream.file_hash().map(str::to_owned),
            })
        })
        .collect();
    Some((cached.stored_at, candidates))
}

/// 这一集的流是否已经取到、还在有效期内。切集前用来决定要不要再打一次批量。
fn has_play_cached(vid: &str) -> bool {
    cached_model(vid).is_some()
}

impl ModelCache {
    fn fresh_model(&mut self, vid: &str) -> Option<CachedModel> {
        let entry = self.models.get(vid)?;
        if !entry.is_fresh(Instant::now(), SystemTime::now()) {
            self.models.remove(vid);
            return None;
        }
        Some(entry.clone())
    }

    fn store_models(
        &mut self,
        request_epoch: u64,
        models: impl IntoIterator<Item = (String, ResponseModel)>,
        preserve_after: Option<Instant>,
    ) -> Option<usize> {
        if self.epoch != request_epoch {
            return None;
        }
        let stored_at = Instant::now();
        let wall_time = SystemTime::now();
        self.models
            .retain(|_, entry| entry.is_fresh(stored_at, wall_time));
        let mut hits = 0;
        for (vid, model) in models {
            if model.is_expired(stored_at, wall_time) {
                continue;
            }
            if preserve_after.is_some_and(|started_at| {
                self.models
                    .get(&vid)
                    .is_some_and(|cached| cached.stored_at >= started_at)
            }) {
                continue;
            }
            self.models.insert(
                vid,
                CachedModel {
                    stored_at,
                    model: Arc::new(model),
                },
            );
            hits += 1;
        }
        Some(hits)
    }

    fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.models.clear();
    }
}

/// 清空批量取流暂存（设备换档后调用：旧设备预取的 PlayInfo 不能给新身份复用）。
pub fn clear_batch_cache() {
    batch_cache().lock().clear();
}

/// 失效单集的取流缓存（CDN 返回 403/失效或显式重试时清掉，避免继续复用同一条坏链）。
pub fn invalidate_model(vid: &str) {
    let vid = vid.trim();
    if !vid.is_empty() {
        batch_cache().lock().models.remove(vid);
    }
}

#[derive(Clone, Copy, Default)]
struct PlaybackMetadata {
    feed_type: Option<i64>,
    episode: Option<EpisodePlaybackMetadata>,
}

fn playback_metadata() -> &'static Mutex<HashMap<String, PlaybackMetadata>> {
    static METADATA: OnceLock<Mutex<HashMap<String, PlaybackMetadata>>> = OnceLock::new();
    METADATA.get_or_init(Mutex::default)
}

pub fn register_content_type(vid: &str, content_type: i64) {
    if vid.is_empty() || content_type == 0 {
        return;
    }
    playback_metadata()
        .lock()
        .entry(vid.to_owned())
        .or_default()
        .feed_type = Some(content_type);
}

pub fn register_episode_playback(vid: &str, playback: EpisodePlaybackMetadata) {
    if !vid.is_empty() {
        playback_metadata()
            .lock()
            .entry(vid.to_owned())
            .or_default()
            .episode = Some(playback);
    }
}

pub fn feed_content_type(vid: &str) -> Option<i64> {
    playback_metadata().lock().get(vid)?.feed_type
}

/// 一集的取流结果。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayInfo {
    /// 视频直链
    pub url: String,
    pub file_hash: Option<String>,
    /// 是否为 CENC 加密流
    pub encrypted: bool,
    /// 加密密钥材料（`spade_a` 原始值，派生在 worker 里做）
    pub key_material: Vec<u8>,
    /// 编码器标识
    pub codec: String,
    /// 实际选中的档位
    pub definition: u32,
    /// 本集提供的全部档位，供前端渲染切换菜单
    pub definitions: Vec<Definition>,
    pub segment_base: Option<super::stream_pick::SegmentBase>,
}

/// 取一集的播放地址：批量暂存命中直接用；`definition` 缺档自动回退最高档（[`pick_stream_at`]）；
/// `cap` 决定选流模式（在线传本机探测结论，转码/下载传 `Full`）。content_type 未注册报 [`AppError::ContentTypeUnknown`]。
pub async fn fetch_play_url(
    vid: &str,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
    request: SingleModelRequest<'_>,
    env: &super::client::ApiEnv,
) -> AppResult<PlayInfo> {
    let metadata = single_model_metadata(vid, request)?;
    if !request.force_reload
        && let Some(play) = cached_play(vid, definition, cap)
    {
        log::info!(
            "[PlayUrl] {vid} 命中已取到的流（定义 {}，编码 {}）",
            play.definition,
            if play.codec.is_empty() {
                "未标"
            } else {
                &play.codec
            }
        );
        return Ok(play);
    }
    if !request.force_reload
        && let Some(timeout) = request.policy.model_wait.timeout
        && let Some(mut completion) = pending_model_prefetch(vid, request.policy.model_wait)
    {
        let _ = tokio::time::timeout(timeout, completion.changed()).await;
    }

    let _flight = single_model_flight(vid).lock_owned().await;
    if request.force_reload {
        invalidate_model(vid);
    } else if let Some(play) = cached_play(vid, definition, cap) {
        return Ok(play);
    }

    let (ct, platform) = metadata.ok_or_else(|| {
        AppError::ContentTypeUnknown(format!(
            "vid={vid} 的条目类型未注册（先拉分集档案后再取流）"
        ))
    })?;
    let request_epoch = batch_cache().lock().epoch;
    log::debug!(
        "[PlayUrl] 单集参数 vid={vid} contentType={ct} videoPlatform={platform} source={} grouped={} allDefinitions={} mp4Align={} forceReload={} coldStartDns={} hasFromVideoId={}",
        request.source as i64,
        request.policy.grouped_ids,
        request.policy.request_all_definition,
        request.policy.request_mp4_align,
        request.force_reload,
        request.policy.cold_start_dns,
        request.from_video_id.is_some_and(|id| !id.is_empty()),
    );
    let payload = serde_json::to_vec(&crate::params::single_model_payload(
        vid, ct, platform, request,
    ))
    .map_err(|error| AppError::Media(error.to_string()))?;
    let request_body = String::from_utf8_lossy(&payload).into_owned();
    let response = crate::client::api_call_playback_response(
        crate::client::SINFONLINEA_API_ORIGIN,
        crate::params::SINGLE_MODEL_PATH,
        payload,
        env,
    )
    .await?;
    if let Some(play) = select_prefetched_after_empty(
        &response,
        batch_cache(),
        request_epoch,
        request,
        vid,
        definition,
        cap,
    ) {
        log::debug!("[PlayUrl] 单集空响应期间已取得同集预取模型 vid={vid}");
        return Ok(play);
    }
    let (model, play) = match select_single_response(&response, vid, ct, definition, cap) {
        Ok(selection) => selection,
        Err(error) => {
            if matches!(error, AppError::EmptyResponse(_)) {
                log::warn!("[PlayUrl] 单集空响应请求体 vid={vid} {request_body}");
                if let Some(play) =
                    fallback_unscoped_batch(vid, ct, definition, cap, env, request_epoch).await
                {
                    log::info!(
                        "[PlayUrl] {vid} 单集空响应，无场景批量通道命中（ct={ct}，定义 {}）",
                        play.definition
                    );
                    return Ok(play);
                }
            }
            return Err(error);
        }
    };
    let Some(stored) =
        batch_cache()
            .lock()
            .store_models(request_epoch, [(vid.to_string(), model)], None)
    else {
        return Err(AppError::StreamMiss(format!(
            "取流期间缓存已重置 vid={vid}"
        )));
    };
    if stored == 0 {
        return Err(expired_model_error(vid, ct));
    }
    log::info!(
        "[PlayUrl] {vid} v5 单集取流命中（ct={ct}，定义 {}）",
        play.definition
    );
    Ok(play)
}

/// 单集端点空响应后的兜底：无场景批量端点（`multi_video_model/v1/`，`video_id` 逗号串）。
///
/// 实测（新注册匿名设备，30s 间隔）：单集与 scoped 批量在注册后约 600s 起全部返回
/// HTTP 200 + 0 字节，而无场景批量在 1117s 仍稳定发货（`stored=1`）。匿名配额判定
/// 按请求通道/形态区分，这条通道是官方播放链路里未被 scoped 路由覆盖的旧通道。
async fn fallback_unscoped_batch(
    vid: &str,
    content_type: i64,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
    env: &super::client::ApiEnv,
    request_epoch: u64,
) -> Option<PlayInfo> {
    // 请求体与实测成功的形态一字不差：默认策略（无场景、无分组、video_id 逗号串，
    // 不携带 AB 下发的 cold_start_dns / need_mp4_align）。
    let policy = ModelRequestPolicy::default();
    let (path, payload) = crate::params::player_model_request(
        &[(content_type, vid.to_string())],
        PlayerModelScene::Player,
        policy,
    );
    let payload = serde_json::to_vec(&payload).ok()?;
    let response = crate::client::api_call_playback_response(
        crate::client::SINFONLINEA_API_ORIGIN,
        path,
        payload,
        env,
    )
    .await
    .ok()?;
    let value = parse_model_response(&response.bytes).ok()??;
    let models = batch_models(Some(&value), &[vid.to_string()], cap, response.clock);
    let model = models.into_iter().find(|(id, _)| id == vid)?.1;
    let play = select_play(&model.value, definition, cap)?;
    let stored =
        batch_cache()
            .lock()
            .store_models(request_epoch, [(vid.to_string(), model)], None)?;
    if stored == 0 {
        return None;
    }
    Some(play)
}

fn single_model_metadata(
    vid: &str,
    request: SingleModelRequest<'_>,
) -> AppResult<Option<(i64, i64)>> {
    let registered = playback_metadata()
        .lock()
        .get(vid)
        .copied()
        .unwrap_or_default();
    let episode = request.episode_metadata.or(registered.episode);
    if episode.is_some_and(|metadata| metadata.disable_play) {
        return Err(AppError::Rejected("详情标记该分集不可播放".into()));
    }
    if episode.is_none() && registered.feed_type.is_none() {
        return Ok(None);
    }
    let child_type = episode.and_then(|metadata| metadata.content_type);
    let content_type = match request.source {
        SingleModelSource::Feed => registered.feed_type.or(child_type),
        SingleModelSource::Player if episode.is_none() => registered.feed_type,
        SingleModelSource::Player => child_type,
    };
    let platform = episode.and_then(|metadata| metadata.video_platform);
    Ok(Some((content_type.unwrap_or(1), platform.unwrap_or(3))))
}

/// 取流端点的错误信封是 **base 族**（`Code` 大写 + `BaseResp`），不是 reading 系
/// 的小写 `code`——语义是「服务端对这个设备/请求不发货」，归 [`AppError::StreamMiss`]。
fn check_model_code(value: &Value) -> AppResult<()> {
    let code = value.get("Code").and_then(Value::as_i64).unwrap_or(0);
    if code == 0 {
        return Ok(());
    }
    let msg = value
        .pointer("/BaseResp/StatusMessage")
        .and_then(Value::as_str)
        .or_else(|| value.get("Message").and_then(Value::as_str))
        .unwrap_or("未知错误");
    Err(AppError::StreamMiss(format!("取流接口返回 {code}: {msg}")))
}

fn parse_model_response(bytes: &[u8]) -> AppResult<Option<Value>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| AppError::Media(format!("解析取流响应失败: {e}")))?;
    if value.get("code").and_then(Value::as_i64) == Some(USER_NOT_LOGIN_CODE) {
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("USER_NOT_LOGIN");
        return Err(AppError::Auth(format!(
            "取流接口返回 {USER_NOT_LOGIN_CODE}: {message}"
        )));
    }
    check_code(&value)?;
    check_model_code(&value)?;
    Ok(Some(value))
}

fn select_single_response(
    response: &PlaybackResponse,
    vid: &str,
    content_type: i64,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
) -> AppResult<(ResponseModel, PlayInfo)> {
    let value = parse_model_response(&response.bytes)?.ok_or_else(|| {
        AppError::EmptyResponse(format!(
            "取流空响应 vid={vid}（ct={content_type}，{}B）",
            response.bytes.len()
        ))
    })?;
    let mut refused = None;
    if let Some(model) = parse_video_model(&value, vid, response.clock)? {
        if model.is_expired(Instant::now(), SystemTime::now()) {
            return Err(expired_model_error(vid, content_type));
        }
        if let Some(play) = select_play(&model.value, definition, cap) {
            return Ok((model, play));
        }
        refused = super::stream_pick::refused_codecs(&model.value, cap);
    }
    log::info!(
        "[PlayUrl] v5 单集响应无可播流 vid={vid} {}",
        stream_brief(&value)
    );
    // 服务端发了货、只是没有内置解码器能解的编码：这不是「没取到」，重试和换设备都没用。
    if let Some(offered) = refused {
        return Err(AppError::CodecUnsupported(format!(
            "vid={vid} 只提供 {offered}"
        )));
    }
    Err(AppError::StreamMiss(format!(
        "取流未命中 vid={vid}（ct={content_type}）"
    )))
}

fn expired_model_error(vid: &str, content_type: i64) -> AppError {
    AppError::StreamMiss(format!("取流模型已过期 vid={vid}（ct={content_type}）"))
}

/// 挑流失败时记下各档编码，方便对上 `VideoInfo.extractFields` 的 `codec_type`。
fn stream_brief(value: &Value) -> String {
    let Some(model) = value
        .pointer("/data/video_model")
        .and_then(Value::as_str)
        .or_else(|| {
            value.get("data").and_then(Value::as_object).and_then(|o| {
                o.values()
                    .find_map(|v| v.get("video_model").and_then(Value::as_str))
            })
        })
    else {
        return "无 video_model".to_string();
    };
    let Ok(inner) = serde_json::from_str::<Value>(model) else {
        return "video_model 不是 JSON".to_string();
    };
    let Some(list) = inner.get("video_list").and_then(Value::as_array) else {
        return format!("video_list 不是数组 version={:?}", inner.get("version"));
    };
    let brief: Vec<String> = list
        .iter()
        .take(8)
        .map(|item| {
            let meta = item.get("video_meta");
            let def = meta
                .and_then(|m| m.get("definition"))
                .and_then(Value::as_str)
                .unwrap_or("?");
            let codec = meta
                .and_then(|m| m.get("codec_type"))
                .and_then(Value::as_str)
                .unwrap_or("?");
            format!("{def}/{codec}")
        })
        .collect();
    format!("version={:?} {}", inner.get("version"), brief.join(","))
}

fn parse_video_model(
    value: &Value,
    vid: &str,
    clock: Option<PlaybackServerClock>,
) -> AppResult<Option<ResponseModel>> {
    if let Some(data) = value.get("data") {
        for entry in [data.get(vid), Some(data)].into_iter().flatten() {
            if let Some(model) = parse_model_entry(entry, clock)? {
                return Ok(Some(model));
            }
        }
    }
    log::info!("[PlayUrl] data 里没有 video_model vid={vid}");
    Ok(None)
}

fn parse_model_entry(
    entry: &Value,
    clock: Option<PlaybackServerClock>,
) -> AppResult<Option<ResponseModel>> {
    let Some(model) = entry.get("video_model").and_then(Value::as_str) else {
        return Ok(None);
    };
    let value = serde_json::from_str(model)
        .map_err(|e| AppError::Media(format!("video_model 解析失败: {e}")))?;
    let expires_at = entry
        .get("expire_time")
        .and_then(Value::as_u64)
        .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds)));
    Ok(Some(ResponseModel {
        value,
        expires_at,
        clock,
    }))
}

fn select_play(
    model: &Value,
    definition: Option<u32>,
    cap: super::stream_pick::DecoderCapability,
) -> Option<PlayInfo> {
    let definitions = list_definitions(model, cap);
    let Some(stream) = pick_stream_at(model, definition, cap) else {
        let (definition, segment_base, codec) =
            super::stream_pick::pick_segment_base(model, definition, cap)?;
        return Some(PlayInfo {
            definition,
            definitions,
            codec,
            segment_base: Some(segment_base),
            ..Default::default()
        });
    };
    Some(PlayInfo {
        url: stream.url,
        file_hash: stream.file_hash,
        encrypted: !stream.spade.is_empty(),
        key_material: stream.spade.into_bytes(),
        codec: stream.codec.unwrap_or_default(),
        definition: stream.definition,
        definitions,
        segment_base: None,
    })
}

/// 按 v5 播放场景批量取流，复用当前档案下仍有效的模型。
pub async fn fetch_play_scene(
    episodes: &[(i64, String)],
    scene: PlayerModelScene,
    entrance: Option<ModelPrefetchEntrance>,
    cap: super::stream_pick::DecoderCapability,
    policy: ModelRequestPolicy,
    env: &super::client::ApiEnv,
) -> AppResult<usize> {
    let requested_at = Instant::now();
    let mut pending: Vec<_> = episodes
        .iter()
        .filter(|(_, vid)| !vid.is_empty())
        .cloned()
        .collect();
    let Some(_prefetch) = PendingModelPrefetch::begin(&mut pending, entrance) else {
        return Ok(0);
    };
    let request_epoch = batch_cache().lock().epoch;
    let vids: Vec<_> = pending.iter().map(|(_, vid)| vid.clone()).collect();
    let (path, payload) = crate::params::player_model_request(&pending, scene, policy);
    let payload =
        serde_json::to_vec(&payload).map_err(|error| AppError::Media(error.to_string()))?;
    let response = crate::client::api_call_playback_response(
        crate::client::SINFONLINEA_API_ORIGIN,
        path,
        payload,
        env,
    )
    .await?;
    let value = parse_model_response(&response.bytes)?;
    let models = batch_models(value.as_ref(), &vids, cap, response.clock);
    let matched_vids = log::log_enabled!(log::Level::Debug).then(|| {
        vids.iter()
            .filter(|vid| models.contains_key(*vid))
            .cloned()
            .collect::<Vec<_>>()
    });
    let stored = batch_cache()
        .lock()
        .store_models(request_epoch, models, Some(requested_at))
        .unwrap_or_default();
    if let Some(matched_vids) = matched_vids {
        log::debug!(
            "[PlayUrl] 批量模型 scene={scene:?} entrance={entrance:?} requested={vids:?} matched={matched_vids:?} stored={stored}"
        );
    }
    if stored == 0 && (policy.scoped_batch || policy.grouped_ids) {
        // 匿名配额在 scoped/分组通道上耗尽后（约 600s 起整批 200+0），无场景批量通道仍发货。
        let (path, payload) =
            crate::params::player_model_request(&pending, scene, ModelRequestPolicy::default());
        let payload =
            serde_json::to_vec(&payload).map_err(|error| AppError::Media(error.to_string()))?;
        let response = crate::client::api_call_playback_response(
            crate::client::SINFONLINEA_API_ORIGIN,
            path,
            payload,
            env,
        )
        .await?;
        let value = parse_model_response(&response.bytes)?;
        let models = batch_models(value.as_ref(), &vids, cap, response.clock);
        let fallback_stored = batch_cache()
            .lock()
            .store_models(request_epoch, models, None)
            .unwrap_or_default();
        if fallback_stored > 0 {
            log::info!("[PlayUrl] scoped 批量无货，无场景批量通道命中 stored={fallback_stored}");
        }
        return Ok(fallback_stored);
    }
    Ok(stored)
}

fn batch_models(
    value: Option<&Value>,
    vids: &[String],
    cap: super::stream_pick::DecoderCapability,
    clock: Option<PlaybackServerClock>,
) -> HashMap<String, ResponseModel> {
    let Some(data) = value.and_then(|value| value.get("data")) else {
        return HashMap::new();
    };
    let now = Instant::now();
    let wall_time = SystemTime::now();
    vids.iter()
        .filter_map(|vid| {
            let entry = data.get(vid)?;
            match parse_model_entry(entry, clock) {
                Ok(Some(model))
                    if !model.is_expired(now, wall_time)
                        && select_play(&model.value, None, cap).is_some() =>
                {
                    Some((vid.clone(), model))
                }
                Ok(_) => None,
                Err(e) => {
                    log::warn!("[PlayUrl] 批量条目 {vid} 解析失败，跳过: {e}");
                    None
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        CachedModel, FALLBACK_MODEL_TTL, ModelCache, PendingModelPrefetch, ResponseModel,
        batch_models, parse_video_model, pending_model_prefetch, register_episode_playback,
        select_prefetched_after_empty, select_single_response, single_model_metadata,
    };
    use crate::client::{PlaybackResponse, PlaybackServerClock};
    use crate::params::{ModelPrefetchEntrance, ModelWaitPolicy, SingleModelRequest};
    use crate::stream_pick::DecoderCapability;
    use hongguo_common::{AppError, model::EpisodePlaybackMetadata};
    use parking_lot::Mutex;
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant, UNIX_EPOCH};

    #[test]
    fn foreground_request_prefers_the_chosen_archive_after_another_load_updates_the_registry() {
        let vid = "selected-episode-metadata-fixture";
        let selected = EpisodePlaybackMetadata {
            content_type: Some(1004),
            video_platform: Some(3),
            disable_play: false,
        };
        register_episode_playback(
            vid,
            EpisodePlaybackMetadata {
                content_type: Some(1),
                video_platform: Some(1024),
                disable_play: false,
            },
        );
        let foreground = SingleModelRequest {
            episode_metadata: Some(selected),
            ..SingleModelRequest::default()
        };
        assert_eq!(
            single_model_metadata(vid, foreground).unwrap(),
            Some((1004, 3))
        );
        assert_eq!(
            single_model_metadata(vid, SingleModelRequest::default()).unwrap(),
            Some((1, 1024))
        );
        let disabled = SingleModelRequest {
            episode_metadata: Some(EpisodePlaybackMetadata {
                disable_play: true,
                ..selected
            }),
            ..foreground
        };
        assert!(matches!(
            single_model_metadata(vid, disabled),
            Err(AppError::Rejected(_))
        ));
    }

    #[test]
    fn model_expiry_belongs_to_the_selected_response_entry() {
        let response = json!({
            "data": {
                "video_model": "{}",
                "expire_time": 0,
                "episode": { "video_model": "{}", "expire_time": 20 },
                "legacy": { "video_model": "{}" }
            }
        });
        let named = parse_video_model(&response, "episode", None)
            .unwrap()
            .unwrap();
        let direct = parse_video_model(&response, "other", None)
            .unwrap()
            .unwrap();
        let missing = parse_video_model(&response, "legacy", None)
            .unwrap()
            .unwrap();
        assert_eq!(named.expires_at, Some(UNIX_EPOCH + Duration::from_secs(20)));
        assert_eq!(direct.expires_at, Some(UNIX_EPOCH));
        assert_eq!(missing.expires_at, None);
    }

    #[test]
    fn model_cache_expires_at_the_server_deadline_or_legacy_ttl() {
        let stored_at = Instant::now();
        let wall_time = UNIX_EPOCH + Duration::from_secs(10_000);
        let deadline = wall_time + FALLBACK_MODEL_TTL * 2;
        let entry = |expires_at| CachedModel {
            stored_at,
            model: Arc::new(ResponseModel {
                value: json!({}),
                expires_at,
                clock: None,
            }),
        };
        let server = entry(Some(deadline));
        let fallback = entry(None);
        let after_legacy_ttl = stored_at + FALLBACK_MODEL_TTL;
        assert!(server.is_fresh(after_legacy_ttl, wall_time + FALLBACK_MODEL_TTL));
        assert!(!server.is_fresh(after_legacy_ttl, deadline));
        assert!(fallback.is_fresh(stored_at, wall_time));
        assert!(!fallback.is_fresh(after_legacy_ttl, wall_time + FALLBACK_MODEL_TTL));
    }

    #[test]
    fn expired_model_is_not_a_direct_result_or_batch_hit() {
        let model = json!({ "video_list": [{
            "main_url": "https://example.invalid/episode",
            "video_meta": { "codec_type": "h265", "definition": "720p" }
        }] })
        .to_string();
        let response = json!({ "data": {
            "expired": { "video_model": model, "expire_time": 0 },
            "legacy": { "video_model": model }
        } });
        let playback_response = PlaybackResponse {
            bytes: serde_json::to_vec(&response).unwrap(),
            clock: None,
        };
        let cap = DecoderCapability::full();

        assert!(matches!(
            select_single_response(&playback_response, "expired", 1, None, cap),
            Err(AppError::StreamMiss(_))
        ));
        let batch = batch_models(
            Some(&response),
            &["expired".into(), "legacy".into()],
            cap,
            None,
        );
        assert_eq!(batch.len(), 1);
        assert!(batch.contains_key("legacy"));
    }

    #[test]
    fn batch_caches_only_the_model_keyed_by_the_requested_vid() {
        let model = json!({ "video_list": [{
            "main_url": "https://example.invalid/episode",
            "video_meta": { "codec_type": "h265", "definition": "720p" }
        }] })
        .to_string();
        let response = json!({ "data": {
            "video_model": model,
            "included": { "video_model": model },
            "unrequested": { "video_model": model }
        } });
        let cap = DecoderCapability::full();
        let batch = batch_models(
            Some(&response),
            &["missing".into(), "included".into()],
            cap,
            None,
        );
        assert_eq!(batch.len(), 1);
        assert!(batch.contains_key("included"));

        let direct = PlaybackResponse {
            bytes: serde_json::to_vec(&json!({ "data": { "video_model": model } })).unwrap(),
            clock: None,
        };
        assert!(select_single_response(&direct, "included", 1, None, cap).is_ok());
    }

    #[test]
    fn empty_foreground_response_uses_only_a_matching_model_in_its_cache_epoch() {
        let vid = "foreground-episode";
        let url = "https://example.invalid/episode";
        let model = || ResponseModel {
            value: json!({ "video_list": [{
                "main_url": url,
                "video_meta": { "codec_type": "h265", "definition": "720p" }
            }] }),
            expires_at: None,
            clock: None,
        };
        let cache = Mutex::new(ModelCache::default());
        let request_epoch = cache.lock().epoch;
        let empty = PlaybackResponse {
            bytes: Vec::new(),
            clock: None,
        };
        let regular = SingleModelRequest::default();
        let try_reuse = |response, request, vid| {
            select_prefetched_after_empty(
                response,
                &cache,
                request_epoch,
                request,
                vid,
                None,
                DecoderCapability::full(),
            )
        };

        assert!(try_reuse(&empty, regular, vid).is_none());
        assert_eq!(
            cache
                .lock()
                .store_models(request_epoch, [(vid.to_owned(), model())], None),
            Some(1)
        );
        assert_eq!(try_reuse(&empty, regular, vid).unwrap().url, url);
        assert!(try_reuse(&empty, regular, "different-episode").is_none());
        let forced = SingleModelRequest {
            force_reload: true,
            ..regular
        };
        assert!(try_reuse(&empty, forced, vid).is_none());
        let error_response = PlaybackResponse {
            bytes: br#"{"code":101108}"#.to_vec(),
            clock: None,
        };
        assert!(try_reuse(&error_response, regular, vid).is_none());

        {
            let mut cache = cache.lock();
            cache.clear();
            let new_epoch = cache.epoch;
            cache.store_models(new_epoch, [(vid.to_owned(), model())], None);
        }
        assert!(try_reuse(&empty, regular, vid).is_none());
    }

    #[test]
    fn playback_uses_elapsed_server_time_for_direct_and_batch_models() {
        let ttl = Duration::from_secs(60);
        let date = Duration::from_secs(30);
        let clock = PlaybackServerClock {
            at_response: UNIX_EPOCH + date,
            received_at: Instant::now(),
        };
        let model = json!({ "video_list": [{
            "main_url": "https://example.invalid/episode",
            "video_meta": { "codec_type": "h265", "definition": "720p" }
        }] })
        .to_string();
        let response = json!({ "data": {
            "expired": { "video_model": model, "expire_time": date.as_secs() },
            "fresh": { "video_model": model, "expire_time": (date + ttl).as_secs() }
        } });
        let playback_response = PlaybackResponse {
            bytes: serde_json::to_vec(&response).unwrap(),
            clock: Some(clock),
        };
        let cap = DecoderCapability::full();

        let (direct, _) =
            select_single_response(&playback_response, "fresh", 1, None, cap).unwrap();
        let batch = batch_models(
            Some(&response),
            &["expired".into(), "fresh".into()],
            cap,
            Some(clock),
        );
        assert_eq!(batch.len(), 1);
        assert!(batch.contains_key("fresh"));
        assert!(!direct.is_expired(clock.received_at, clock.at_response + ttl * 2));
        assert!(direct.is_expired(clock.received_at + ttl, UNIX_EPOCH));
    }

    #[tokio::test]
    async fn pending_prefetch_releases_and_notifies_only_its_claimed_episodes() {
        let wait_policy = ModelWaitPolicy {
            homepage_next: true,
            player_next: true,
            ..ModelWaitPolicy::default()
        };
        let first_vid = "pending-first";
        let next_vid = "pending-next";
        let mut first_episodes = vec![(1, first_vid.to_owned())];
        let first = PendingModelPrefetch::begin(
            &mut first_episodes,
            Some(ModelPrefetchEntrance::HomepageNext),
        )
        .unwrap();
        assert!(pending_model_prefetch(next_vid, wait_policy).is_none());

        let mut next_episodes = vec![(1, first_vid.to_owned()), (1, next_vid.to_owned())];
        let next = PendingModelPrefetch::begin(
            &mut next_episodes,
            Some(ModelPrefetchEntrance::PlayerNext),
        )
        .unwrap();
        assert_eq!(next_episodes, [(1, next_vid.to_owned())]);
        let mut first_completion = pending_model_prefetch(first_vid, wait_policy).unwrap();
        let mut next_completion = pending_model_prefetch(next_vid, wait_policy).unwrap();

        drop(first);
        assert!(first_completion.changed().await.is_ok());
        assert!(pending_model_prefetch(first_vid, wait_policy).is_none());
        assert!(!next_completion.has_changed().unwrap());

        drop(next);
        assert!(next_completion.changed().await.is_ok());
        assert!(pending_model_prefetch(next_vid, wait_policy).is_none());
    }

    #[test]
    fn prefetch_without_waiting_still_excludes_overlapping_vids() {
        let vid = "pending-without-wait";
        let homepage_only = ModelWaitPolicy {
            homepage_next: true,
            ..ModelWaitPolicy::default()
        };
        let player_only = ModelWaitPolicy {
            player_next: true,
            ..ModelWaitPolicy::default()
        };
        let mut episodes = vec![(1, vid.to_owned())];
        let first =
            PendingModelPrefetch::begin(&mut episodes, Some(ModelPrefetchEntrance::PlayerNext))
                .unwrap();
        assert!(pending_model_prefetch(vid, homepage_only).is_none());
        assert!(pending_model_prefetch(vid, player_only).is_some());

        let mut overlap = episodes.clone();
        assert!(
            PendingModelPrefetch::begin(&mut overlap, Some(ModelPrefetchEntrance::HomepageNext))
                .is_none()
        );
        assert!(overlap.is_empty());

        drop(first);
        let second = PendingModelPrefetch::begin(&mut episodes, None).unwrap();
        assert!(pending_model_prefetch(vid, player_only).is_none());
        drop(second);
    }

    #[test]
    fn an_older_batch_does_not_replace_a_newer_cached_model() {
        let vid = "prefetch-before-reload";
        let mut cache = ModelCache::default();
        let requested_at = Instant::now();
        let response = |value| ResponseModel {
            value,
            expires_at: None,
            clock: None,
        };

        assert_eq!(
            cache.store_models(
                cache.epoch,
                [(vid.to_owned(), response(json!("direct")))],
                None
            ),
            Some(1),
        );
        assert_eq!(
            cache.store_models(
                cache.epoch,
                [(vid.to_owned(), response(json!("batch")))],
                Some(requested_at),
            ),
            Some(0),
        );
        assert_eq!(cache.models.get(vid).unwrap().model.value, "direct");
    }

    #[test]
    fn model_requests_started_before_clear_cannot_refill_the_cache() {
        let vid = "requested-before-clear";
        let mut cache = ModelCache::default();
        let old_epoch = cache.epoch;
        let requested_at = Instant::now();
        let response = || {
            [(
                vid.to_owned(),
                ResponseModel {
                    value: json!({}),
                    expires_at: None,
                    clock: None,
                },
            )]
        };

        assert_eq!(cache.store_models(old_epoch, response(), None), Some(1));
        cache.clear();
        assert_eq!(cache.store_models(old_epoch, response(), None), None);
        assert_eq!(
            cache.store_models(old_epoch, response(), Some(requested_at)),
            None
        );
        assert!(cache.models.is_empty());
        assert_eq!(cache.store_models(cache.epoch, response(), None), Some(1));
        assert!(cache.models.contains_key(vid));
    }
}
