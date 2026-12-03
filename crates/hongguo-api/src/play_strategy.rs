//! 官方播放策略响应与清晰度策略。

use serde_json::Value;

use crate::client::ApiEnv;
use crate::resolution_policy::{Strategy, decode};
use hongguo_common::{AppError, AppResult};

/// 播放策略端点（官方播放器栈，api5 sinfonlinea 边缘）。
pub const PLAY_STRATEGY_PATH: &str = "/reading/media/play/strategy/";

/// 播放器栈 origin（play/strategy 官方实流落点）。
pub const MEDIA_API_ORIGIN: &str = "https://api5-normal-sinfonlinea.fqnovel.com";

const DESKTOP_DEVICE_LEVEL: u8 = 3;

/// 服务端未下发 `query_gap` 时的轮询间隔（官方响应默认值）。
pub const DEFAULT_QUERY_GAP_SECS: u64 = 300;

pub async fn fetch_play_strategy(env: &ApiEnv) -> AppResult<Strategy> {
    let biz = [
        ("device_level".into(), DESKTOP_DEVICE_LEVEL.to_string()),
        ("device_score".into(), 0_i32.to_string()),
    ];
    let bytes =
        crate::client::api_call_full(MEDIA_API_ORIGIN, PLAY_STRATEGY_PATH, None, &biz, env).await?;
    parse_strategy(&bytes)
}

fn parse_strategy(bytes: &[u8]) -> AppResult<Strategy> {
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| AppError::Media(format!("播放策略响应非 JSON: {e}")))?;
    let code = v.pointer("/code").and_then(Value::as_i64).unwrap_or(-1);
    if code != 0 {
        let msg = v
            .pointer("/message")
            .and_then(Value::as_str)
            .unwrap_or("未知");
        return Err(AppError::Media(format!("播放策略接口返回 {code}: {msg}")));
    }
    let query_gap = v
        .pointer("/data/query_gap")
        .and_then(Value::as_u64)
        .filter(|g| *g > 0)
        .unwrap_or(DEFAULT_QUERY_GAP_SECS);
    #[derive(serde::Deserialize)]
    struct RuleList {
        #[serde(default)]
        list: Option<Vec<crate::resolution_policy::StrategyRule>>,
    }
    // 官方 JSONUtils.getSafeObject 将无效的可选策略置空，不保留旧规则。
    let optional = |key: &str| {
        v.pointer("/data/strategies")
            .and_then(|value| value.get(key))
    };
    let rules: Option<RuleList> = decode(optional("resolution_strategy")).unwrap_or_else(|error| {
        log::warn!("[PlayStrategy] 忽略无效分辨率规则: {error}");
        None
    });
    let peak_demotion = decode(optional("peak_demotion")).unwrap_or_else(|error| {
        log::warn!("[PlayStrategy] 忽略无效高峰规则: {error}");
        None
    });
    Ok(Strategy {
        query_gap,
        is_peak_period: v
            .pointer("/data/is_peak_period")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        use_videoarch_peak_period: v
            .pointer("/data/use_videoarch_peak_period")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        peak_demotion,
        rules: rules.and_then(|rules| rules.list),
    })
}
