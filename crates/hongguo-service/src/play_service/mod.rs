//! 播放服务：本地播放、在线播放、断点续播。

use crate::app_state::AppState;

pub mod feed;
pub mod local;
pub mod online;
pub mod position;
mod prefetch;
pub(crate) mod resolution;
pub mod resume;

pub use hongguo_api::prefetch_policy::{DEFAULT_PREFETCH_BYTES, DEFAULT_PREFETCH_COUNT};
pub(crate) use prefetch::PrefetchCache;
pub use prefetch::{homepage_next_episode_interval, prefetch_budget};

pub(crate) async fn model_request_policy(
    state: &AppState,
) -> hongguo_api::params::ModelRequestPolicy {
    let policy = prefetch::policy(state).await;
    request_policy_at(state, &policy.rules)
}

pub(crate) async fn detail_request_policy(
    state: &AppState,
    scene: hongguo_api::params::DetailScene,
) -> hongguo_api::params::DetailRequestPolicy {
    let policy = prefetch::policy(state).await.rules.detail_request;
    hongguo_api::params::DetailRequestPolicy { scene, ..policy }
}

fn request_policy_at(
    state: &AppState,
    rules: &hongguo_api::prefetch_policy::PrefetchRules,
) -> hongguo_api::params::ModelRequestPolicy {
    let elapsed_ms = state.started_at.elapsed().as_millis();
    let cold_start_dns = rules
        .cold_dns_window_ms
        .is_some_and(|window| window == 0 || (elapsed_ms > 0 && elapsed_ms <= u128::from(window)));
    hongguo_api::params::ModelRequestPolicy {
        cold_start_dns,
        ..rules.model_request
    }
}

/// 为独立播放器预取同剧后续集。
///
/// 高峰/压制的首页候选预算只压首页候选，同剧下一集由片尾窗口
/// （video_feed_preload_next_episode_v699）驱动：高峰零候选时仍预热紧接的一集。
pub fn schedule_following_episodes(state: &AppState, series_id: &str, current_vid_index: u32) {
    let online_state = state.clone();
    let sid = series_id.to_string();
    crate::runtime::spawn(async move {
        let budget = prefetch_budget(&online_state).await;
        let count = budget.count.max(1);
        let bytes = if budget.bytes == 0 {
            DEFAULT_PREFETCH_BYTES
        } else {
            budget.bytes
        };
        local::prefetch_episode_models(
            &online_state,
            &sid,
            current_vid_index.saturating_add(1)..=current_vid_index.saturating_add(count),
            local::PlaybackOrigin::Player,
        )
        .await;
        for offset in 1..=count {
            online::schedule_next_episode_prefetch(
                online_state.clone(),
                &sid,
                current_vid_index.saturating_add(offset),
                bytes,
            );
            if offset < count {
                let ns = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos())
                    .unwrap_or(0);
                // 预取错峰：1~5s 抖动，避免与起播抢带宽
                const PREFETCH_DELAY_MIN_MS: u64 = 1000;
                const PREFETCH_DELAY_SPAN_MS: u64 = 4000;
                let delay = PREFETCH_DELAY_MIN_MS + (ns as u64 % PREFETCH_DELAY_SPAN_MS);
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
        }
    });
}

/// 首次播放使用当前规则或内置默认值，策略请求不阻塞切换。
pub fn start_play_strategy_poller(state: &AppState) {
    if state
        .playback_resolution
        .poller
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        return;
    }
    let policy_state = state.clone();
    crate::runtime::spawn(async move {
        let (_, mut gap) = tokio::join!(
            prefetch::policy(&policy_state),
            refresh_play_strategy(&policy_state)
        );
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(gap)).await;
            gap = refresh_play_strategy(&policy_state).await;
        }
    });
    if !state
        .playback_resolution
        .repairer
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        let state = state.clone();
        crate::runtime::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                let Some((vid, definition)) = hongguo_stream::cache().stalled_with_readers() else {
                    continue;
                };
                log::warn!(
                    "[Online] 当前集读者受阻且无填充任务，恢复续填 vid={vid} definition={definition}"
                );
                online::resume_stalled_fill(&state, &vid, definition, &format!("repair:{vid}"));
            }
        });
    }
}

async fn refresh_play_strategy(state: &AppState) -> u64 {
    let generation = state.device_generation();
    match hongguo_api::play_strategy::fetch_play_strategy(&state.api_env()).await {
        Ok(strategy) => {
            let gap = strategy.query_gap.max(1);
            resolution::accept_strategy(state, generation, strategy);
            log::debug!("[PlayStrategy] 策略已更新，轮询间隔 {gap}s");
            gap
        }
        Err(error) => {
            log::warn!("[PlayStrategy] 拉取失败，保留有效策略: {error}");
            resolution::query_gap(state)
        }
    }
}
