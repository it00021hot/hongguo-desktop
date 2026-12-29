//! 短信登录（passport 系，`novel.snssdk.com` 同域；端点与流程详见
//! docs/hongguo-api-endpoints.md）。会话在 Set-Cookie，洗成 `k=v; k=v`
//! 后附加到业务请求（不参与签名）。

mod mfa;
mod model;
pub mod qr;

use serde_json::Value;

use super::client::{ApiEnv, api_call_full_response};
use hongguo_common::utils::json::str_field_paths;
use hongguo_common::utils::url::encode_component;
use hongguo_common::{AppError, AppResult};
use mfa::real_upsms_channel;

pub use mfa::{mfa_relogin, upsms_verify};
pub use model::{LoginOutcome, MfaContext, MfaFlow, PassportUser, SendCodeOutcome, UpsmsState};

/// passport 与业务同域（基址 `https://novel.snssdk.com`）。
pub const PASSPORT_ORIGIN: &str = "https://novel.snssdk.com";

/// passport 系 form 请求的 content-type（官方原值，含 charset）。
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded; charset=UTF-8";

/// 手机号编码：接受带国码的 E.164（如 `+852…`）或兼容旧的 11 位大陆号码
///（自动补 `+86`），每个 ASCII 字节 XOR 0x05 后转小写 hex。
pub fn encode_mobile(mobile: &str) -> String {
    if mobile.starts_with('+') {
        xor05_hex(mobile)
    } else {
        xor05_hex(&format!("+86{mobile}"))
    }
}

/// 验证码编码：与手机号同套 XOR(0x05) hex（`code` 同为密文）。
pub fn encode_code(code: &str) -> String {
    xor05_hex(code)
}

/// 每个字节 XOR 0x05 后转小写 hex。
fn xor05_hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        out.push_str(&format!("{:02x}", b ^ 0x05));
    }
    out
}

