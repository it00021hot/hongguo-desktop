use std::collections::BTreeMap;

pub(super) const MOBILE_LENGTH: usize = 11;
/// 官方 `account_x_area_code.json` 的 Common 区号列表。
pub(super) const REGIONS: [(&str, &str); 4] = [
    ("86", "中国大陆"),
    ("852", "中国香港"),
    ("853", "中国澳门"),
    ("886", "中国台湾"),
];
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
