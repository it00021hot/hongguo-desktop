//! 短信登录（passport 系，`novel.snssdk.com` 同域；端点与流程详见
//! docs/hongguo-api-endpoints.md）。会话在 Set-Cookie，洗成 `k=v; k=v`
//! 后附加到业务请求（不参与签名）。

mod mfa;
mod model;
pub mod qr;

use serde_json::Value;

use super::client::{ApiCallResponse, ApiEnv, api_call_full_response, build_passport_client};
use base64::Engine;
use hongguo_common::utils::json::str_field_paths;
use hongguo_common::utils::url::encode_component;
use hongguo_common::{AppError, AppResult};
use hongguo_signer::primitives::{be32, le32, md5_raw, sm3};
use hongguo_signer::xargus::branch_of;
use mfa::real_upsms_channel;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

pub use mfa::{mfa_relogin, upsms_verify};
pub use model::{LoginOutcome, MfaContext, MfaFlow, PassportUser, SendCodeOutcome, UpsmsState};

/// passport 与业务同域（基址 `https://novel.snssdk.com`）。
pub const PASSPORT_ORIGIN: &str = "https://novel.snssdk.com";
// 官方 APK 7.5.1.32 的境外 send_code 实际打到 security.snssdk.com；先按官方
// host 走，再保留 jackotom/fqnovel 三档作备选。域名不影响 query/body 签名。
const PASSPORT_OVERSEAS_FALLBACKS: [&str; 4] = [
    "https://security.snssdk.com",
    "https://api5-normal-sinfonlineb.fqnovel.com",
    "https://api5-normal-lq.fqnovel.com",
    "https://api5-normal-sinfonlinea.fqnovel.com",
];
/// 官方 APK 7.5.1.32 的 manifest 版本身份（aapt2 badging 实测）。
const OFFICIAL_PASSPORT_VERSION_CODE: &str = "75132";
const OFFICIAL_PASSPORT_VERSION_NAME: &str = "7.5.1.32";
/// 官方 7.5.1.32 classes27 `com.bytedance.sdk.account.impl.x.d` 写入的
/// `passport-sdk-version` 常量（dex 立即数 0x004d143f = 5051455）。
const OFFICIAL_PASSPORT_SDK_VERSION: &str = "5051455";
/// jackotom/fqnovel 参考实现使用的版本与 passport SDK 版本。
const REFERENCE_PASSPORT_VERSION_CODE: &str = "73932";
const REFERENCE_PASSPORT_VERSION_NAME: &str = "7.3.9.32";
const REFERENCE_PASSPORT_SDK_VERSION: &str = "5051452";
/// hongguo-player v1.2.4 非大陆登录通道：固定 passport 域名与版本身份。
/// 参考 aston314/hongguo-tv `passport_international.go` / `passport_client.go`
/// 对实际 macOS 包的指令级还原。
const PLAYER_PASSPORT_ORIGIN: &str = "https://api5-normal-lq.fqnovel.com";
const PLAYER_PASSPORT_UA: &str = "com.phoenix.read/73532 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)";
const PLAYER_PASSPORT_VERSION_CODE: &str = "73532";
const PLAYER_PASSPORT_VERSION_NAME: &str = "7.3.5.32";
const PLAYER_PASSPORT_SDK_VERSION: &str = "5051452";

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

/// hongguo-player v1.2.4 的境外 `mobileWithCode/formatLocal` 线上格式：
/// 内部身份保持紧凑 E.164，只有 passport form 的 mobile 在 XOR 前按地区最大
/// 长度分组并以空格连接。例：`+85366123456` → `+8536612 3456`。
pub fn passport_wire_mobile(mobile: &str) -> String {
    let Some(digits) = mobile.strip_prefix('+') else {
        return mobile.to_string();
    };
    if digits.starts_with("86") {
        return mobile.to_string();
    }
    const REGIONS: [(&str, usize); 13] = [
        ("971", 9),
        ("852", 8),
        ("853", 8),
        ("855", 8),
        ("886", 10),
        ("60", 10),
        ("62", 13),
        ("63", 10),
        ("65", 8),
        ("81", 11),
        ("82", 11),
        ("84", 10),
        ("95", 10),
    ];
    let Some((code, max)) = REGIONS
        .iter()
        .find(|(code, _)| digits.starts_with(code))
        .copied()
    else {
        return mobile.to_string();
    };
    let local = &digits[code.len()..];
    let widths: Vec<usize> = match max {
        10 => vec![3, 4, 3],
        11 => vec![3, 4, 4],
        _ if max % 4 == 0 => vec![4; max / 4],
        _ => vec![3; max.div_ceil(3)],
    };
    let mut groups = Vec::new();
    let mut rest = local;
    for width in widths {
        if rest.is_empty() {
            break;
        }
        let take = width.min(rest.len());
        let (head, tail) = rest.split_at(take);
        groups.push(head);
        rest = tail;
    }
    if !rest.is_empty() {
        groups.push(rest);
    }
    format!("+{code}{}", groups.join(" "))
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

/// 境外 passport 登录会话（独立 Cookie jar，不能注入播放设备 Cookie）。
#[derive(Default)]
struct OverseasSession {
    normal_session_id: String,
    cold_start_session_id: String,
    csrf: String,
    token: String,
    cookies: Vec<(String, String)>,
}

fn overseas_session() -> &'static Mutex<OverseasSession> {
    static SESSION: OnceLock<Mutex<OverseasSession>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(OverseasSession::default()))
}

fn is_uuid_v4(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    while out.len() < bytes * 2 {
        out.push_str(&format!("{:08x}", rand::random::<u32>()));
    }
    out.truncate(bytes * 2);
    out
}

