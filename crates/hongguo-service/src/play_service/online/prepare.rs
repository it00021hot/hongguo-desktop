//! 取流准备与预取编排：解析档位、抢取流权、复用/等待在途取流、连播预取。

use std::collections::HashMap;
use std::sync::LazyLock;

use hongguo_api::params::{
    ModelPrefetchEntrance, PlayerModelScene, SingleModelRequest, SingleModelSource,
};
use hongguo_common::model::{EpisodePlaybackMetadata, VideoDefinition};
use hongguo_common::{AppError, AppResult};
use hongguo_stream::{StreamCache, cache};
use parking_lot::Mutex;

use super::fill::{FillError, fill, finish_fill, resume_fill};
use crate::app_state::AppState;

/// `(vid, definition) → codec_type`：缓存命中时仍要知道要不要走兼容转码。
static STREAM_CODECS: LazyLock<Mutex<HashMap<(String, u32), String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn remember_codec(vid: &str, definition: u32, codec: &str) {
    STREAM_CODECS
        .lock()
        .insert((vid.to_string(), definition), codec.to_string());
}

fn remembered_codec(vid: &str, definition: u32) -> String {
    STREAM_CODECS
        .lock()
        .get(&(vid.to_string(), definition))
        .cloned()
        .unwrap_or_default()
}

fn prune_codecs(c: &StreamCache) {
    STREAM_CODECS
        .lock()
        .retain(|(vid, definition), _| c.exists(vid, *definition));
}

/// 显式重试时清掉停摆/异常的在线流缓存与取流模型缓存，避免继续复用卡死或 403 坏链。
pub fn invalidate_stream(vid: &str, definition: u32) {
    let vid = vid.trim();
    if vid.is_empty() {
        return;
    }
    let c = cache();
    c.remove(vid, definition);
    prune_codecs(c);
    hongguo_api::play_url::invalidate_model(vid);
}

/// 预取（换剧 + 连播共用）的并发上限：每路要先走「取流表 + 探针链」再排填充门闸，
/// 多路同时探针会在慢网/弱机上抢当前播放的带宽与 CPU；2 路足够让下一个目标先热。
const PREFETCH_CONCURRENCY: usize = 2;
static PREFETCH_SLOTS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(PREFETCH_CONCURRENCY);

/// 缺少条目类型时先拉本剧分集档案。同一次取流沿用同一设备快照。
pub(crate) async fn fetch_with_registry(
    state: &AppState,
    vid: &str,
    progress_key: &str,
    definition: Option<u32>,
    cap: hongguo_api::stream_pick::DecoderCapability,
    request: SingleModelRequest<'_>,
) -> AppResult<hongguo_api::play_url::PlayInfo> {
    crate::cold_start::wait(state).await?;
    let env = state.api_env();
    match hongguo_api::play_url::fetch_play_url(vid, definition, cap, request, &env).await {
        Ok(p) => Ok(p),
        Err(e @ AppError::ContentTypeUnknown(_)) => {
            // progress_key 形如 "{series_id}:{vid_index}"
            let series_id = progress_key.split(':').next().unwrap_or("").trim();
            if series_id.is_empty() || !series_id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(e);
            }
            let detail = super::super::detail_request_policy(
                state,
                hongguo_api::params::DetailScene::Player,
            )
            .await;
            hongguo_api::detail::fetch_episode_list(series_id, detail, &env).await?;
            hongguo_api::play_url::fetch_play_url(vid, definition, cap, request, &env).await
        }
        Err(e) => Err(e),
    }
}

/// 在线播放就绪后带回的档位信息。
pub struct Prepared {
    pub url: String,
    /// 实际选中的档位。请求的档位平台没给时会回退，这里是回退后的真实值。
    pub definition: u32,
    pub automatic_definition: bool,
    /// 本集提供的全部档位
    pub definitions: Vec<VideoDefinition>,
    /// 选中流编码（`bytevc2` 时前端/壳走兼容转码）。
    pub codec: String,
}

pub(in crate::play_service) struct ModelRequest<'a> {
    pub scene: PlayerModelScene,
    pub staged_content_type: Option<i64>,
    pub episode_metadata: Option<EpisodePlaybackMetadata>,
    pub from_video_id: Option<&'a str>,
    pub force_reload: bool,
}