/// passport 系 query 常量（query 只放 SDK 标识，业务参数全部在 form body——
/// mobile/code 放 query 与真实客户端形态不符，风控敏感接口不做偏离）。
fn passport_sdk_query(with_rom: bool) -> Vec<(String, String)> {
    let mut q: Vec<(String, String)> = [
        ("cronet_version", "8d40f833_2026-03-03"),
        ("passport-sdk-version", "5051452"),
        ("ttnet_version", "4.2.243.31-douyin"),
        ("use_new_token_expire_rule", "true"),
        ("use_store_region_cookie", "1"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    if with_rom {
        q.push(("rom_version".into(), "miui_V12_V12.0.8.0.RKHCNXM".into()));
    }
    q
}

/// passport 系 form body 的设备/环境字段（官方逐值对齐）。指纹字段取设备档案；
/// 运行时状态用常量——静态档案口径下服务端只作风控参考，不校验真实性。
fn passport_device_form(env: &ApiEnv) -> Vec<(String, String)> {
    let d = &env.device;
    // 档案键 → form 键一致的直接搬；两处不同名的显式映射
    let pairs: Vec<(&str, &str, bool)> = vec![
        // (form 键, 档案键, 是否取自档案)
        ("ac", "ac", true),
        ("aid", "aid", true),
        ("app_name", "app_name", true),
        ("cdid", "cdid", true),
        ("channel", "channel", true),
        ("device_brand", "device_brand", true),
        ("device_id", "device_id", true),
        ("device_platform", "device_platform", true),
        ("device_type", "device_type", true),
        ("dpi", "dpi", true),
        ("host_abi", "host_abi", true),
        ("iid", "iid", true),
        ("language", "language", true),
        ("manifest_version_code", "manifest_version_code", true),
        ("os", "os", true),
        ("os_api", "os_api", true),
        ("os_version", "os_version", true),
        ("resolution", "resolution", true),
        ("ssmix", "ssmix", true),
        ("update_version_code", "update_version_code", true),
        ("version_code", "version_code", true),
        ("version_name", "version_name", true),
        // 运行时状态常量（官方原值）
        ("app_dark_mode", "0", false),
        ("app_mini_window", "0", false),
        ("battery_pct", "72", false),
        ("charging", "1", false),
        ("cold_start_session_cnt_in_day", "100", false),
        ("cold_start_session_cnt_in_life", "76", false),
        (
            "cold_start_session_id",
            "4357f7af-60c0-4a52-af34-473c59155de9",
            false,
        ),
        ("compliance_status", "0", false),
        ("current_volume", "1", false),
        ("down_speed", "311565", false),
        ("dragon_device_type", "phone", false),
        ("font_scale", "100", false),
        ("gender", "2", false),
        ("har_status", "0", false),
        ("is_android_pad_screen", "0", false),
        ("is_power_save_mode", "0", false),
        ("need_personal_recommend", "1", false),
        ("network_type", "4", false),
        ("normal_session_cnt_in_day", "182", false),
        ("normal_session_cnt_in_life", "270", false),
        (
            "normal_session_id",
            "23661b98-eac9-4960-81a4-d8837826b43f%23160",
            false,
        ),
        ("player_so_load", "1", false),
        ("pv_player", hongguo_signer::APP_VERSION_CODE_STR, false),
        ("screen_brightness", "963", false),
        ("sys_dark_mode", "0", false),
        ("sys_mini_window", "1", false),
    ];
    let mut form: Vec<(String, String)> = vec![(
        "_rticket".to_string(),
        chrono::Utc::now().timestamp_millis().to_string(),
    )];
    for (key, val, from_device) in pairs {
        let v = if from_device {
            let got = d.get(val);
            if got.is_empty() {
                val.to_string()
            } else {
                got.to_string()
            }
        } else {
            val.to_string()
        };
        form.push((key.to_string(), v));
    }
    form
}

/// 把 Set-Cookie 原始行洗成 `k=v; k=v`（剥掉 Path/Domain/Expires 等属性）。
pub fn extract_cookie_pairs(set_cookies: &[String]) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for line in set_cookies {
        if let Some(kv) = line.split(';').next() {
            let kv = kv.trim();
            if let Some((k, v)) = kv.split_once('=') {
                if k.is_empty() {
                    continue;
                }
                // 同一 cookie 多次下发（如 odin_tt）：后值覆盖、位置保持首现
                if let Some(slot) = pairs.iter_mut().find(|(ek, _)| ek == k) {
                    slot.1 = v.to_string();
                } else {
                    pairs.push((k.to_string(), v.to_string()));
                }
            }
        }
    }
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 发送短信验证码。成功返回文案与 csrf 会话凭据；query 只放 SDK 常量，
/// 设备+业务字段全在 form body。
pub async fn send_sms_code(env: &ApiEnv, mobile: &str) -> AppResult<SendCodeOutcome> {
    let q = passport_sdk_query(true);
    let mut body = passport_device_form(env);
    // mix_mode=1：mobile 是 XOR hex 密文（配 0 服务端按明文解析，报 1003）
    body.push(("mobile".into(), encode_mobile(mobile)));
    body.push(("mix_mode".into(), "1".into()));
    body.push(("account_sdk_source".into(), "app".into()));
    body.push(("passport_support_flow".into(), "captcha,verify".into()));
    // type=3731 = 短信登录发码场景（type=1 是换绑场景，报 1001）
    body.push(("type".into(), "3731".into()));
    // send_code 独有（官方原值；解绑上下文 flag + 自动阅读开关）
    body.push(("auto_read".into(), "0".into()));
    body.push(("unbind_exist".into(), "34".into()));
    let resp = api_call_full_response(
        PASSPORT_ORIGIN,
        "/passport/mobile/send_code/v1/",
        Some(form_urlencoded(&body).into_bytes()),
        &q,
        &[("content-type".into(), FORM_CONTENT_TYPE.into())],
        env,
    )
    .await?;
    let v: Value = serde_json::from_slice(&resp.bytes)
        .map_err(|e| AppError::Auth(format!("send_code 响应不是 JSON: {e}")))?;
    check_error(&v, "发送验证码失败")?;
    let data = v.get("data");
    let csrf_cookie = resp
        .set_cookies
        .iter()
        .filter_map(|line| line.split(';').next())
        .map(str::trim)
        .find(|kv| kv.starts_with("passport_csrf_token="))
        .and_then(|kv| kv.split_once('=').map(|(_, v)| v.to_string()))
        .unwrap_or_default();
    Ok(SendCodeOutcome {
        message: data
            .and_then(|d| d.get("description"))
            .or_else(|| v.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("验证码已发送")
            .to_string(),
        mobile_ticket: data
            .and_then(|d| d.get("mobile_ticket"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        retry_time: data
            .and_then(|d| d.get("retry_time"))
            .and_then(Value::as_u64)
            .unwrap_or(60) as u32,
        csrf_cookie,
    })
}

/// 短信验证码登录。MFA 场景传入 [`LoginOutcome::Mfa`] 的上下文重试；
/// 发码会话的 `passport_csrf_token` 由调用方合进 `env.cookie`。
pub async fn sms_login(
    env: &ApiEnv,
    mobile: &str,
    code: &str,
    mfa: Option<(&str, &str)>, // (passport_mfa_retry_tag, sms_code_key 明文)
) -> AppResult<LoginOutcome> {
    let q = passport_sdk_query(true);
    let mut body = passport_device_form(env);
    body.push(("mobile".into(), encode_mobile(mobile)));
    body.push(("mix_mode".into(), "1".into()));
    body.push(("code".into(), encode_code(code)));
    body.push(("account_sdk_source".into(), "app".into()));
    body.push(("passport_support_flow".into(), "captcha,verify".into()));
    if let Some((tag, key)) = mfa {
        // retry_tag 明文（官方为 "1"），sms_code_key 密文（同套 XOR）
        body.push(("passport_mfa_retry_tag".into(), tag.into()));
        body.push(("sms_code_key".into(), encode_code(key)));
    }
    let resp = api_call_full_response(
        PASSPORT_ORIGIN,
        "/passport/mobile/sms_login/",
        Some(form_urlencoded(&body).into_bytes()),
        &q,
        &[("content-type".into(), FORM_CONTENT_TYPE.into())],
        env,
    )
    .await?;
    parse_login_response(&resp.bytes, &resp.set_cookies, &resp.headers)
}

/// form-urlencoded 编码（encodeURIComponent 语义；空格按 %20，
/// 标准 form 解码器均接受）。
fn form_urlencoded(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// 登录后的当前用户信息（`/reading/user/info/v1/`，需要 cookie 环境）。
pub async fn user_info(env: &ApiEnv) -> AppResult<PassportUser> {
    // 这族 reading 接口在 lq 域走轻签名头；挂 passport 域会 404
    let bytes = super::client::api_call_reading(
        super::danmaku::LQ_API_ORIGIN,
        "/reading/user/info/v1/",
        None,
        &[],
        env,
    )
    .await?;
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Auth(format!("user/info 响应不是 JSON: {e}")))?;
    check_error(&v, "读取用户信息失败")?;
    let raw = String::from_utf8_lossy(&bytes).to_string();
    Ok(parse_user(&v, &raw))
}

/// 解析登录响应：成功取 Set-Cookie + 用户信息；MFA 特征字段在场则走 MFA 分支。
fn parse_login_response(
    bytes: &[u8],
    set_cookies: &[String],
    x_tt_token: &[(String, String)],
) -> AppResult<LoginOutcome> {
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| AppError::Auth(format!("sms_login 响应不是 JSON: {e}")))?;
    let raw = String::from_utf8_lossy(bytes).to_string();

    // MFA 特征：passport_mfa_retry_tag 与 sms_code_key 成对出现即 MFA
    //（嵌套在 data.biz_params，顶层形态兼容）
    let biz = v
        .pointer("/data/biz_params")
        .filter(|b| b.get("passport_mfa_retry_tag").is_some())
        .unwrap_or(&v);
    if let (Some(tag), Some(key)) = (
        biz.get("passport_mfa_retry_tag").and_then(Value::as_str),
        biz.get("sms_code_key").and_then(Value::as_str),
    ) {
        let way = v
            .pointer("/data/verify_ways")
            .and_then(Value::as_array)
            .and_then(|ways| {
                ways.iter().find(|w| {
                    w.get("verify_way").and_then(Value::as_str) == Some("mobile_up_sms_verify")
                })
            });
        let ctx = MfaContext {
            retry_tag: tag.to_string(),
            sms_code_key: key.to_string(),
            encrypt_uid: str_field_paths(&v, &["data.encrypt_uid"]).unwrap_or_default(),
            log_id: str_field_paths(&v, &["data.event_params.log_id"]).unwrap_or_default(),
            verify_reason: str_field_paths(&v, &["data.event_params.verify_reason"])
                .unwrap_or_else(|| "ato".into()),
            verify_scene: str_field_paths(&v, &["data.event_params.verify_scene"])
                .unwrap_or_else(|| "sms_login".into()),
            copywriting_key: str_field_paths(&v, &["data.common_params.copywriting_key"])
                .unwrap_or_else(|| "sms_login".into()),
            diversion_tag: str_field_paths(&v, &["data.common_params.ies_safety_diversion_tag"])
                .unwrap_or_else(|| "mfa".into()),
            channel_mobile: way
                .and_then(|w| w.get("channel_mobile"))
                .and_then(Value::as_str)
                .map(real_upsms_channel)
                .unwrap_or_default()
                .to_string(),
            sms_content: way
                .and_then(|w| w.get("sms_content"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            tips: str_field_paths(&v, &["data.verify_scene_desc", "data.description"])
                .or_else(|| v.get("message").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default(),
            // MFA 会话 token：响应 Set-Cookie 下发，轮询/重登必带
            mfa_token: extract_cookie_pairs(set_cookies)
                .split("; ")
                .find(|kv| kv.starts_with("passport_mfa_token="))
                .map(|kv| kv["passport_mfa_token=".len()..].to_string())
                .unwrap_or_default(),
        };
        return Ok(LoginOutcome::Mfa(Box::new(ctx)));
    }

    check_error(&v, "登录失败")?;

    let cookies = extract_cookie_pairs(set_cookies);
    if cookies.is_empty() {
        return Err(AppError::Auth("登录成功但未返回会话 cookie".into()));
    }
    let token = x_tt_token
        .iter()
        .find(|(k, _)| k == "x-tt-token")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    Ok(LoginOutcome::Success {
        cookies,
        user: parse_user(&v, &raw),
        token,
    })
}

/// passport 惯例：`error_code` 在 `data` 里，顶层只有 `message`；
/// 两个位置都兜，错误文案优先 `data.description`。
fn error_code_of(v: &Value) -> i64 {
    v.get("data")
        .and_then(|d| d.get("error_code"))
        .and_then(Value::as_i64)
        .or_else(|| v.get("error_code").and_then(Value::as_i64))
        .unwrap_or(0)
}

fn check_error(v: &Value, prefix: &str) -> AppResult<()> {
    let data = v.get("data");
    let code = error_code_of(v);
    if code != 0 {
        let msg = data
            .and_then(|d| d.get("description"))
            .or_else(|| data.and_then(|d| d.get("message")))
            .or_else(|| v.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("未知错误");
        return Err(AppError::Auth(format!("{prefix} {code}: {msg}")));
    }
    Ok(())
}

/// 宽松解析用户信息：sms_login 与 user_info 两端点字段名略有出入，都兜住。
/// `raw` 是响应原文随身落库，长尾字段由使用方按需读取。
fn parse_user(v: &Value, raw: &str) -> PassportUser {
    let data = v.get("data").cloned().unwrap_or_else(|| v.clone());
    let inner = data.get("user_info").cloned().unwrap_or(data);
    PassportUser {
        user_id: str_field_paths(&inner, &["user_id", "userId", "uid"])
            .or_else(|| {
                inner
                    .get("user_id")
                    .and_then(Value::as_i64)
                    .map(|n| n.to_string())
            })
            .unwrap_or_default(),
        name: str_field_paths(&inner, &["name", "user_name", "username", "nick_name"])
            .unwrap_or_default(),
        mobile: str_field_paths(&inner, &["mobile"]).unwrap_or_default(),
        avatar_url: str_field_paths(&inner, &["avatar_url", "avatar"]).unwrap_or_default(),
        raw: raw.to_string(),
    }
}