fn random_uuid() -> String {
    // 与参考实现的 `crypto.randomUUID()` 一致：RFC 4122 v4（版本位 4、变体位 10xx）。
    let mut bytes: [u8; 16] = rand::random();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn passport_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let ch = byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '*') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn sorted_query(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(k, v)| format!("{}={}", passport_encode(k), passport_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// hongguo-player v1.2.4 的非大陆 mode 4 信封：
/// - query 固定 73532 设备表 + 注册身份 iid/device_id/cdid/openudid + _rticket；
/// - body 只放业务 form，不含设备表、ts 或 session id；
/// - 头为标准 RC4 Gorgon + Argus/Ladon/Helios，无 Medusa、无 CSRF 头。
fn signed_player_passport_request(
    env: &ApiEnv,
    api_path: &str,
    form: &[(String, String)],
    cookie: &str,
    token: &str,
    store_region: &str,
    now_ms: u64,
) -> AppResult<(String, String, String, u64, u32)> {
    let khronos = (now_ms / 1000) as u32;
    let mut chosen = None;
    for n in 0..256_u64 {
        let request_ticket = now_ms + n;
        let mut query_map = BTreeMap::new();
        for (k, v) in [
            ("ac", "wifi"),
            ("aid", "8662"),
            ("app_name", "novelread"),
            ("channel", "update_64"),
            ("device_brand", "Redmi"),
            ("device_id", env.device.get("device_id")),
            ("device_platform", "android"),
            ("device_type", "25053RT47C"),
            ("dpi", "520"),
            ("iid", env.device.get("iid")),
            ("language", "zh"),
            ("manifest_version_code", PLAYER_PASSPORT_VERSION_CODE),
            ("os", "android"),
            ("os_api", "36"),
            ("os_version", "16"),
            ("resolution", "1280*2772"),
            ("ssmix", "a"),
            ("update_version_code", PLAYER_PASSPORT_VERSION_CODE),
            ("version_code", PLAYER_PASSPORT_VERSION_CODE),
            ("version_name", PLAYER_PASSPORT_VERSION_NAME),
        ] {
            query_map.insert(k.to_string(), v.to_string());
        }
        for key in ["cdid", "openudid"] {
            let value = env.device.get(key);
            if !value.is_empty() {
                query_map.insert(key.to_string(), value.to_string());
            }
        }
        query_map.insert("_rticket".into(), request_ticket.to_string());
        let query = sorted_query(&query_map);
        let mut body_map = BTreeMap::new();
        for (k, v) in form {
            body_map.insert(k.clone(), v.clone());
        }
        let body = sorted_query(&body_map);
        let q_hash = sm3(query.as_bytes());
        let body_md5 = md5_raw(body.as_bytes());
        let ts = le32(khronos);
        if branch_of(&q_hash, &body_md5, &ts) == 0 {
            chosen = Some((query, body, request_ticket));
            break;
        }
    }
    let Some((query, body, request_ticket)) = chosen else {
        return Err(AppError::Auth("无法生成境外登录请求签名".into()));
    };
    let url = format!("{PLAYER_PASSPORT_ORIGIN}{api_path}?{query}");
    let random: [u8; 14] = rand::random();
    let gorgon_nonce = u16::from_le_bytes([random[0], random[1]]);
    let helios_nonce = u32::from_le_bytes([random[2], random[3], random[4], random[5]]);
    let trace = format!("{:08x}10{}", now_ms as u32, hex::encode(&random[6..]));
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut headers = vec![
        ("X-Khronos".into(), khronos.to_string()),
        ("X-SS-Req-Ticket".into(), request_ticket.to_string()),
        ("X-Argus".into(), b64.encode(le32(khronos))),
        ("X-Ladon".into(), b64.encode(be32(khronos))),
        (
            "X-Helios".into(),
            hongguo_signer::helios::assemble_helios(khronos, helios_nonce),
        ),
        (
            "X-Gorgon".into(),
            hongguo_signer::xgorgon::x_gorgon_international(
                &query,
                Some(body.as_bytes()),
                khronos,
                gorgon_nonce,
            ),
        ),
        (
            "X-TT-Trace-Id".into(),
            format!("00-{trace}-{}-01", &trace[..16]),
        ),
        (
            "X-SS-STUB".into(),
            hongguo_signer::primitives::md5_hex_upper(body.as_bytes()),
        ),
        ("User-Agent".into(), PLAYER_PASSPORT_UA.into()),
        ("Accept".into(), "application/json".into()),
        ("X-XS-From-Web".into(), "0".into()),
        ("Sdk-Version".into(), "2".into()),
        (
            "Passport-Sdk-Version".into(),
            PLAYER_PASSPORT_SDK_VERSION.into(),
        ),
        ("X-SS-DP".into(), "8662".into()),
        (
            "X-Tt-Store-Region".into(),
            if store_region.is_empty() {
                "cn".into()
            } else {
                store_region.to_string()
            },
        ),
        ("X-Tt-Store-Region-Src".into(), "did".into()),
        ("X-Vc-Bdturing-Sdk-Version".into(), "4.0.3.cn".into()),
        ("Lc".into(), "101".into()),
        ("Content-Type".into(), FORM_CONTENT_TYPE.into()),
    ];
    if !token.is_empty() {
        headers.push(("X-Tt-Token".into(), token.to_string()));
    }
    if !cookie.is_empty() {
        headers.push(("Cookie".into(), cookie.to_string()));
    }
    Ok((
        url,
        body,
        headers_to_header_string(headers),
        request_ticket,
        khronos,
    ))
}

#[derive(Debug, Clone)]
struct PassportDevice {
    fields: BTreeMap<String, String>,
    ua: String,
    manufacturer: String,
    passport_sdk_version: String,
    fingerprint_found: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PassportProtoProfile {
    device_id: String,
    model: String,
    brand: String,
    manufacturer: String,
    os_version: String,
    os_api: i64,
}

impl PassportDevice {
    fn proto_profile(&self) -> PassportProtoProfile {
        let field = |key: &str| self.fields.get(key).cloned().unwrap_or_default();
        PassportProtoProfile {
            device_id: field("device_id"),
            model: field("device_type"),
            brand: field("device_brand"),
            manufacturer: self.manufacturer.clone(),
            os_version: field("os_version"),
            os_api: field("os_api").parse().unwrap_or(36),
        }
    }

    /// 官方 `security.snssdk.com` 通道使用 7.5.1.32 的版本身份与 passport SDK
    /// 5051455；jackotom/fqnovel 备选仍保留 73932 + 5051452 的参考身份。
    fn with_official_app_version(&self) -> Self {
        let mut official = self.clone();
        for (key, value) in [
            ("version_code", OFFICIAL_PASSPORT_VERSION_CODE),
            ("version_name", OFFICIAL_PASSPORT_VERSION_NAME),
            ("manifest_version_code", OFFICIAL_PASSPORT_VERSION_CODE),
            ("update_version_code", OFFICIAL_PASSPORT_VERSION_CODE),
            ("pv_player", OFFICIAL_PASSPORT_VERSION_CODE),
        ] {
            official.fields.insert(key.to_string(), value.to_string());
        }
        official.ua = official.ua.replacen(
            &format!("com.phoenix.read/{REFERENCE_PASSPORT_VERSION_CODE}"),
            &format!("com.phoenix.read/{OFFICIAL_PASSPORT_VERSION_CODE}"),
            1,
        );
        official.passport_sdk_version = OFFICIAL_PASSPORT_SDK_VERSION.to_string();
        official
    }
}

fn nonempty_or(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_string()
    } else {
        value.to_string()
    }
}

fn passport_build_from_ua(ua: &str) -> String {
    ua.split("Build/")
        .nth(1)
        .and_then(|rest| rest.split([';', ' ']).next())
        .unwrap_or("")
        .to_string()
}

fn passport_device(env: &ApiEnv) -> AppResult<PassportDevice> {
    let iid = env.device.get("iid");
    let device_id = env.device.get("device_id");
    let cdid = env.device.get("cdid");
    let numeric = |value: &str| {
        !value.is_empty()
            && value.len() <= 30
            && value.bytes().all(|b| b.is_ascii_digit())
            && value.bytes().any(|b| b != b'0')
    };
    let cdid_ok = cdid.len() == 36 && cdid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !numeric(iid) || !numeric(device_id) || !cdid_ok {
        return Err(AppError::Auth("账号设备身份无效".into()));
    }

    // 优先取 env.device 里注册时落下的真实档案；manufacturer/build/rom_version 等
    // 未直接落入 DeviceProfile 的字段，用同机型的注册指纹池补齐。不能再用固定的
    // Redmi 25053RT47C 冒充注册身份，否则 iid/device_id/cdid 与 profile 不同源。
    let stored_model = env.device.get("device_type");
    let fp = hongguo_signer::device::REGISTER_FINGERPRINTS
        .iter()
        .find(|fingerprint| fingerprint.model == stored_model);
    let model = nonempty_or(stored_model, fp.map(|f| f.model).unwrap_or("25053RT47C"));
    let brand = nonempty_or(
        env.device.get("device_brand"),
        fp.map(|f| f.brand).unwrap_or("Redmi"),
    );
    let manufacturer_fallback = fp
        .map(|f| f.manufacturer)
        .unwrap_or(brand.as_str())
        .to_string();
    let manufacturer = nonempty_or(
        env.device.get("device_manufacturer"),
        &manufacturer_fallback,
    );
    let os_fallback = fp.map(|f| f.os).unwrap_or("16").to_string();
    let os_version = nonempty_or(env.device.get("os_version"), &os_fallback);
    let api_fallback = fp.map(|f| f.api).unwrap_or("36").to_string();
    let os_api = nonempty_or(env.device.get("os_api"), &api_fallback);
    let dpi_fallback = fp
        .map(|f| f.dpi.to_string())
        .unwrap_or_else(|| "520".into());
    let dpi = nonempty_or(env.device.get("dpi"), &dpi_fallback);
    let resolution = nonempty_or(
        env.device.get("resolution"),
        fp.map(|f| f.resolution).unwrap_or("1280*2772"),
    );
    let rom_version = nonempty_or(
        env.device.get("rom_version"),
        fp.map(|f| f.rom_version).unwrap_or("unknown"),
    );
    let parsed_build = passport_build_from_ua(env.device.user_agent());
    let fp_build = fp.map(|f| f.build).unwrap_or(parsed_build.as_str());
    let build = nonempty_or(
        env.device.get("build"),
        if fp_build.is_empty() {
            "unknown"
        } else {
            fp_build
        },
    );

    let mut map = BTreeMap::new();
    for (key, value) in [
        ("ac", "wifi"),
        ("channel", "update_64"),
        ("aid", "8662"),
        ("app_name", "novelread"),
        ("version_code", REFERENCE_PASSPORT_VERSION_CODE),
        ("version_name", REFERENCE_PASSPORT_VERSION_NAME),
        ("device_platform", "android"),
        ("os", "android"),
        ("ssmix", "a"),
        ("language", "zh"),
        ("manifest_version_code", REFERENCE_PASSPORT_VERSION_CODE),
        ("update_version_code", REFERENCE_PASSPORT_VERSION_CODE),
        ("host_abi", "arm64-v8a"),
        ("dragon_device_type", "phone"),
        ("pv_player", REFERENCE_PASSPORT_VERSION_CODE),
        ("compliance_status", "0"),
        ("need_personal_recommend", "1"),
        ("player_so_load", "1"),
        ("is_android_pad_screen", "0"),
    ] {
        map.insert(key.to_string(), value.to_string());
    }
    for (key, value) in [
        ("device_type", model.as_str()),
        ("device_brand", brand.as_str()),
        ("os_api", os_api.as_str()),
        ("os_version", os_version.as_str()),
        ("resolution", resolution.as_str()),
        ("dpi", dpi.as_str()),
        ("rom_version", rom_version.as_str()),
        ("iid", iid),
        ("device_id", device_id),
        ("cdid", cdid),
    ] {
        map.insert(key.to_string(), value.to_string());
    }
    let ua = format!(
        "com.phoenix.read/{REFERENCE_PASSPORT_VERSION_CODE} (Linux; U; Android {os_version}; zh_CN; {model}; Build/{build})"
    );
    Ok(PassportDevice {
        fields: map,
        ua,
        manufacturer,
        passport_sdk_version: REFERENCE_PASSPORT_SDK_VERSION.to_string(),
        fingerprint_found: fp.is_some(),
    })
}

/// 官方 passport `buildMedusa(..., appDevice)` 在参考实现里落到固定默认机型；
/// 这里必须使用与注册身份一致的机型档案，否则解出的设备指纹与 device_id/iid/cdid
/// 的注册来源不一致。其余进程/protobuf 字段保持参考实现原样。
fn passport_process_nonce() -> &'static str {
    static NONCE: OnceLock<String> = OnceLock::new();
    NONCE.get_or_init(|| {
        let mut bytes = [0u8; 18];
        bytes[..16].copy_from_slice(&rand::random::<u128>().to_be_bytes());
        bytes[16..].copy_from_slice(&rand::random::<u16>().to_be_bytes());
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    })
}

fn passport_default_proto(device: &PassportDevice) -> Vec<u8> {
    static STARTED: OnceLock<i64> = OnceLock::new();
    let started = *STARTED.get_or_init(|| chrono::Utc::now().timestamp_millis());
    passport_default_proto_with(&device.proto_profile(), passport_process_nonce(), started)
}

fn passport_default_proto_with(
    profile: &PassportProtoProfile,
    nonce: &str,
    started: i64,
) -> Vec<u8> {
    use hongguo_signer::protobuf::{FieldType, FieldValue, proto};
    proto(&[
        (1, FieldValue::SInt(1), FieldType::SInt),
        (2, FieldValue::SInt(2), FieldType::SInt),
        (3, FieldValue::Str("8662".into()), FieldType::Str),
        (
            4,
            FieldValue::Str(profile.device_id.clone()),
            FieldType::Str,
        ),
        (5, FieldValue::Str(nonce.to_string()), FieldType::Str),
        (6, FieldValue::Str("!noperm!".into()), FieldType::Str),
        (7, FieldValue::SInt(-888_888), FieldType::SInt),
        (8, FieldValue::SInt(-888_888), FieldType::SInt),
        (9, FieldValue::SInt(3), FieldType::SInt),
        (10, FieldValue::SInt(-888_888), FieldType::SInt),
        (11, FieldValue::Str("!notset!".into()), FieldType::Str),
        (
            12,
            FieldValue::Str("Asia/Shanghai,8".into()),
            FieldType::Str,
        ),
        (13, FieldValue::Str("zh_CN".into()), FieldType::Str),
        (14, FieldValue::SInt(4), FieldType::SInt),
        (16, FieldValue::Float(0.0), FieldType::Float),
        (17, FieldValue::Float(0.0), FieldType::Float),
        (18, FieldValue::Float(0.0), FieldType::Float),
        (19, FieldValue::Float(0.0), FieldType::Float),
        (20, FieldValue::Float(0.0), FieldType::Float),
        (21, FieldValue::Float(0.0), FieldType::Float),
        (
            22,
            FieldValue::Str(profile.os_version.clone()),
            FieldType::Str,
        ),
        (23, FieldValue::SInt(41), FieldType::SInt),
        (24, FieldValue::SInt(profile.os_api), FieldType::SInt),
        (25, FieldValue::SInt(started), FieldType::SInt),
        (26, FieldValue::SInt(started), FieldType::SInt),
        (27, FieldValue::SInt(started), FieldType::SInt),
        (28, FieldValue::SInt(started), FieldType::SInt),
        (29, FieldValue::SInt(-1), FieldType::SInt),
        (30, FieldValue::Str(profile.model.clone()), FieldType::Str),
        (31, FieldValue::Str(profile.brand.clone()), FieldType::Str),
        (32, FieldValue::Str(profile.model.clone()), FieldType::Str),
        (33, FieldValue::Str(profile.model.clone()), FieldType::Str),
        (
            34,
            FieldValue::Str(profile.manufacturer.clone()),
            FieldType::Str,
        ),
        (35, FieldValue::Str(profile.brand.clone()), FieldType::Str),
        (36, FieldValue::Str(profile.brand.clone()), FieldType::Str),
        (38, FieldValue::SInt(31), FieldType::SInt),
    ])
}

/// 构造 passport 境外通道请求（form body + 独立签名信封），按参考 JS 的
/// `signedPassportRequest` 移植。签名后不允许再修改 URL/body。
struct PassportEnvelope<'a> {
    normal_session_id: &'a str,
    cold_start_session_id: &'a str,
    csrf: &'a str,
    token: &'a str,
    cookie: &'a str,
}