/// 准备在线播放，返回流地址与档位信息。
///
/// 缓存按 (vid, 档位) 分条目（见 [`hongguo_stream`]），所以切清晰度
/// 既不用下载、也不会动到正在播的那一档：切回去直接命中内存里的旧数据。
pub(in crate::play_service) async fn prepare(
    state: &AppState,
    vid: &str,
    progress_key: &str,
    definition: Option<u32>,
    prefetch_bytes: Option<u64>,
    model: ModelRequest<'_>,
) -> AppResult<Prepared> {
    let vid = vid.trim();
    if vid.is_empty() {
        return Err(AppError::InvalidArgs("缺少 vid".into()));
    }
    crate::cold_start::wait(state).await?;
    let c = cache();
    // 记下当前集：逐出策略保它、预填礼让它、切走后旧填充据此自杀。
    // 一次只看一集的**语义下有界保留**：全清的话，信息流切剧目标一弹，
    // 正在被 `<video>` 读的那条流就被逐掉，播放追上缓冲前沿只能超时。
    // set_current 内已跑 retain_playing_set（连播接力同路，不依赖 prepare）。
    // Staging can mount a video before the episode changes. It must not
    // cancel the fill of the episode still on screen.
    if prefetch_bytes.is_none() {
        c.set_current(vid);
        prune_codecs(c);
    }

    // 还没有键可查：先做一次很小的接口调用把流表拿回来，解析出的真实档位才是缓存的键；
    // 贵的那一步（整集下载 + 解密）要等拿到取流权之后才发生。
    let cap = crate::device::stream_cap();
    // 预取已留下流表 + ready 档时，跳过取流表网络往返，直接按既有政策选档起播。
    let has_model =
        !model.force_reload && hongguo_api::play_url::cached_play(vid, definition, cap).is_some();
    if has_model
        && let Ok(selection) = super::super::resolution::select(
            state,
            vid,
            progress_key,
            definition,
            hongguo_api::resolution_policy::Purpose::Playback,
        )
        .await
        && let Some(hit) = prepared(c, vid, selection.play.definition, selection.automatic)
    {
        // 只续填选中档：其它档若一并升格会把多路整集灌进内存。
        if prefetch_bytes.is_none() {
            log::debug!(
                "[Online] 复用播放模型及已就绪媒体 vid={vid} definition={}",
                selection.play.definition
            );
            resume_fill(state, vid, selection.play.definition, progress_key);
        }
        return Ok(hit);
    }
    let playback_policy = if has_model {
        super::super::prefetch::current_policy(state)
    } else {
        super::super::prefetch::policy(state).await
    };
    let policy = super::super::request_policy_at(state, &playback_policy.rules);
    if let Some(content_type) = model.staged_content_type
        && !has_model
    {
        let selected = [(content_type, vid.to_owned())];
        let env = state.api_env();
        hongguo_api::play_url::fetch_play_scene(
            &selected,
            model.scene,
            Some(ModelPrefetchEntrance::PlayerNext),
            cap,
            policy,
            &env,
        )
        .await?;
    }
    if prefetch_bytes == Some(0) {
        return Err(AppError::Media("下一集媒体预取已关闭".into()));
    }
    let source = match (model.scene, prefetch_bytes) {
        (PlayerModelScene::Preload, None) => SingleModelSource::Feed,
        _ => SingleModelSource::Player,
    };
    let request = SingleModelRequest {
        policy,
        source,
        episode_metadata: model.episode_metadata,
        from_video_id: model.from_video_id,
        force_reload: model.force_reload,
    };
    if prefetch_bytes.is_none() {
        // 官方「继续观看 / 最近阅读」入口先入队批量预取（`ww4.p` + `NsShortVideoApi.enqueue`），
        // 播放器的 `b.i` 再按 vid 复用该预取；单集端点只在这条预取没覆盖时兜底。
        if !has_model && policy.scoped_batch {
            let content_type = hongguo_api::play_url::feed_content_type(vid).unwrap_or(1);
            let env = state.api_env();
            let _ = hongguo_api::play_url::fetch_play_scene(
                &[(content_type, vid.to_owned())],
                PlayerModelScene::Preload,
                None,
                cap,
                policy,
                &env,
            )
            .await;
        }
        fetch_with_registry(state, vid, progress_key, definition, cap, request).await?;
    } else if hongguo_api::play_url::cached_play(vid, definition, cap).is_none() {
        return Err(AppError::StreamMiss("下一集预取未取得播放模型".into()));
    }
    let selection = super::super::resolution::select(
        state,
        vid,
        progress_key,
        definition,
        hongguo_api::resolution_policy::Purpose::Playback,
    )
    .await?;
    let automatic_definition = selection.automatic;
    let play = selection.play;
    let want = play.definition;
    if play.segment_base.is_some() {
        return Ok(Prepared {
            url: hongguo_common::media_url::segment_url(vid, want),
            definition: want,
            automatic_definition,
            definitions: play.definitions,
            codec: play.codec,
        });
    }
    if let Some(hit) = prepared(c, vid, want, automatic_definition) {
        if prefetch_bytes.is_none() {
            resume_fill(state, vid, want, progress_key);
        }
        return Ok(hit);
    }
    log::info!(
        "[Online] {vid} 选中档位 {want}（共 {} 档可选）",
        play.definitions.len()
    );

    let Some(generation) = c.begin_fetch(vid, want) else {
        // 抢取流权时又被别人插队（窗口极窄），转为等待
        let result = wait_for_fetch(c, vid, want, automatic_definition).await?;
        if prefetch_bytes.is_none() {
            resume_fill(state, vid, want, progress_key);
        }
        return Ok(result);
    };
    c.set_definitions(&generation, &play.definitions);
    remember_codec(vid, want, &play.codec);
    if prefetch_bytes.is_some() {
        c.mark_prefetch(vid, want);
    }
    let url = hongguo_common::media_url::stream_url(vid, want);
    // play 整份 move 进后台填充任务，这里先把要回给调用方的字段取出来
    let result = Prepared {
        url,
        definition: want,
        automatic_definition,
        definitions: play.definitions.clone(),
        codec: play.codec.clone(),
    };
    let settings = state.settings();
    let owned = vid.to_string();
    let owned_key = progress_key.to_string();
    // `cache()` 返回 `&'static StreamCache`，可以直接带进 spawn 的 future
    let c = cache();
    let state = state.clone();
    crate::runtime::spawn(async move {
        let filled = fill(
            &state,
            c,
            &generation,
            &owned,
            &owned_key,
            want,
            &play,
            &settings,
            prefetch_bytes,
        )
        .await;
        // 取流权一直持有到数据落盘：中途放开会让并发的第二个请求重新下一遍。
        if let Err(e) = filled {
            log::warn!("[Online] 填充 {owned} 失败: {e}");
            if c.remove_generation(&generation) {
                prune_codecs(c);
                if matches!(e, FillError::Failed(_)) {
                    hongguo_api::play_url::invalidate_model(&owned);
                }
            }
        } else {
            finish_fill(&state, generation, &owned, &owned_key);
        }
    });

    Ok(result)
}

