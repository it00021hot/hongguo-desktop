use std::collections::BTreeMap;

pub(super) const MOBILE_LENGTH: usize = 11;
#[derive(Clone, Debug)]
pub(super) struct Region {
    pub(super) code: String,
    pub(super) name: String,
}

/// 官方 7.5.1.32 APK 的 `assets/account_x_area_code.json`，Common 优先、其余按中文拼音排序。
pub(super) fn regions() -> &'static [Region] {
    static REGIONS: std::sync::OnceLock<Vec<Region>> = std::sync::OnceLock::new();
    REGIONS.get_or_init(|| {
        let value: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/account_x_area_code.json"
        )))
        .unwrap_or_default();
        let mut out = Vec::new();
        if let Some(common) = value.get("Common").and_then(serde_json::Value::as_array) {
            for item in common {
                if let (Some(code), Some(name)) = (
                    item.get("Num").and_then(serde_json::Value::as_str),
                    item.get("CNName").and_then(serde_json::Value::as_str),
                ) {
                    out.push(Region {
                        code: code.to_owned(),
                        name: name.to_owned(),
                    });
                }
            }
        }
        if let Some(all) = value.get("All").and_then(serde_json::Value::as_array) {
            let mut rest: Vec<(String, Region)> = Vec::new();
            for item in all {
                let Some(code) = item.get("Num").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let Some(name) = item.get("CNName").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                if out.iter().any(|region: &Region| region.code == code) {
                    continue;
                }
                let pinyin = item
                    .get("Pinyin")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(name)
                    .to_owned();
                rest.push((
                    pinyin,
                    Region {
                        code: code.to_owned(),
                        name: name.to_owned(),
                    },
                ));
            }
            rest.sort_by(|a, b| a.0.cmp(&b.0));
            out.extend(rest.into_iter().map(|(_, region)| region));
        }
        out
    })
}
pub(super) const CODE_LENGTH: usize = 6;
const RETRY_DEFAULT_SECONDS: u32 = 60;
const MILLIS_PER_SECOND: i64 = 1_000;

#[derive(Clone, Default, PartialEq)]
pub(super) struct CodeDeadlines(BTreeMap<String, i64>);

impl CodeDeadlines {
    pub(super) fn record(&mut self, mobile: String, retry_seconds: u32, now: i64) {
        self.0.retain(|_, deadline| *deadline > now);
        let seconds = if retry_seconds == 0 {
            RETRY_DEFAULT_SECONDS
        } else {
            retry_seconds
        };
        self.0.insert(
            mobile,
            now.saturating_add(i64::from(seconds) * MILLIS_PER_SECOND),
        );
    }

    pub(super) fn remaining(&self, mobile: &str, now: i64) -> u32 {
        let remaining = self
            .0
            .get(mobile)
            .copied()
            .unwrap_or(now)
            .saturating_sub(now)
            .max(0);
        ((remaining.saturating_add(MILLIS_PER_SECOND - 1) / MILLIS_PER_SECOND)
            .min(i64::from(u32::MAX))) as u32
    }
}

pub(super) fn digits(input: &str, limit: usize) -> String {
    input
        .chars()
        .filter(char::is_ascii_digit)
        .take(limit)
        .collect()
}

pub(super) fn valid_mobile(mobile: &str, area: &str) -> bool {
    if !mobile.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if area == "86" {
        mobile.len() == MOBILE_LENGTH && mobile.starts_with('1')
    } else {
        (6..=MOBILE_LENGTH).contains(&mobile.len())
    }
}

pub(super) fn can_login(mobile: &str, area: &str, code: &str, busy: bool) -> bool {
    !busy
        && valid_mobile(mobile, area)
        && (4..=CODE_LENGTH).contains(&code.len())
        && code.bytes().all(|byte| byte.is_ascii_digit())
}