fn signed_passport_request(
    host: &str,
    api_path: &str,
    device: &PassportDevice,
    form: &[(String, String)],
    envelope: &PassportEnvelope<'_>,
    now_ms: u64,
) -> AppResult<(String, String, String, u64, u32)> {
    let khronos = (now_ms / 1000) as u32;
    let mut chosen = None;
    for n in 0..256_u64 {
        let request_ticket = now_ms + n;
        let mut query_map = device.fields.clone();
        for (k, v) in [
            ("_rticket", request_ticket.to_string()),
            ("ts", khronos.to_string()),
            ("use_new_token_expire_rule", "true".to_string()),
            ("cronet_version", "8d40f833_2026-03-03".to_string()),
            ("ttnet_version", "4.2.243.31-douyin".to_string()),
            ("use_store_region_cookie", "1".to_string()),
        ] {
            query_map.insert(k.to_string(), v);
        }
        query_map.insert(
            "passport-sdk-version".into(),
            device.passport_sdk_version.clone(),
        );
        let mut body_map = device.fields.clone();
        body_map.insert("_rticket".into(), request_ticket.to_string());
        body_map.insert("ts".into(), khronos.to_string());
        body_map.insert(
            "normal_session_id".into(),
            envelope.normal_session_id.to_string(),
        );
        body_map.insert(
            "cold_start_session_id".into(),
            envelope.cold_start_session_id.to_string(),
        );
        for (k, v) in form {
            body_map.insert(k.clone(), v.clone());
        }
        let query = sorted_query(&query_map);
        let body = sorted_query(&body_map);
        let url = format!("{host}{api_path}?{query}");
        let q_hash = sm3(query.as_bytes());
        let body_md5 = md5_raw(body.as_bytes());
        let ts = le32(khronos);
        if branch_of(&q_hash, &body_md5, &ts) == 0 {
            chosen = Some((url, query, body, request_ticket));
            break;
        }
    }
    let Some((url, query, body, request_ticket)) = chosen else {
        return Err(AppError::Auth("无法生成登录请求签名".into()));
    };
    let b64 = base64::engine::general_purpose::STANDARD;
    let random = rand::random::<u16>() as u32;
    let trace = format!("00-{}-{}-01", random_hex(16), random_hex(8));
    let mut headers = vec![
        ("User-Agent".to_string(), device.ua.clone()),
        (
            "Accept".into(),
            "application/json; charset=utf-8,application/x-protobuf".into(),
        ),
        ("x-ss-dp".into(), "8662".into()),
        ("x-ss-req-ticket".into(), request_ticket.to_string()),
        ("x-tt-request-tag".into(), "t=0;n=1".into()),
        ("x-tt-trace-id".into(), trace),
        (
            "passport-sdk-version".into(),
            device.passport_sdk_version.clone(),
        ),
        ("sdk-version".into(), "2".into()),
        ("x-xs-from-web".into(), "0".into()),
        ("x-vc-bdturing-sdk-version".into(), "4.0.3.cn".into()),
        ("lc".into(), "101".into()),
        ("x-tt-store-region".into(), "cn".into()),
        ("x-tt-store-region-src".into(), "did".into()),
        ("x-khronos".into(), khronos.to_string()),
        ("x-ladon".into(), b64.encode(be32(khronos))),
        ("x-argus".into(), b64.encode(le32(khronos))),
        (
            "x-gorgon".into(),
            hongguo_signer::xgorgon::x_gorgon(&query, Some(body.as_bytes()), khronos, random),
        ),
        ("x-helios".into(), hongguo_signer::helios(khronos)),
        (
            "x-medusa".into(),
            hongguo_signer::medusa::build_medusa_with_proto(
                &url,
                Some(body.as_bytes()),
                khronos,
                device
                    .fields
                    .get("device_id")
                    .map(String::as_str)
                    .unwrap_or(""),
                device
                    .fields
                    .get("version_name")
                    .map(String::as_str)
                    .unwrap_or("7.3.9.32"),
                passport_default_proto(device),
                passport_process_nonce(),
                hongguo_signer::medusa::MedusaEntropy::draw(),
            ),
        ),
        ("x-tt-dt".into(), String::new()),
        ("Content-Type".into(), FORM_CONTENT_TYPE.to_string()),
        (
            "x-ss-stub".into(),
            hongguo_signer::primitives::md5_hex_upper(body.as_bytes()),
        ),
    ];
    if !envelope.csrf.is_empty() {
        headers.push(("x-tt-passport-csrf-token".into(), envelope.csrf.to_string()));
    }
    if !envelope.token.is_empty() {
        headers.push(("x-tt-token".into(), envelope.token.to_string()));
    }
    if !envelope.cookie.is_empty() {
        headers.push(("Cookie".into(), envelope.cookie.to_string()));
    }
    Ok((
        url,
        body,
        headers_to_header_string(headers),
        request_ticket,
        khronos,
    ))
}

fn headers_to_header_string(headers: Vec<(String, String)>) -> String {
    headers
        .into_iter()
        .map(|(k, v)| format!("{k}\x1f{v}"))
        .collect::<Vec<_>>()
        .join("\x1e")
}

fn headers_from_header_string(raw: &str) -> impl Iterator<Item = (&str, &str)> {
    raw.split('\x1e').filter_map(|entry| {
        let (k, v) = entry.split_once('\x1f')?;
        Some((k, v))
    })
}

/// 把签名信封里的 headers 重排成 Node axios 实际发出的线上顺序：
/// axios 先放 Accept / Content-Type / User-Agent，再按传入顺序放其余业务头。
fn ordered_passport_transport_headers(raw: &str) -> Vec<(&str, &str)> {
    let pairs: Vec<(&str, &str)> = headers_from_header_string(raw).collect();
    let mut ordered = Vec::with_capacity(pairs.len());
    for key in ["Accept", "Content-Type", "User-Agent"] {
        if let Some((k, v)) = pairs.iter().find(|(k, _)| *k == key) {
            ordered.push((*k, *v));
        }
    }
    for (k, v) in pairs {
        if !matches!(k, "Accept" | "Content-Type" | "User-Agent") {
            ordered.push((k, v));
        }
    }
    ordered
}