/// 缓存里这一档已经能供数时，组装出播放响应。
fn prepared(
    c: &StreamCache,
    vid: &str,
    definition: u32,
    automatic_definition: bool,
) -> Option<Prepared> {
    c.ready(vid, definition).map(|definitions| Prepared {
        url: hongguo_common::media_url::stream_url(vid, definition),
        definition,
        automatic_definition,
        definitions,
        codec: remembered_codec(vid, definition),
    })
}

/// 预取一集的流（沉浸流「一切就下一部」的后台铺垫）：提前走完「取流表 + 建渐进流」
/// 两步贵的前置，数据后台渐进填充；用户真滚过去时 `prepare` 命中 ready，首帧只等头部数据区间。
/// 幂等（ready / 正在取流静默返回；空壳条目会清掉再取）；失败静默——预取是锦上添花。
pub async fn prefetch_stream(
    state: &AppState,
    vid: &str,
    progress_key: &str,
    bytes: u64,
) -> AppResult<()> {
    let vid = vid.trim();
    if vid.is_empty() || bytes == 0 {
        return Ok(());
    }
    let _permit = PREFETCH_SLOTS
        .acquire()
        .await
        .expect("预取信号量常驻到进程结束");
    crate::cold_start::wait(state).await?;
    let c = cache();
    // 预取与起播共用内置解码约束，缓存中不放入无法播放的流。
    if hongguo_api::play_url::cached_play(vid, None, crate::device::stream_cap()).is_none() {
        return Ok(());
    }
    let play = super::super::resolution::select(
        state,
        vid,
        progress_key,
        None,
        hongguo_api::resolution_policy::Purpose::Prefetch,
    )
    .await?
    .play;
    if play.segment_base.is_some() {
        return Ok(());
    }
    let want = play.definition;
    if c.is_fetching(vid, want) || c.ready(vid, want).is_some() {
        return Ok(());
    }
    if c.exists(vid, want) {
        c.remove(vid, want);
        prune_codecs(c);
    }
    let Some(generation) = c.begin_fetch(vid, want) else {
        return Ok(());
    };
    c.set_definitions(&generation, &play.definitions);
    remember_codec(vid, want, &play.codec);
    // 显式标记预取：keep_only 只豁免这一条，别让在途填充占住串行队列
    c.mark_prefetch(vid, want);
    log::info!("[Online] 预取 {vid} 档位 {want}，后台渐进填充开始");
    let owned = vid.to_string();
    let owned_key = progress_key.to_string();
    let c = cache();
    let settings = state.settings();
    let state = state.clone();
    crate::runtime::spawn(async move {
        let filled = fill(
            &state,
            c,
            &generation,
            &owned,
            &owned_key,
            want,
            &play,
            &settings,
            Some(bytes),
        )
        .await;
        if let Err(e) = filled {
            log::warn!("[Online] 预取填充 {owned} 失败: {e}");
            if c.remove_generation(&generation) {
                prune_codecs(c);
                if matches!(e, FillError::Failed(_)) {
                    hongguo_api::play_url::invalidate_model(&owned);
                }
            }
        } else {
            finish_fill(&state, generation, &owned, &owned_key);
        }
    });
    Ok(())
}

