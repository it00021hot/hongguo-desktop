use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

use crate::client::{ApiEnv, api_call_full_with_headers};
use crate::params::{
    DetailRequestPolicy, ModelPrefetchEntrance, ModelRequestPolicy, ModelWaitPolicy,
};
use hongguo_common::{AppError, AppResult};

const AB_ORIGIN: &str = "https://abtest3-misc-lq.zijieapi.com";
const AB_PATH: &str = "/common";
const SETTINGS_ORIGIN: &str = "https://is-lq.snssdk.com";
const SETTINGS_PATH: &str = "/service/settings/v3/";
const PRELOAD_KEY: &str = "video_preload_prepare_v619";
const PEAK_KEY: &str = "peak_time_v629";
const REDUCE_KEY: &str = "peak_time_video_preload_opt_v605";
const MODEL_SCENE_KEY: &str = "video_player_api_dr_scene";
const MODEL_GROUP_KEY: &str = "multi_video_model_opt_v668";
const DETAIL_DIGG_KEY: &str = "digg_interface_opt_703";
const DETAIL_RELATED_KEY: &str = "short_video_relate_book_migrate_to_expand_data_v717";
const HOME_NEXT_KEY: &str = "video_feed_preload_next_episode_v699";
const RECENT_VIDEO_KEY: &str = "recent_read_video_opt_v653";
const COLD_DNS_KEY: &str = "video_ip_direct_v699";
const MIB: u64 = 1024 * 1024;
pub const DEFAULT_PREFETCH_COUNT: u32 = 3;
pub const DEFAULT_PREFETCH_BYTES: u64 = 5 * MIB;
const MINUTES_PER_DAY: u32 = 24 * 60;

#[derive(Debug, Clone, Default)]
pub struct PrefetchRules {
    pub resolution: crate::resolution_policy::Rules,
    pub model_request: ModelRequestPolicy,
    pub detail_request: DetailRequestPolicy,
    pub homepage_next_interval: Option<u64>,
    pub cold_dns_window_ms: Option<u64>,
    preload: Preload,
    peak: PeakTime,
    reduce_at_peak: bool,
    settings: SettingsFallback,
    experiments: SourceValues,
}

impl PrefetchRules {
    pub fn same_policy(&self, other: &Self) -> bool {
        self.preload == other.preload
            && self.peak == other.peak
            && self.reduce_at_peak == other.reduce_at_peak
    }