/// 组装 passport 实际发送的请求：业务头按 axios 线上顺序排列，显式补齐
/// Content-Length / Accept-Encoding / Host / Connection，body 字节与签名时完全一致。
fn passport_http_request(
    client: &reqwest::Client,
    url: &str,
    body: String,
    headers_raw: &str,
) -> reqwest::RequestBuilder {
    let body_len = body.len();
    let mut req = client.post(url).body(body);
    for (k, v) in ordered_passport_transport_headers(headers_raw) {
        req = req.header(k, v);
    }
    let host = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .unwrap_or("");
    req.header("Content-Length", body_len.to_string())
        .header("Accept-Encoding", "gzip, compress, deflate, br")
        .header("Host", host)
        .header("Connection", "keep-alive")
}

fn absorb_cookie(session: &mut OverseasSession, set_cookies: &[String]) {
    for line in set_cookies {
        let Some(pair) = line.split(';').next() else {
            continue;
        };
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if k.is_empty() {
            continue;
        }
        if let Some(slot) = session.cookies.iter_mut().find(|(name, _)| name == k) {
            slot.1 = v.to_string();
        } else {
            session.cookies.push((k.to_string(), v.to_string()));
        }
    }
}

fn cookie_header(session: &OverseasSession) -> String {
    session
        .cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 境外 passport POST：独立 Cookie jar、随机 CSRF、x-tt-token 跟随。
async fn passport_post(
    env: &ApiEnv,
    api_path: &str,
    form: &[(String, String)],
    reset_cookies: bool,
) -> AppResult<ApiCallResponse> {
    let device = passport_device(env)?;
    {
        let iid = env.device.get("iid");
        let device_id = env.device.get("device_id");
        let cdid = env.device.get("cdid");
        let registered_model = env.device.get("device_type");
        let registered_brand = env.device.get("device_brand");
        let passport_model = device
            .fields
            .get("device_type")
            .map(String::as_str)
            .unwrap_or("");
        let passport_brand = device
            .fields
            .get("device_brand")
            .map(String::as_str)
            .unwrap_or("");
        let profile_matches =
            passport_model == registered_model && passport_brand == registered_brand;
        log::warn!(
            "[Login][passport] identity iid_len={} device_id_len={} cdid_len={} cdid_uuid_v4={} registered_device_type={registered_model} registered_device_brand={registered_brand} passport_device_type={passport_model} passport_device_brand={passport_brand} profile_matches={profile_matches} fingerprint_found={} passport_ua={:?}",
            iid.len(),
            device_id.len(),
            cdid.len(),
            is_uuid_v4(cdid),
            device.fingerprint_found,
            device.ua,
        );
    }
    let snapshot = {
        let mut session = overseas_session()
            .lock()
            .map_err(|_| AppError::Internal("passport 会话锁失败".into()))?;
        if session.normal_session_id.is_empty() {
            session.normal_session_id = random_uuid();
            session.cold_start_session_id = random_uuid();
        }
        if reset_cookies {
            session.cookies.clear();
            session.token.clear();
            session.csrf.clear();
        }
        if session.csrf.is_empty() {
            let csrf = random_hex(16);
            session.csrf = csrf.clone();
            session
                .cookies
                .push(("passport_csrf_token".into(), csrf.clone()));
            session
                .cookies
                .push(("passport_csrf_token_default".into(), csrf));
        }
        (
            session.normal_session_id.clone(),
            session.cold_start_session_id.clone(),
            session.csrf.clone(),
            session.token.clone(),
            cookie_header(&session),
        )
    };
    let (normal, cold, csrf, token, cookie) = snapshot;
    let mut last_error = None;
    let last_host = PASSPORT_OVERSEAS_FALLBACKS.len() - 1;
    for (host_index, host) in PASSPORT_OVERSEAS_FALLBACKS.iter().enumerate() {
        let official_channel = *host == PASSPORT_OVERSEAS_FALLBACKS[0];
        let request_device = if official_channel {
            device.with_official_app_version()
        } else {
            device.clone()
        };
        let (url, body, headers_raw, ticket, khronos) = signed_passport_request(
            host,
            api_path,
            &request_device,
            form,
            &PassportEnvelope {
                normal_session_id: &normal,
                cold_start_session_id: &cold,
                csrf: &csrf,
                token: &token,
                cookie: &cookie,
            },
            chrono::Utc::now().timestamp_millis().max(0) as u64,
        )?;
        let header_pairs: Vec<(&str, &str)> = headers_from_header_string(&headers_raw).collect();
        let header_names: Vec<&str> = header_pairs.iter().map(|(k, _)| *k).collect();
        let ss_stub = header_pairs
            .iter()
            .find(|(k, _)| *k == "x-ss-stub")
            .map(|(_, v)| *v)
            .unwrap_or("");
        let query_fields: Vec<&str> = url
            .split_once('?')
            .map(|(_, q)| q)
            .unwrap_or("")
            .split('&')
            .filter_map(|pair| pair.split_once('=').map(|(k, _)| k))
            .collect();
        let body_fields: Vec<&str> = body
            .split('&')
            .filter_map(|pair| pair.split_once('=').map(|(k, _)| k))
            .collect();
        log::warn!(
            "[Login][passport] request host={host} path={api_path} branch=0 version_code={} version_name={} passport_sdk_version={} khronos={khronos} ticket={ticket} query_len={} body_len={} query_fields={query_fields:?} body_fields={body_fields:?} headers={header_names:?} ss_stub={ss_stub} csrf_present={} token_present={} cookie_pairs={}",
            request_device
                .fields
                .get("version_code")
                .map(String::as_str)
                .unwrap_or(""),
            request_device
                .fields
                .get("version_name")
                .map(String::as_str)
                .unwrap_or(""),
            request_device.passport_sdk_version,
            url.len(),
            body.len(),
            !csrf.is_empty(),
            !token.is_empty(),
            cookie.split(';').filter(|p| !p.trim().is_empty()).count(),
        );
        let client = build_passport_client(&env.proxy)?;
        let req = passport_http_request(&client, &url, body, &headers_raw);
        let response = match req.send().await {
            Ok(response) => response,
            Err(error) => {
                let error = error.without_url();
                log::warn!(
                    "[Login][passport] host={host} path={api_path} transport_error={}",
                    error
                );
                last_error = Some(AppError::Network(error.to_string()));
                continue;
            }
        };
        let status = response.status();
        if !status.is_success() {
            log::warn!(
                "[Login][passport] host={host} path={api_path} status={} non_2xx",
                status.as_u16()
            );
            last_error = Some(AppError::Auth(format!(
                "登录服务暂不可用（HTTP {status}），请稍后重试"
            )));
            continue;
        }
        let set_cookies: Vec<String> = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_string))
            .collect();
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(k, v)| {
                v.to_str()
                    .ok()
                    .map(|v| (k.as_str().to_ascii_lowercase(), v.to_string()))
            })
            .collect();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| AppError::Network(error.without_url().to_string()))?
            .to_vec();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let error_code = parsed
            .pointer("/data/error_code")
            .or_else(|| parsed.get("error_code"))
            .and_then(Value::as_i64);
        let description = parsed
            .pointer("/data/description")
            .or_else(|| parsed.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let description: String = description.chars().take(160).collect();
        log::warn!(
            "[Login][passport] host={host} path={api_path} status={} bytes={} error_code={error_code:?} description={description:?}",
            status.as_u16(),
            bytes.len()
        );
        // 官方 host 优先；若仍只返回错误码 7（客户端指纹软拒），再按阶梯尝试
        // jackotom/fqnovel 备选；其余业务错误不轮换，避免无意义放大请求。
        if error_code == Some(7) && host_index < last_host {
            log::warn!(
                "[Login][passport] host={host} path={api_path} error_code=7 try_next_host=true"
            );
            continue;
        }
        let next_token = headers
            .iter()
            .find(|(k, _)| k == "x-tt-token")
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty() && v.len() <= 8192);
        {
            let mut session = overseas_session()
                .lock()
                .map_err(|_| AppError::Internal("passport 会话锁失败".into()))?;
            absorb_cookie(&mut session, &set_cookies);
            if let Some(token) = next_token {
                session.token = token;
            }
        }
        return Ok(ApiCallResponse {
            bytes,
            set_cookies,
            headers,
        });
    }
    Err(last_error.unwrap_or_else(|| AppError::Network("登录服务网络请求失败".into())))
}