/// 同剧连播与换剧共用的单集媒体预取入口。
/// 幂等与礼让全部复用 [`prefetch_stream`]。档案里查不到该集的 vid 就放弃（播到时现场解析）。
pub fn schedule_next_episode_prefetch(
    state: AppState,
    series_id: &str,
    next_vid_index: u32,
    bytes: u64,
) {
    let Some(vid) =
        crate::play_service::local::episode_vid(&state.store, series_id, next_vid_index)
    else {
        // 档案里没有这一集是「预取链整体没生效」的候选现场之一，info 留痕（越界集号属正常兜底）。
        log::info!("[Online] 第 {next_vid_index} 集不在档案里，跳过预取（播到时会现场解析）");
        return;
    };
    let progress_key = format!("{series_id}:{next_vid_index}");
    crate::runtime::spawn(async move {
        if let Err(e) = prefetch_stream(&state, &vid, &progress_key, bytes).await {
            log::warn!("[Online] 第 {next_vid_index} 集预取失败（忽略，播到时现场取）: {e}");
        }
    });
}

/// 等另一个请求把这一档取完，复用它的结果。
/// 播放页对同一集会并发发两次 `play_series`，第二次等数据落进缓存而不是再发一次下载；
/// 取流失败时对方会把条目删掉，这里据此判定「等不到」，按失败返回。
async fn wait_for_fetch(
    c: &StreamCache,
    vid: &str,
    definition: u32,
    automatic_definition: bool,
) -> AppResult<Prepared> {
    const POLL: std::time::Duration = std::time::Duration::from_millis(20);
    // 上限要大于单次取流耗时，但别无限等：网络挂住时给用户一条明确报错而不是永远转圈。
    const DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

    let start = std::time::Instant::now();
    loop {
        if let Some(hit) = prepared(c, vid, definition, automatic_definition) {
            return Ok(hit);
        }
        if !c.exists(vid, definition) {
            return Err(AppError::Network(format!("取流失败: {vid}")));
        }
        if start.elapsed() > DEADLINE {
            return Err(AppError::Network(format!("等待取流超时: {vid}")));
        }
        tokio::time::sleep(POLL).await;
    }
}