    fn from_sources(experiments: SourceValues, settings: SettingsFallback) -> Self {
        let fallback = &settings.values;
        let preload = experiments
            .preload
            .clone()
            .or_else(|| fallback.preload.clone());
        let peak = experiments.peak.clone().or_else(|| fallback.peak.clone());
        let reduce = experiments.reduce.or(fallback.reduce);
        let resolution = crate::resolution_policy::Rules::from_sources(
            &experiments.resolution,
            &fallback.resolution,
        );
        let recent_video = experiments
            .recent_video
            .as_ref()
            .or(fallback.recent_video.as_ref());
        let model_request = ModelRequestPolicy {
            scoped_batch: experiments
                .scoped_batch
                .or(fallback.scoped_batch)
                .unwrap_or_default(),
            grouped_ids: experiments
                .grouped_ids
                .or(fallback.grouped_ids)
                .unwrap_or_default(),
            request_all_definition: resolution.series.request_all_definition,
            request_mp4_align: resolution.series.request_mp4_align,
            model_wait: recent_video.map_or_else(ModelWaitPolicy::default, |rule| {
                ModelWaitPolicy {
                    timeout: rule.wait_video_model.then(|| {
                        std::time::Duration::from_millis(
                            rule.wait_model_time.max(0).cast_unsigned(),
                        )
                    }),
                    homepage_next: rule
                        .wait_model_entrance_list
                        .contains(&(ModelPrefetchEntrance::HomepageNext as i32)),
                    player_next: rule
                        .wait_model_entrance_list
                        .contains(&(ModelPrefetchEntrance::PlayerNext as i32)),
                }
            }),
            ..ModelRequestPolicy::default()
        };
        let homepage_next_interval = experiments
            .homepage_next
            .or(fallback.homepage_next)
            .filter(|rule| rule.enable)
            .map(|rule| rule.interval);
        let cold_dns_window_ms = experiments
            .cold_dns
            .or(fallback.cold_dns)
            .filter(|rule| rule.enable_cold_stage)
            .and_then(|rule| u64::try_from(rule.cold_stage_time).ok());
        let detail_request = DetailRequestPolicy {
            scoped: model_request.scoped_batch,
            scene: crate::params::DetailScene::Preload,
            disable_digg_stat: experiments
                .detail_disable_digg
                .or(fallback.detail_disable_digg)
                .unwrap_or_default(),
            disable_video_relate_book: experiments
                .detail_disable_related
                .or(fallback.detail_disable_related)
                .unwrap_or_default(),
        };
        Self {
            resolution,
            model_request,
            detail_request,
            homepage_next_interval,
            cold_dns_window_ms,
            preload: preload.unwrap_or_default(),
            peak: peak.unwrap_or_default(),
            reduce_at_peak: reduce.is_some_and(|reduce| reduce.strategy != 0),
            settings,
            experiments,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct SettingsFallback {
    timestamp: u64,
    values: SourceValues,
}

#[derive(Debug, Clone, Default)]
struct SourceValues {
    resolution: crate::resolution_policy::Sources,
    preload: Option<Preload>,
    peak: Option<PeakTime>,
    reduce: Option<PeakReduction>,
    scoped_batch: Option<bool>,
    grouped_ids: Option<bool>,
    detail_disable_digg: Option<bool>,
    detail_disable_related: Option<bool>,
    homepage_next: Option<HomepageNext>,
    recent_video: Option<RecentVideo>,
    cold_dns: Option<ColdDns>,
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(default)]
struct HomepageNext {
    enable: bool,
    interval: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RecentVideo {
    wait_video_model: bool,
    wait_model_entrance_list: Vec<i32>,
    wait_model_time: i64,
}

impl Default for RecentVideo {
    fn default() -> Self {
        Self {
            wait_video_model: false,
            wait_model_entrance_list: Vec::new(),
            wait_model_time: 1200,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
struct ColdDns {
    enable_cold_stage: bool,
    cold_stage_time: i32,
}

impl Default for ColdDns {
    fn default() -> Self {
        Self {
            enable_cold_stage: false,
            cold_stage_time: 30_000,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(default)]
struct PeakReduction {
    strategy: i64,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Preload {
    preload_num: u32,
    preload_size: u64,
    preload_hot_time_num: u32,
    preload_hot_time_size: u64,
    preload_low_num: u32,
    preload_low_num_wifi: u32,
    preload_low_size: u64,
    preload_low_size_wifi: u64,
    #[serde(deserialize_with = "suppress_values")]
    preload_suppress: Vec<(u32, u64)>,
}

fn suppress_values<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u32, u64)>, D::Error> {
    let raw = Option::<Vec<String>>::deserialize(d)?.unwrap_or_default();
    Ok(raw
        .iter()
        .filter_map(|value| value.split_once(['x', 'X']))
        .map(|(count, bytes)| {
            (
                count.parse().unwrap_or_default(),
                bytes.parse().unwrap_or_default(),
            )
        })
        .collect())
}

impl Default for Preload {
    fn default() -> Self {
        Self {
            preload_num: DEFAULT_PREFETCH_COUNT,
            preload_size: DEFAULT_PREFETCH_BYTES,
            preload_hot_time_num: 0,
            preload_hot_time_size: MIB,
            preload_low_num: DEFAULT_PREFETCH_COUNT,
            preload_low_num_wifi: DEFAULT_PREFETCH_COUNT,
            preload_low_size: MIB,
            preload_low_size_wifi: MIB,
            preload_suppress: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct PeakTime {
    peak_start: String,
    peak_end: String,
    peak_random_range_min: u32,
    suppress_range: u32,
    suppress_random: u32,
    enable_low_time: bool,
    low_start: String,
    low_end: String,
    low_random_range_min: u32,
}

impl Default for PeakTime {
    fn default() -> Self {
        Self {
            peak_start: "20:30".into(),
            peak_end: "22:30".into(),
            peak_random_range_min: 30,
            suppress_range: 0,
            suppress_random: 0,
            enable_low_time: false,
            low_start: "06:00".into(),
            low_end: "20:00".into(),
            low_random_range_min: 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Normal,
    Peak,
    Suppressed,
    OffPeak,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefetchBudget {
    pub phase: Phase,
    pub count: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct PrefetchPolicy {
    pub rules: PrefetchRules,
    peak: Option<Window>,
    suppress: Option<(Window, Window)>,
    low: Option<Window>,
}

#[derive(Debug, Clone, Copy)]
struct Window(u32, u32);

impl Window {
    fn contains(self, minute: u32) -> bool {
        distance(self.0, minute) <= distance(self.0, self.1)
    }

    fn section(self, minute: u32, count: usize) -> usize {
        let duration = distance(self.0, self.1) as usize;
        if duration == 0 {
            return 0;
        }
        (distance(self.0, minute) as usize * count / duration).min(count - 1)
    }
}

fn distance(from: u32, to: u32) -> u32 {
    (to + MINUTES_PER_DAY - from) % MINUTES_PER_DAY
}

fn add_minutes(at: u32, minutes: u32) -> u32 {
    (at + minutes.min(MINUTES_PER_DAY)) % MINUTES_PER_DAY
}

fn minute(value: &str) -> Option<u32> {
    let (hour, min) = value.split_once(':')?;
    let hour = hour.parse::<u32>().ok()?;
    let min = min.parse::<u32>().ok()?;
    (hour < 24 && min < 60).then_some(hour * 60 + min)
}

impl PrefetchPolicy {
    pub fn from_rules(rules: PrefetchRules) -> Self {
        Self::with_jitter(rules, |max| {
            rand::random_range(0..=max.min(MINUTES_PER_DAY))
        })
    }

    fn with_jitter(rules: PrefetchRules, mut jitter: impl FnMut(u32) -> u32) -> Self {
        let time = &rules.peak;
        let (peak, suppress) = match (minute(&time.peak_start), minute(&time.peak_end)) {
            (Some(start), Some(end)) => (
                Some(Window(
                    start,
                    add_minutes(end, jitter(time.peak_random_range_min)),
                )),
                Some((
                    Window(end, add_minutes(end, time.peak_random_range_min)),
                    Window(
                        end,
                        add_minutes(
                            add_minutes(end, time.suppress_range),
                            jitter(time.suppress_random),
                        ),
                    ),
                )),
            ),
            _ => (None, None),
        };
        let low = match (minute(&time.low_start), minute(&time.low_end)) {
            (Some(start), Some(end)) if time.enable_low_time => Some(Window(
                add_minutes(start, jitter(time.low_random_range_min)),
                end,
            )),
            _ => None,
        };
        Self {
            rules,
            peak,
            suppress,
            low,
        }
    }

    pub fn select(&self, minute: u32, wifi: bool) -> PrefetchBudget {
        let cfg = &self.rules.preload;
        let (phase, count, bytes) = if self.rules.reduce_at_peak && self.is_peak(minute) {
            (
                Phase::Peak,
                cfg.preload_hot_time_num,
                cfg.preload_hot_time_size,
            )
        } else if let Some((count, bytes)) = self.suppressed(minute) {
            (Phase::Suppressed, count, bytes)
        } else if self.low.is_some_and(|window| window.contains(minute)) {
            if wifi {
                (
                    Phase::OffPeak,
                    cfg.preload_low_num_wifi,
                    cfg.preload_low_size_wifi,
                )
            } else {
                (Phase::OffPeak, cfg.preload_low_num, cfg.preload_low_size)
            }
        } else {
            (Phase::Normal, cfg.preload_num, cfg.preload_size)
        };
        PrefetchBudget {
            phase,
            count: count.min(DEFAULT_PREFETCH_COUNT),
            bytes,
        }
    }

    pub fn is_peak(&self, minute: u32) -> bool {
        self.peak.is_some_and(|window| window.contains(minute))
    }

    fn suppressed(&self, minute: u32) -> Option<(u32, u64)> {
        let pairs = &self.rules.preload.preload_suppress;
        let (early, full) = self.suppress.filter(|_| !pairs.is_empty())?;
        if early.contains(minute) {
            return pairs.get(early.section(minute, pairs.len())).copied();
        }
        full.contains(minute)
            .then(|| pairs.last().copied())
            .flatten()
    }
}

pub async fn fetch_prefetch_rules(env: &ApiEnv, previous: Option<&PrefetchRules>) -> PrefetchRules {
    let query = [
        ("cj_pay_sdk_version".into(), "8.1.7".into()),
        ("ecomterm_sdk_version".into(), "44900".into()),
        ("account_region".into(), "cn-gd".into()),
    ];
    let headers = headers();
    let mut anonymous = env.clone();
    anonymous.x_tt_token = None;
    anonymous.cookie = None;
    let prior = previous
        .map(|value| value.settings.clone())
        .unwrap_or_default();
    let (ab, settings) = tokio::join!(
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            api_call_full_with_headers(AB_ORIGIN, AB_PATH, None, &query, &headers, &anonymous)
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            fetch_settings(&anonymous, prior.clone())
        )
    );
    let settings = match settings {
        Ok(Ok(settings)) => {
            log::debug!(
                "[Prefetch] 官方普通设置已读取，版本 {}，压制档 {}",
                settings.timestamp,
                settings
                    .values
                    .preload
                    .as_ref()
                    .map_or(0, |preload| preload.preload_suppress.len())
            );
            settings
        }
        failed => {
            log::debug!("[Prefetch] 普通设置读取失败: {failed:?}");
            prior
        }
    };
    let experiments = match ab.map(|result| result.and_then(|bytes| parse_ab(&bytes))) {
        Ok(Ok(values)) => {
            log::debug!("[Prefetch] 官方 AB 预取配置已更新");
            values
        }
        failed => {
            log::debug!("[Prefetch] AB 预取配置获取失败: {failed:?}");
            previous
                .map(|value| value.experiments.clone())
                .unwrap_or_default()
        }
    };
    let rules = PrefetchRules::from_sources(experiments, settings);
    log::debug!(
        "[Prefetch] 取流配置 {:?}，首页下一集阈值 {:?} 秒，冷启动 DNS 窗口 {:?} 毫秒",
        rules.model_request,
        rules.homepage_next_interval,
        rules.cold_dns_window_ms
    );
    rules
}

fn headers() -> Vec<(String, String)> {
    vec![
        ("x-ss-dp".into(), "8662".into()),
        ("lc".into(), "101".into()),
        ("x-tt-store-region".into(), "cn-gd".into()),
        ("x-tt-store-region-src".into(), "did".into()),
    ]
}

async fn fetch_settings(env: &ApiEnv, previous: SettingsFallback) -> AppResult<SettingsFallback> {
    let mut query = vec![
        ("app".into(), "1".into()),
        ("settings_time".into(), previous.timestamp.to_string()),
        ("font_scale".into(), "100".into()),
        ("account_region".into(), "cn-gd".into()),
    ];
    if env.device.get("ac") == "wifi" {
        query.push(("network_type".into(), "4".into()));
    }
    let mut headers = headers();
    headers.push(("Content-Type".into(), "application/json".into()));
    let bytes = api_call_full_with_headers(
        SETTINGS_ORIGIN,
        SETTINGS_PATH,
        Some(vec![0]),
        &query,
        &headers,
        env,
    )
    .await?;
    parse_settings(&bytes, previous)
}

fn parse_settings(bytes: &[u8], mut previous: SettingsFallback) -> AppResult<SettingsFallback> {
    let json: Value = serde_json::from_slice(bytes)
        .map_err(|err| AppError::Media(format!("预取普通设置响应解析失败: {err}")))?;
    let data = json
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::Media("预取普通设置响应缺少 data".into()))?;
    if let Some(timestamp) = data.get("settings_time").and_then(Value::as_u64) {
        previous.timestamp = timestamp;
    }
    if let Some(settings) = data.get("settings") {
        let values = &mut previous.values;
        values
            .resolution
            .merge(crate::resolution_policy::Sources::read(settings, false));
        values.preload =
            optional_config(settings.get(PRELOAD_KEY), PRELOAD_KEY).or(values.preload.take());
        values.peak = optional_config(settings.get(PEAK_KEY), PEAK_KEY).or(values.peak.take());
        values.reduce = optional_config(settings.get(REDUCE_KEY), REDUCE_KEY).or(values.reduce);
        values.scoped_batch =
            model_switch(settings.get(MODEL_SCENE_KEY), MODEL_SCENE_KEY).or(values.scoped_batch);
        values.grouped_ids =
            model_switch(settings.get(MODEL_GROUP_KEY), MODEL_GROUP_KEY).or(values.grouped_ids);
        values.detail_disable_digg = model_switch(settings.get(DETAIL_DIGG_KEY), DETAIL_DIGG_KEY)
            .or(values.detail_disable_digg);
        values.detail_disable_related =
            model_switch(settings.get(DETAIL_RELATED_KEY), DETAIL_RELATED_KEY)
                .or(values.detail_disable_related);
        values.homepage_next =
            model_config(settings.get(HOME_NEXT_KEY), HOME_NEXT_KEY).or(values.homepage_next);
        values.recent_video = model_config(settings.get(RECENT_VIDEO_KEY), RECENT_VIDEO_KEY)
            .or(values.recent_video.take());
        values.cold_dns =
            model_config(settings.get(COLD_DNS_KEY), COLD_DNS_KEY).or(values.cold_dns);
    }
    Ok(previous)
}

fn parse_ab(bytes: &[u8]) -> AppResult<SourceValues> {
    let json: Value = serde_json::from_slice(bytes)
        .map_err(|err| AppError::Media(format!("预取 AB 响应解析失败: {err}")))?;
    if json.get("code").and_then(Value::as_i64) != Some(0) {
        return Err(AppError::Media("预取 AB 请求未成功".into()));
    }
    let data = json
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| AppError::Media("预取 AB 响应缺少 data".into()))?;
    let experiment = |key: &str| data.get(key).and_then(|value| value.get("val"));
    Ok(SourceValues {
        resolution: crate::resolution_policy::Sources::read(data, true),
        preload: optional_config(experiment(PRELOAD_KEY), PRELOAD_KEY),
        peak: optional_config(experiment(PEAK_KEY), PEAK_KEY),
        reduce: optional_config(experiment(REDUCE_KEY), REDUCE_KEY),
        scoped_batch: model_switch(experiment(MODEL_SCENE_KEY), MODEL_SCENE_KEY),
        grouped_ids: model_switch(experiment(MODEL_GROUP_KEY), MODEL_GROUP_KEY),
        detail_disable_digg: model_switch(experiment(DETAIL_DIGG_KEY), DETAIL_DIGG_KEY),
        detail_disable_related: model_switch(experiment(DETAIL_RELATED_KEY), DETAIL_RELATED_KEY),
        homepage_next: model_config(experiment(HOME_NEXT_KEY), HOME_NEXT_KEY),
        recent_video: model_config(experiment(RECENT_VIDEO_KEY), RECENT_VIDEO_KEY),
        cold_dns: model_config(experiment(COLD_DNS_KEY), COLD_DNS_KEY),
    })
}

fn model_switch(value: Option<&Value>, key: &str) -> Option<bool> {
    let value = value.filter(|value| !value.is_null())?;
    let decoded = decode::<crate::resolution_policy::Enabled>(Some(value), key);
    match decoded {
        Ok(flag) => Some(flag.unwrap_or_default().enable),
        Err(error) => {
            log::debug!("[Prefetch] {error}");
            Some(false)
        }
    }
}

fn model_config<T: DeserializeOwned + Default>(value: Option<&Value>, key: &str) -> Option<T> {
    let value = value.filter(|value| !value.is_null())?;
    match decode(Some(value), key) {
        Ok(rule) => rule,
        Err(error) => {
            log::debug!("[Prefetch] {error}");
            Some(T::default())
        }
    }
}

fn optional_config<T: DeserializeOwned>(value: Option<&Value>, key: &str) -> Option<T> {
    decode(value, key).unwrap_or_else(|_| {
        log::debug!("[Prefetch] 配置字段无效 key={key}");
        None
    })
}

fn decode<T: DeserializeOwned>(value: Option<&Value>, key: &str) -> AppResult<Option<T>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let decoded = match value.as_str() {
        Some(json) => serde_json::from_str(json),
        None => serde_json::from_value(value.clone()),
    };
    decoded
        .map(Some)
        .map_err(|err| AppError::Media(format!("预取配置字段 {key} 无效: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_switches_keep_explicit_experiment_false_and_read_settings_for_missing_values() {
        let experiments = parse_ab(
            br#"{"code":0,"data":{
                "resolution_net_strategy_v649":{"val":false},
                "multi_video_model_opt_v668":{"val":{"enable":false}},
                "digg_interface_opt_703":{"val":{"enable":false}},
                "video_feed_preload_next_episode_v699":{"val":{"enable":false}},
                "recent_read_video_opt_v653":{"val":{"wait_video_model":false}},
                "video_ip_direct_v699":{"val":{"enable_cold_stage":false}}
            }}"#,
        )
        .expect("AB fixture");
        let settings = parse_settings(
            br#"{"data":{"settings":{
                "video_preload_prepare_v619":false,
                "video_player_api_dr_scene":{"enable":true},
                "multi_video_model_opt_v668":{"enable":true},
                "series_resolution_v635":{"request_all_definition":false,"request_mp4_align":true},
                "digg_interface_opt_703":{"enable":true},
                "short_video_relate_book_migrate_to_expand_data_v717":{"enable":true},
                "video_feed_preload_next_episode_v699":{"enable":true,"interval":5},
                "recent_read_video_opt_v653":{"wait_video_model":true},
                "video_ip_direct_v699":{"enable_cold_stage":true,"cold_stage_time":30000}
            }}}"#,
            SettingsFallback::default(),
        )
        .expect("settings fixture");

        let rules = PrefetchRules::from_sources(experiments, settings);
        let request = rules.model_request;

        assert!(request.scoped_batch);
        assert!(!request.grouped_ids);
        assert!(!request.request_all_definition);
        assert!(request.request_mp4_align);
        assert!(rules.detail_request.scoped);
        assert!(!rules.detail_request.disable_digg_stat);
        assert!(rules.detail_request.disable_video_relate_book);
        assert_eq!(rules.homepage_next_interval, None);
        assert_eq!(rules.model_request.model_wait.timeout, None);
        assert_eq!(rules.cold_dns_window_ms, None);
    }

    #[test]
    fn wait_and_cold_dns_keep_their_configured_entrance_and_time_units() {
        let settings = parse_settings(br#"{"data":{"settings":{
            "recent_read_video_opt_v653":{"wait_video_model":true,"wait_model_entrance_list":[3],"wait_model_time":150},
            "video_feed_preload_next_episode_v699":{"enable":true,"interval":5},
            "video_ip_direct_v699":{"enable_cold_stage":true,"cold_stage_time":30000}
        }}}"#, SettingsFallback::default()).expect("full settings");
        let settings = parse_settings(
            br#"{"data":{"settings":{"video_feed_preload_next_episode_v699":{"enable":true,"interval":8}}}}"#,
            settings,
        )
        .expect("settings delta");
        let inherited = PrefetchRules::from_sources(SourceValues::default(), settings.clone());
        assert_eq!(inherited.homepage_next_interval, Some(8));
        assert_eq!(inherited.cold_dns_window_ms, Some(30_000));
        let wait = inherited.model_request.model_wait;
        assert_eq!(wait.timeout, Some(std::time::Duration::from_millis(150)));
        assert!(!wait.homepage_next);
        assert!(wait.player_next);

        let experiments = parse_ab(br#"{"code":0,"data":{
            "recent_read_video_opt_v653":{"val":{"wait_video_model":true,"wait_model_entrance_list":[2],"wait_model_time":75}},
            "video_ip_direct_v699":{"val":{"enable_cold_stage":true,"cold_stage_time":0}}
        }}"#).expect("AB fixture");
        let rules = PrefetchRules::from_sources(experiments, settings);

        let wait = rules.model_request.model_wait;
        assert_eq!(wait.timeout, Some(std::time::Duration::from_millis(75)));
        assert!(wait.homepage_next);
        assert!(!wait.player_next);
        assert_eq!(rules.cold_dns_window_ms, Some(0));
    }
}