/// 非大陆短信登录主通道：hongguo-player v1.2.4 mode 4。
/// 独立 Cookie jar 不预置 CSRF，不在 7 时轮换域名/身份。
async fn player_passport_post(
    env: &ApiEnv,
    api_path: &str,
    form: &[(String, String)],
    reset_cookies: bool,
) -> AppResult<ApiCallResponse> {
    let snapshot = {
        let mut session = overseas_session()
            .lock()
            .map_err(|_| AppError::Internal("passport 会话锁失败".into()))?;
        if reset_cookies {
            session.cookies.clear();
            session.token.clear();
            session.csrf.clear();
        }
        let store_region = session
            .cookies
            .iter()
            .find(|(name, _)| name == "store-region")
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| "cn".into());
        (cookie_header(&session), session.token.clone(), store_region)
    };
    let (cookie, token, store_region) = snapshot;
    let (url, body, headers_raw, ticket, khronos) = signed_player_passport_request(
        env,
        api_path,
        form,
        &cookie,
        &token,
        &store_region,
        chrono::Utc::now().timestamp_millis().max(0) as u64,
    )?;
    let header_pairs: Vec<(&str, &str)> = headers_from_header_string(&headers_raw).collect();
    let header_names: Vec<&str> = header_pairs.iter().map(|(k, _)| *k).collect();
    let query_fields: Vec<&str> = url
        .split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("")
        .split('&')
        .filter_map(|pair| pair.split_once('=').map(|(k, _)| k))
        .collect();
    let body_fields: Vec<&str> = body
        .split('&')
        .filter_map(|pair| pair.split_once('=').map(|(k, _)| k))
        .collect();
    log::warn!(
        "[Login][passport][mode4] request host={PLAYER_PASSPORT_ORIGIN} path={api_path} branch=0 version_code={PLAYER_PASSPORT_VERSION_CODE} version_name={PLAYER_PASSPORT_VERSION_NAME} passport_sdk_version={PLAYER_PASSPORT_SDK_VERSION} khronos={khronos} ticket={ticket} query_fields={query_fields:?} body_fields={body_fields:?} headers={header_names:?} cookie_pairs={} token_present={}",
        cookie.split(';').filter(|p| !p.trim().is_empty()).count(),
        !token.is_empty(),
    );
    let client = build_passport_client(&env.proxy)?;
    let req = passport_http_request(&client, &url, body, &headers_raw);
    let response = req.send().await.map_err(|error| {
        let error = error.without_url();
        log::warn!(
            "[Login][passport][mode4] host={PLAYER_PASSPORT_ORIGIN} path={api_path} transport_error={error}"
        );
        AppError::Network(error.to_string())
    })?;
    let status = response.status();
    if !status.is_success() {
        log::warn!(
            "[Login][passport][mode4] host={PLAYER_PASSPORT_ORIGIN} path={api_path} status={} non_2xx",
            status.as_u16()
        );
        return Err(AppError::Auth(format!(
            "登录服务暂不可用（HTTP {status}），请稍后重试"
        )));
    }
    let set_cookies: Vec<String> = response
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_ascii_lowercase(), v.to_string()))
        })
        .collect();
    let bytes = response
        .bytes()
        .await
        .map_err(|error| AppError::Network(error.without_url().to_string()))?
        .to_vec();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let error_code = parsed
        .pointer("/data/error_code")
        .or_else(|| parsed.get("error_code"))
        .and_then(Value::as_i64);
    let description = parsed
        .pointer("/data/description")
        .or_else(|| parsed.get("description"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let description: String = description.chars().take(160).collect();
    log::warn!(
        "[Login][passport][mode4] host={PLAYER_PASSPORT_ORIGIN} path={api_path} status={} bytes={} error_code={error_code:?} description={description:?}",
        status.as_u16(),
        bytes.len()
    );
    let next_token = headers
        .iter()
        .find(|(k, _)| k == "x-tt-token")
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty() && v.len() <= 8192);
    {
        let mut session = overseas_session()
            .lock()
            .map_err(|_| AppError::Internal("passport 会话锁失败".into()))?;
        absorb_cookie(&mut session, &set_cookies);
        if let Some(token) = next_token {
            session.token = token;
        }
    }
    Ok(ApiCallResponse {
        bytes,
        set_cookies,
        headers,
    })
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

/// 境外发码触发平台人机校验时的用户指引。hongguo-player mode 4 正常会返回
/// 1105（滑动滑块进行验证），旧通道/部分环境返回 7；参考项目同样不在客户端
/// 内置 Turing WebView，而是引导用户到官方红果 App 完成滑块并取回验证码。
fn overseas_turing_guidance(v: &Value) -> Option<AppError> {
    let code = error_code_of(v);
    let data = v.get("data");
    let has_captcha = matches!(code, 7 | 1104 | 1105)
        || data.is_some_and(|data| {
            data.get("verify_center_decision_conf").is_some() || data.get("captcha").is_some()
        });
    if !has_captcha {
        return None;
    }
    let description = data
        .and_then(|data| data.get("description"))
        .or_else(|| v.get("description"))
        .and_then(Value::as_str)
        .unwrap_or(if code == 7 {
            "访问太频繁，请稍后再试"
        } else {
            "滑动滑块进行验证"
        });
    Some(AppError::Auth(format!(
        "发送验证码失败 {code}: {description}。平台要求完成人机验证（官方红果 App 会弹出 Turing 滑块）：请在同一手机号的红果官方 App 中同意协议并完成滑块，获取短信验证码后回到本应用继续登录"
    )))
}

/// 发送短信验证码。成功返回文案与 csrf 会话凭据；query 只放 SDK 常量，
/// 设备+业务字段全在 form body。
pub async fn send_sms_code(env: &ApiEnv, mobile: &str) -> AppResult<SendCodeOutcome> {
    let overseas = mobile.starts_with('+') && !mobile.starts_with("+86");
    if overseas {
        let form = vec![
            ("auto_read".into(), "0".into()),
            ("account_sdk_source".into(), "app".into()),
            ("passport_support_flow".into(), "captcha,verify".into()),
            ("unbind_exist".into(), "34".into()),
            ("mix_mode".into(), "1".into()),
            (
                "mobile".into(),
                encode_mobile(&passport_wire_mobile(mobile)),
            ),
            ("type".into(), xor05_hex("24")),
        ];
        let path = "/passport/mobile/send_code/v1/";
        let resp = match player_passport_post(env, path, &form, true).await {
            Ok(resp) => resp,
            Err(AppError::Network(_)) => passport_post(env, path, &form, true).await?,
            Err(error) => return Err(error),
        };
        let v: Value = serde_json::from_slice(&resp.bytes)
            .map_err(|e| AppError::Auth(format!("send_code 响应不是 JSON: {e}")))?;
        if let Some(guidance) = overseas_turing_guidance(&v) {
            let error_code = error_code_of(&v);
            log::warn!(
                "[Login][passport] risk_challenge=turing_required error_code={error_code} message=redirect_to_official_app"
            );
            return Err(guidance);
        }
        check_error(&v, "发送验证码失败")?;
        let data = v.get("data");
        let csrf_cookie = overseas_session()
            .lock()
            .map(|session| {
                session
                    .cookies
                    .iter()
                    .find(|(name, _)| name == "passport_csrf_token")
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        return Ok(SendCodeOutcome {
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
        });
    }
    let origin = PASSPORT_ORIGIN;
    let q = passport_sdk_query(true);
    let mut body = passport_device_form(env);
    // mix_mode=1：mobile 是 XOR hex 密文（配 0 服务端按明文解析，报 1003）
    body.push(("mobile".into(), encode_mobile(mobile)));
    body.push(("mix_mode".into(), "1".into()));
    body.push(("account_sdk_source".into(), "app".into()));
    body.push(("passport_support_flow".into(), "captcha,verify".into()));
    // +86 legacy 使用明文 type=3731；境外通道按官方/参考实现走 XOR("24")。
    body.push((
        "type".into(),
        if overseas {
            xor05_hex("24")
        } else {
            "3731".into()
        },
    ));
    // send_code 独有（官方原值；解绑上下文 flag + 自动阅读开关）
    body.push(("auto_read".into(), "0".into()));
    body.push(("unbind_exist".into(), "34".into()));
    let resp = api_call_full_response(
        origin,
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
    if mobile.starts_with('+') && !mobile.starts_with("+86") {
        let mut form = vec![
            ("account_sdk_source".into(), "app".into()),
            ("passport_support_flow".into(), "captcha,verify".into()),
            ("mix_mode".into(), "1".into()),
            (
                "mobile".into(),
                encode_mobile(&passport_wire_mobile(mobile)),
            ),
            ("code".into(), encode_code(code)),
        ];
        if let Some((tag, key)) = mfa {
            form.push(("passport_mfa_retry_tag".into(), tag.into()));
            form.push(("sms_code_key".into(), encode_code(key)));
        }
        let path = "/passport/mobile/sms_login/";
        let resp = match player_passport_post(env, path, &form, false).await {
            Ok(resp) => resp,
            Err(AppError::Network(_)) => passport_post(env, path, &form, false).await?,
            Err(error) => return Err(error),
        };
        let mut cookies = resp.set_cookies.clone();
        if let Ok(session) = overseas_session().lock() {
            for (name, value) in &session.cookies {
                let already = cookies.iter().any(|line| {
                    line.split(';')
                        .next()
                        .and_then(|pair| pair.split_once('='))
                        .is_some_and(|(k, _)| k.trim() == name)
                });
                if !already {
                    cookies.push(format!("{name}={value}"));
                }
            }
        }
        return parse_login_response(&resp.bytes, &cookies, &resp.headers);
    }
    let origin = PASSPORT_ORIGIN;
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
        origin,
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

#[cfg(test)]
mod passport_tests {
    use super::*;

    #[test]
    fn overseas_passport_request_matches_reference_js() {
        let env = ApiEnv {
            proxy: hongguo_common::model::ProxyConfig {
                mode: hongguo_common::model::settings::ProxyMode::Direct,
                url: String::new(),
            },
            device: hongguo_signer::device::DeviceProfile::from_owned_fields(
                vec![
                    ("iid".into(), "1234567890123456".into()),
                    ("device_id".into(), "1234567890123457".into()),
                    ("cdid".into(), "11111111-2222-3333-4444-555555555555".into()),
                    ("device_type".into(), "25053RT47C".into()),
                    ("device_brand".into(), "Redmi".into()),
                    ("device_manufacturer".into(), "Xiaomi".into()),
                    ("os_version".into(), "16".into()),
                    ("os_api".into(), "36".into()),
                    ("dpi".into(), "520".into()),
                    ("resolution".into(), "1280*2772".into()),
                    ("rom_version".into(), "W528JS release-keys".into()),
                    ("build".into(), "BP2A.250605.031.A3".into()),
                ],
                String::new(),
            ),
            cookie: None,
            x_tt_token: None,
        };
        let device = passport_device(&env).unwrap();
        let form = vec![
            ("auto_read".into(), "0".into()),
            ("account_sdk_source".into(), "app".into()),
            ("passport_support_flow".into(), "captcha,verify".into()),
            ("unbind_exist".into(), "34".into()),
            ("mix_mode".into(), "1".into()),
            ("mobile".into(), "6c370cb26f1e0e3e".into()),
            ("type".into(), "757e".into()),
        ];
        let envelope = PassportEnvelope {
            normal_session_id: "11111111-1111-1111-1111-111111111111",
            cold_start_session_id: "22222222-2222-2222-2222-222222222222",
            csrf: "csrftoken",
            token: "",
            cookie: "passport_csrf_token=csrftoken; passport_csrf_token_default=csrftoken",
        };
        let (url, body, headers_raw, ticket, khronos) = signed_passport_request(
            "https://api5-normal-sinfonlineb.fqnovel.com",
            "/passport/mobile/send_code/v1/",
            &device,
            &form,
            &envelope,
            1_798_520_000_000,
        )
        .unwrap();
        assert_eq!(ticket, 1_798_520_000_007);
        assert_eq!(khronos, 1_798_520_000);
        let expected_url = "https://api5-normal-sinfonlineb.fqnovel.com/passport/mobile/send_code/v1/?_rticket=1798520000007&ac=wifi&aid=8662&app_name=novelread&cdid=11111111-2222-3333-4444-555555555555&channel=update_64&compliance_status=0&cronet_version=8d40f833_2026-03-03&device_brand=Redmi&device_id=1234567890123457&device_platform=android&device_type=25053RT47C&dpi=520&dragon_device_type=phone&host_abi=arm64-v8a&iid=1234567890123456&is_android_pad_screen=0&language=zh&manifest_version_code=73932&need_personal_recommend=1&os=android&os_api=36&os_version=16&passport-sdk-version=5051452&player_so_load=1&pv_player=73932&resolution=1280*2772&rom_version=W528JS%20release-keys&ssmix=a&ts=1798520000&ttnet_version=4.2.243.31-douyin&update_version_code=73932&use_new_token_expire_rule=true&use_store_region_cookie=1&version_code=73932&version_name=7.3.9.32";
        let expected_body = "_rticket=1798520000007&ac=wifi&account_sdk_source=app&aid=8662&app_name=novelread&auto_read=0&cdid=11111111-2222-3333-4444-555555555555&channel=update_64&cold_start_session_id=22222222-2222-2222-2222-222222222222&compliance_status=0&device_brand=Redmi&device_id=1234567890123457&device_platform=android&device_type=25053RT47C&dpi=520&dragon_device_type=phone&host_abi=arm64-v8a&iid=1234567890123456&is_android_pad_screen=0&language=zh&manifest_version_code=73932&mix_mode=1&mobile=6c370cb26f1e0e3e&need_personal_recommend=1&normal_session_id=11111111-1111-1111-1111-111111111111&os=android&os_api=36&os_version=16&passport_support_flow=captcha%2Cverify&player_so_load=1&pv_player=73932&resolution=1280*2772&rom_version=W528JS%20release-keys&ssmix=a&ts=1798520000&type=757e&unbind_exist=34&update_version_code=73932&version_code=73932&version_name=7.3.9.32";
        assert_eq!(url, expected_url);
        assert_eq!(body, expected_body);
        let headers: Vec<(&str, &str)> = headers_from_header_string(&headers_raw).collect();
        assert!(headers.contains(&("x-khronos", "1798520000")));
        assert!(headers.contains(&("x-argus", "wDwzaw==")));
        assert!(headers.contains(&("x-ladon", "azM8wA==")));
        assert!(headers.contains(&("x-ss-stub", "79E31F1D952FCDC1E4AFD21F11177196")));
        // 与参考 JS headers 对象的键集合/顺序逐项一致（签名随机值不逐字节比较）。
        let names: Vec<&str> = headers.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            names,
            vec![
                "User-Agent",
                "Accept",
                "x-ss-dp",
                "x-ss-req-ticket",
                "x-tt-request-tag",
                "x-tt-trace-id",
                "passport-sdk-version",
                "sdk-version",
                "x-xs-from-web",
                "x-vc-bdturing-sdk-version",
                "lc",
                "x-tt-store-region",
                "x-tt-store-region-src",
                "x-khronos",
                "x-ladon",
                "x-argus",
                "x-gorgon",
                "x-helios",
                "x-medusa",
                "x-tt-dt",
                "Content-Type",
                "x-ss-stub",
                "x-tt-passport-csrf-token",
                "Cookie",
            ]
        );
        let header = |name: &str| {
            headers
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| *v)
                .unwrap_or("")
        };
        assert!(header("User-Agent").starts_with("com.phoenix.read/73932 "));
        assert_eq!(
            header("Accept"),
            "application/json; charset=utf-8,application/x-protobuf"
        );
        assert_eq!(header("x-ss-req-ticket"), "1798520000007");
        assert_eq!(header("passport-sdk-version"), "5051452");
        assert_eq!(header("sdk-version"), "2");
        assert_eq!(header("x-tt-store-region"), "cn");
        assert_eq!(header("x-tt-request-tag"), "t=0;n=1");
        assert_eq!(header("Cookie"), envelope.cookie);
        let trace = header("x-tt-trace-id");
        assert!(trace.starts_with("00-") && trace.ends_with("-01") && trace.len() == 55);
        let gorgon = header("x-gorgon");
        assert!(
            gorgon.starts_with("8404")
                && gorgon.len() == 52
                && gorgon.bytes().all(|b| b.is_ascii_hexdigit())
        );
        // 参考 JS 同输入、同 random(0x1234) 的输出（离线生成）。
        assert_eq!(
            hongguo_signer::xgorgon::x_gorgon(
                url.split_once('?').map(|(_, q)| q).unwrap_or(""),
                Some(body.as_bytes()),
                khronos,
                0x1234,
            ),
            "8404341240012e4e8680f77a5b421364e71df6105a3613baabae",
        );
        // helios 头前 4 字节为随机量，不能逐字节比较；参考输出的宽度/字符集。
        let helios = header("x-helios");
        assert_eq!(helios.len(), 48);
        assert_eq!(
            hongguo_signer::helios::assemble_helios(khronos, 0x1234_8000),
            "AIA0EvQlMpHmlo4BGJTCMhjDRhr/YTob89HnbLueLOIS1kpk",
        );
        assert!(
            helios
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
        );
        assert!(!header("x-medusa").is_empty());

        // Medusa 全链路确定性对比：固定 PROCESS_NONCE / PROCESS_STARTED / Math.random 序列
        // 后，与参考 app-source.js 的 buildMedusa 输出逐字节比较（含 device proto 字段）。
        let nonce = "AAECAwQFBgcICQoLDA0ODxAR";
        let proto = passport_default_proto_with(&device.proto_profile(), nonce, 1_798_520_000_000);
        let medusa = hongguo_signer::medusa::build_medusa_with_proto(
            &url,
            Some(body.as_bytes()),
            khronos,
            "1234567890123457",
            "7.3.9.32",
            proto,
            nonce,
            hongguo_signer::medusa::MedusaEntropy {
                env_launch: 104,
                env_pid: 10_601,
                now_secs: 1_798_520_000,
                message_random: 429_496_729,
                random: 1_717_986_918,
                packed_random: 2_147_483_648,
            },
        );
        assert_eq!(
            medusa,
            "wzwzazfUbJEX6+9QFhb7G5fzUnNmZgABJjUABACIA1uMGBOOfq3Dpi93GVQz19oepoEByp2OH5Iwq+aigY9qDh27X5HikmGT9Hm4FpV2X08t6OGCcSHNjYFA8l5u5H/wqkPhvcumkEMkgUwp9vQ0c3DrOWohV9veo/bf2BbyHustyjpcjsiU2g2hKF2zpMKlBPIkwhwAsN/BJ3uxMG7C8w3uvpAIhU5zBpDPspmPyrtzxSbIgR3ARpmBeKmY5NrPo4o6sQ5jKEMlmeF09wIPyUWVqE8cEWOSOqZzPGVFJV0nX9AY03OkYCzXjCxNN2I7yTzhx4Xcvunu8/0z8ZNKu9wI8/OpYgzYSKbycpec6INuScd/4sJfunMn1/GGeZQf4Umrh1W7H3R8FV4P4dmhOmKviSGS//S4pn0pDn46rInlL+qAUWb/72AHzQXIG6kTGYao8RQbdHLZ4Xdes26Z2U7fa9hmsswIE0bkW5PgfuTV6VKc/sFf49d9EdXyjfR6DdtOf4pmd9OO8WRtLviB/ojEwWy6nBxyLerZ7VKVGBLZ4lWOq9uJ018KygNEygZ8acM7LdXJuCR8S97mWIRqZ0E27UrUm5Z/3OqEasXc5QVmoq8cmHQV5DIYNU6Eh26nY2MVE7D2uW1mkI2GQDF7FpMs42FpFbs8FjKYsDrAXtjA4FgQZ4IR7MLUCL0HpsMUBJi941678bchMMaIjmbEDoMU69WhXCwqVWj1bPvWzP8zZpmKWG2TN7G3LFbiRdP7o+JMLhcsz26NBpkL445O+ILULLurk4qgqlORyzLM+vw8k4U/eyiRUyEQW+Npf3TaIdCkAd8wC06j9sH3o2XPGd8W/Zsc1PmtWkjL3ejlviIn6/oHoO2kaBo5O2h6udnpTYuhOCLCW/c7KjZGeAAbVgQF6v85SZqa1HFPQUPLgNreSFCVkO7c0GKprJQcLM2tAeoxmeFt0YwJDxnii2Quchn8qWeWjdWQKML7/M/8//zP/b9mZg=="
        );
    }

    #[test]
    fn random_session_ids_are_uuid_v4() {
        for _ in 0..64 {
            let id = random_uuid();
            assert_eq!(id.len(), 36);
            assert_eq!(id.as_bytes()[14], b'4');
            assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
            assert!(is_uuid_v4(&id));
        }
    }

    #[test]
    fn passport_device_keeps_identity_digits_verbatim() {
        let env = ApiEnv {
            proxy: hongguo_common::model::ProxyConfig {
                mode: hongguo_common::model::settings::ProxyMode::Direct,
                url: String::new(),
            },
            device: hongguo_signer::device::DeviceProfile::from_owned_fields(
                vec![
                    ("iid".into(), "0001234567890123".into()),
                    ("device_id".into(), "0001234567890124".into()),
                    ("cdid".into(), "11111111-2222-4333-8444-555555555555".into()),
                ],
                String::new(),
            ),
            cookie: None,
            x_tt_token: None,
        };
        let map = passport_device(&env).unwrap();
        assert_eq!(
            map.fields.get("iid").map(String::as_str),
            Some("0001234567890123")
        );
        assert_eq!(
            map.fields.get("device_id").map(String::as_str),
            Some("0001234567890124")
        );
        assert_eq!(
            map.fields.get("cdid").map(String::as_str),
            Some("11111111-2222-4333-8444-555555555555")
        );
        assert_eq!(
            map.fields.get("device_type").map(String::as_str),
            Some("25053RT47C")
        );
        assert_eq!(
            map.fields.get("version_name").map(String::as_str),
            Some("7.3.9.32")
        );
    }

    #[test]
    fn passport_device_uses_registered_fingerprint_profile() {
        let env = ApiEnv {
            proxy: hongguo_common::model::ProxyConfig {
                mode: hongguo_common::model::settings::ProxyMode::Direct,
                url: String::new(),
            },
            device: hongguo_signer::device::DeviceProfile::from_owned_fields(
                vec![
                    ("iid".into(), "1234567890123456".into()),
                    ("device_id".into(), "1234567890123457".into()),
                    ("cdid".into(), "11111111-2222-4333-8444-555555555555".into()),
                    ("device_type".into(), "BVL-AN00".into()),
                    ("device_brand".into(), "honor".into()),
                    ("os_version".into(), "14".into()),
                    ("os_api".into(), "34".into()),
                    ("dpi".into(), "460".into()),
                    ("resolution".into(), "1280*2800".into()),
                ],
                String::new(),
            ),
            cookie: None,
            x_tt_token: None,
        };
        let device = passport_device(&env).unwrap();
        let fields = &device.fields;
        assert!(device.fingerprint_found);
        assert_eq!(
            fields.get("device_type").map(String::as_str),
            Some("BVL-AN00")
        );
        assert_eq!(
            fields.get("device_brand").map(String::as_str),
            Some("honor")
        );
        assert_eq!(fields.get("os_version").map(String::as_str), Some("14"));
        assert_eq!(fields.get("os_api").map(String::as_str), Some("34"));
        assert_eq!(fields.get("dpi").map(String::as_str), Some("460"));
        assert_eq!(
            fields.get("resolution").map(String::as_str),
            Some("1280*2800")
        );
        assert_eq!(
            fields.get("rom_version").map(String::as_str),
            Some("MagicOS 8.0.0.130")
        );
        assert_eq!(
            fields.get("version_code").map(String::as_str),
            Some("73932")
        );
        assert_eq!(
            fields.get("version_name").map(String::as_str),
            Some("7.3.9.32")
        );
        assert_eq!(
            fields.get("manifest_version_code").map(String::as_str),
            Some("73932")
        );
        assert_eq!(
            fields.get("update_version_code").map(String::as_str),
            Some("73932")
        );
        assert_eq!(fields.get("pv_player").map(String::as_str), Some("73932"));
        assert_eq!(
            device.ua,
            "com.phoenix.read/73932 (Linux; U; Android 14; zh_CN; BVL-AN00; Build/UKQ1.230917.002)"
        );
        let profile = device.proto_profile();
        assert_eq!(profile.model, "BVL-AN00");
        assert_eq!(profile.brand, "honor");
        assert_eq!(profile.manufacturer, "HONOR");
        assert_eq!(profile.os_version, "14");
        assert_eq!(profile.os_api, 34);

        let form = vec![
            ("auto_read".into(), "0".into()),
            ("account_sdk_source".into(), "app".into()),
            ("mix_mode".into(), "1".into()),
            ("type".into(), "757e".into()),
        ];
        let envelope = PassportEnvelope {
            normal_session_id: "11111111-1111-1111-1111-111111111111",
            cold_start_session_id: "22222222-2222-2222-2222-222222222222",
            csrf: "csrftoken",
            token: "",
            cookie: "passport_csrf_token=csrftoken",
        };
        let (url, body, headers_raw, _, _) = signed_passport_request(
            "https://security.snssdk.com",
            "/passport/mobile/send_code/v1/",
            &device,
            &form,
            &envelope,
            1_798_520_000_000,
        )
        .unwrap();
        assert!(url.starts_with("https://security.snssdk.com/passport/mobile/send_code/v1/?"));
        for expected in [
            "device_type=BVL-AN00",
            "device_brand=honor",
            "os_api=34",
            "os_version=14",
            "dpi=460",
            "resolution=1280*2800",
            "rom_version=MagicOS%208.0.0.130",
            "version_code=73932",
            "version_name=7.3.9.32",
        ] {
            assert!(url.contains(expected), "missing {expected} in {url}");
            assert!(body.contains(expected), "missing {expected} in {body}");
        }
        assert!(!url.contains("device_type=25053RT47C"));
        let headers: Vec<(&str, &str)> = headers_from_header_string(&headers_raw).collect();
        assert!(headers.contains(&(
            "User-Agent",
            "com.phoenix.read/73932 (Linux; U; Android 14; zh_CN; BVL-AN00; Build/UKQ1.230917.002)",
        )));
    }

    #[test]
    fn passport_hosts_prefer_official_and_keep_reference_fallbacks() {
        assert_eq!(
            PASSPORT_OVERSEAS_FALLBACKS[0],
            "https://security.snssdk.com"
        );
        assert_eq!(PASSPORT_OVERSEAS_FALLBACKS.len(), 4);
        assert!(
            PASSPORT_OVERSEAS_FALLBACKS.contains(&"https://api5-normal-sinfonlineb.fqnovel.com")
        );
        assert!(PASSPORT_OVERSEAS_FALLBACKS.contains(&"https://api5-normal-lq.fqnovel.com"));
        assert!(
            PASSPORT_OVERSEAS_FALLBACKS.contains(&"https://api5-normal-sinfonlinea.fqnovel.com")
        );
    }

    #[tokio::test]
    async fn passport_http_wire_matches_axios_shape() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                assert!(read > 0, "client closed before sending request headers");
                buf.extend_from_slice(&chunk[..read]);
                if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header_text = String::from_utf8_lossy(&buf[..at]);
                    let content_length = header_text
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if buf.len() >= at + 4 + content_length {
                        break;
                    }
                }
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await
                .unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });

        let env = ApiEnv {
            proxy: hongguo_common::model::ProxyConfig {
                mode: hongguo_common::model::settings::ProxyMode::Direct,
                url: String::new(),
            },
            device: hongguo_signer::device::DeviceProfile::from_owned_fields(
                vec![
                    ("iid".into(), "1234567890123456".into()),
                    ("device_id".into(), "1234567890123457".into()),
                    ("cdid".into(), "11111111-2222-3333-4444-555555555555".into()),
                    ("device_type".into(), "V2310A".into()),
                    ("device_brand".into(), "iqoo".into()),
                    ("os_version".into(), "14".into()),
                    ("os_api".into(), "34".into()),
                    ("dpi".into(), "480".into()),
                    ("resolution".into(), "1260*2800".into()),
                ],
                String::new(),
            ),
            cookie: None,
            x_tt_token: None,
        };
        let device = passport_device(&env).unwrap();
        let form = vec![
            ("auto_read".into(), "0".into()),
            ("account_sdk_source".into(), "app".into()),
            ("mix_mode".into(), "1".into()),
            ("type".into(), "757e".into()),
        ];
        let envelope = PassportEnvelope {
            normal_session_id: "11111111-1111-1111-1111-111111111111",
            cold_start_session_id: "22222222-2222-2222-2222-222222222222",
            csrf: "csrftoken",
            token: "",
            cookie: "passport_csrf_token=csrftoken; passport_csrf_token_default=csrftoken",
        };
        let host = format!("http://127.0.0.1:{port}");
        let (url, body, headers_raw, _, _) = signed_passport_request(
            &host,
            "/passport/mobile/send_code/v1/",
            &device,
            &form,
            &envelope,
            1_798_520_000_000,
        )
        .unwrap();
        let client = build_passport_client(&env.proxy).unwrap();
        let response = passport_http_request(&client, &url, body.clone(), &headers_raw)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let raw = server.await.unwrap();
        let (head, raw_body) = raw.split_once("\r\n\r\n").unwrap();
        assert_eq!(raw_body, body);
        let lines: Vec<&str> = head.split("\r\n").collect();
        assert!(lines[0].starts_with("POST /passport/mobile/send_code/v1/?"));
        assert!(lines[0].ends_with(" HTTP/1.1"));
        let actual_names: Vec<&str> = lines[1..]
            .iter()
            .filter_map(|line| line.split_once(':').map(|(name, _)| name))
            .collect();
        assert_eq!(
            actual_names,
            vec![
                "accept",
                "content-type",
                "user-agent",
                "x-ss-dp",
                "x-ss-req-ticket",
                "x-tt-request-tag",
                "x-tt-trace-id",
                "passport-sdk-version",
                "sdk-version",
                "x-xs-from-web",
                "x-vc-bdturing-sdk-version",
                "lc",
                "x-tt-store-region",
                "x-tt-store-region-src",
                "x-khronos",
                "x-ladon",
                "x-argus",
                "x-gorgon",
                "x-helios",
                "x-medusa",
                "x-tt-dt",
                "x-ss-stub",
                "x-tt-passport-csrf-token",
                "cookie",
                "content-length",
                "accept-encoding",
                "host",
                "connection",
            ]
        );
        for expected in [
            "accept: application/json; charset=utf-8,application/x-protobuf",
            "content-type: application/x-www-form-urlencoded; charset=UTF-8",
            &format!("user-agent: {}", device.ua),
            "x-ss-dp: 8662",
            "x-tt-store-region: cn",
            "x-tt-store-region-src: did",
            "x-tt-passport-csrf-token: csrftoken",
            "cookie: passport_csrf_token=csrftoken; passport_csrf_token_default=csrftoken",
            "accept-encoding: gzip, compress, deflate, br",
            &format!("host: 127.0.0.1:{port}"),
            "connection: keep-alive",
        ] {
            assert!(
                lines.iter().any(|line| line.eq_ignore_ascii_case(expected)),
                "missing wire header {expected}; head=\n{head}"
            );
        }
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with("user-agent:"))
                .count(),
            1
        );
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with("accept:"))
                .count(),
            1
        );

        // 官方 security.snssdk.com 通道：7.5.1.32 / 75132 / passport SDK 5051455；
        // V2310A 注册身份保持不变，UA 随官方版本号与注册机型一起变化。
        let official = device.with_official_app_version();
        assert_eq!(
            official.fields.get("version_code").map(String::as_str),
            Some("75132")
        );
        assert_eq!(
            official.fields.get("version_name").map(String::as_str),
            Some("7.5.1.32")
        );
        assert_eq!(
            official
                .fields
                .get("manifest_version_code")
                .map(String::as_str),
            Some("75132")
        );
        assert_eq!(
            official
                .fields
                .get("update_version_code")
                .map(String::as_str),
            Some("75132")
        );
        assert_eq!(
            official.fields.get("pv_player").map(String::as_str),
            Some("75132")
        );
        assert_eq!(official.passport_sdk_version, "5051455");
        assert_eq!(
            official.ua,
            "com.phoenix.read/75132 (Linux; U; Android 14; zh_CN; V2310A; Build/UKQ1.230917.001)"
        );
        let (official_url, official_body, official_headers_raw, _, _) = signed_passport_request(
            "https://security.snssdk.com",
            "/passport/mobile/send_code/v1/",
            &official,
            &form,
            &envelope,
            1_798_520_000_000,
        )
        .unwrap();
        assert!(official_url.contains("passport-sdk-version=5051455"));
        assert!(!official_body.contains("passport-sdk-version"));
        for expected in [
            "version_code=75132",
            "version_name=7.5.1.32",
            "manifest_version_code=75132",
            "update_version_code=75132",
            "pv_player=75132",
            "device_type=V2310A",
            "device_brand=iqoo",
        ] {
            assert!(
                official_url.contains(expected),
                "missing {expected} in {official_url}"
            );
            assert!(
                official_body.contains(expected),
                "missing {expected} in {official_body}"
            );
        }
        assert!(!official_url.contains("version_code=73932"));
        let official_headers: Vec<(&str, &str)> =
            headers_from_header_string(&official_headers_raw).collect();
        assert!(official_headers.contains(&("passport-sdk-version", "5051455")));
        assert!(official_headers.contains(&(
            "User-Agent",
            "com.phoenix.read/75132 (Linux; U; Android 14; zh_CN; V2310A; Build/UKQ1.230917.001)",
        )));
    }

    #[test]
    fn overseas_error7_points_to_official_turing_verification() {
        let risk = serde_json::json!({
            "data": {"error_code": 7, "description": "访问太频繁，请稍后再试"},
            "message": "error"
        });
        let guidance = overseas_turing_guidance(&risk).expect("error 7 guidance");
        let text = guidance.to_string();
        assert!(text.contains("发送验证码失败 7"));
        assert!(text.contains("Turing 滑块"));
        assert!(text.contains("红果官方 App"));
        assert!(text.contains("获取短信验证码后回到本应用继续登录"));

        let slider = serde_json::json!({
            "data": {
                "error_code": 1105,
                "description": "滑动滑块进行验证",
                "verify_center_decision_conf": "{\"code\":\"slider\"}"
            },
            "message": "error"
        });
        let guidance = overseas_turing_guidance(&slider).expect("1105 guidance");
        let text = guidance.to_string();
        assert!(text.contains("发送验证码失败 1105"));
        assert!(text.contains("滑动滑块进行验证"));
        assert!(text.contains("红果官方 App"));

        let other = serde_json::json!({"data": {"error_code": 2003, "description": "验证码无效"}});
        assert!(overseas_turing_guidance(&other).is_none());
        let ok = serde_json::json!({"data": {"error_code": 0}, "message": "success"});
        assert!(overseas_turing_guidance(&ok).is_none());
    }

    #[test]
    fn player_wire_phone_matches_v124_vectors() {
        for (compact, wire) in [
            ("+8613800000000", "+8613800000000"),
            ("+85261234567", "+8526123 4567"),
            ("+85366123456", "+8536612 3456"),
            ("+886912345678", "+886912 3456 78"),
            ("+60123456789", "+60123 4567 89"),
            ("+8109012345678", "+81090 1234 5678"),
            ("+971501234567", "+971501 234 567"),
        ] {
            assert_eq!(passport_wire_mobile(compact), wire);
        }
        assert_eq!(
            encode_mobile(&passport_wire_mobile("+85366123456")),
            "2e3d3036333334372536313033"
        );
    }

    #[test]
    fn player_mode4_request_matches_v124_envelope() {
        let env = ApiEnv {
            proxy: hongguo_common::model::ProxyConfig {
                mode: hongguo_common::model::settings::ProxyMode::Direct,
                url: String::new(),
            },
            device: hongguo_signer::device::DeviceProfile::from_owned_fields(
                vec![
                    ("iid".into(), "1234567890123456".into()),
                    ("device_id".into(), "1234567890123457".into()),
                    ("cdid".into(), "11111111-2222-3333-4444-555555555555".into()),
                    ("openudid".into(), "abcdef0123456789".into()),
                    ("device_type".into(), "V2310A".into()),
                    ("device_brand".into(), "iqoo".into()),
                ],
                String::new(),
            ),
            cookie: None,
            x_tt_token: None,
        };
        let form = vec![
            ("auto_read".into(), "0".into()),
            ("account_sdk_source".into(), "app".into()),
            ("passport_support_flow".into(), "captcha,verify".into()),
            ("unbind_exist".into(), "34".into()),
            ("mix_mode".into(), "1".into()),
            (
                "mobile".into(),
                encode_mobile(&passport_wire_mobile("+85366123456")),
            ),
            ("type".into(), xor05_hex("24")),
        ];
        let (url, body, headers_raw, ticket, khronos) = signed_player_passport_request(
            &env,
            "/passport/mobile/send_code/v1/",
            &form,
            "sessionid=abc",
            "token123",
            "cn",
            1_700_000_000_123,
        )
        .unwrap();
        assert_eq!(ticket, 1_700_000_000_125);
        assert_eq!(khronos, 1_700_000_000);
        let query = url.split_once('?').unwrap().1;
        for expected in [
            "device_brand=Redmi",
            "device_type=25053RT47C",
            "version_code=73532",
            "version_name=7.3.5.32",
            "iid=1234567890123456",
            "device_id=1234567890123457",
            "cdid=11111111-2222-3333-4444-555555555555",
            "openudid=abcdef0123456789",
        ] {
            assert!(query.contains(expected), "missing {expected} in {query}");
        }
        assert!(!query.contains("ts="));
        assert!(!query.contains("normal_session_id"));
        assert_eq!(
            body,
            "account_sdk_source=app&auto_read=0&mix_mode=1&mobile=2e3d3036333334372536313033&passport_support_flow=captcha%2Cverify&type=3731&unbind_exist=34"
        );
        let headers: Vec<(&str, &str)> = headers_from_header_string(&headers_raw).collect();
        assert!(headers.iter().any(|(k, _)| *k == "X-Gorgon"));
        assert!(headers.iter().any(|(k, _)| *k == "X-Helios"));
        assert!(headers.iter().any(|(k, _)| *k == "X-Argus"));
        assert!(headers.iter().any(|(k, _)| *k == "X-Ladon"));
        assert!(!headers.iter().any(|(k, _)| *k == "x-medusa"));
        assert!(
            !headers
                .iter()
                .any(|(k, _)| *k == "x-tt-passport-csrf-token")
        );
        assert!(headers.contains(&("X-Tt-Token", "token123")));
        assert!(headers.contains(&("Cookie", "sessionid=abc")));
        assert!(headers.contains(&(
            "User-Agent",
            "com.phoenix.read/73532 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)"
        )));
        let gorgon = headers
            .iter()
            .find(|(k, _)| *k == "X-Gorgon")
            .map(|(_, v)| *v)
            .unwrap();
        let gorgon_bytes = hex::decode(gorgon).unwrap();
        let nonce = u16::from_le_bytes([gorgon_bytes[2], gorgon_bytes[3]]);
        assert_eq!(
            gorgon,
            hongguo_signer::xgorgon::x_gorgon_international(
                query,
                Some(body.as_bytes()),
                khronos,
                nonce,
            )
        );
    }
}
