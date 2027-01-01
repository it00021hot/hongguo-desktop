use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use hongguo_common::{AppError, AppResult};
use hongguo_signer::device::{DeviceProfile, anonymous_cookie, fingerprint_for_cdid};
use hongguo_signer::medusa_v5::{
    LICENSE_CHANNEL, RequestContext, RequestEntropy, SDK_VERSION, SDK_VERSION_CODE, advance_ladon,
};
use hongguo_signer::ticket::SignedRequest;

use super::device::{rom_version, sdi_payload, signing_device};
use super::sdi::{Codec, Entropy, SdiToken, append_bytes, append_signed};
use super::{APP, MetaSec};
use crate::client::ApiEnv;

const SDI_ORIGIN: &str = "https://mssdk.zijieapi.com";
const SDI_PATH: &str = "/sdi/get_token";
/// Fresh anonymous playback sessions require Medusa field 10 and the matching
/// x-gorgon flag bytes to be all zero. The old `0x0504` value still worked for
/// some legacy sessions but is silently rejected (HTTP 200, empty body) for
/// newly registered identities.
const PLAY_FLAGS: u64 = 0;
const SDI_FLAGS: u64 = 2;
const COLD_COUNTER: i64 = 694_367;
const SDK_ENVIRONMENT_CHANNEL: &[u8] = b"seo_laxin_pc_android";
const QUERY_FIELDS: &[&str] = &[
    "os",
    "ssmix",
    "_rticket",
    "cdid",
    "channel",
    "aid",
    "app_name",
    "version_code",
    "version_name",
    "manifest_version_code",
    "update_version_code",
    "resolution",
    "dpi",
    "device_type",
    "device_brand",
    "language",
    "os_api",
    "os_version",
    "ac",
    "host_abi",
    "dragon_device_type",
    "pv_player",
    "compliance_status",
    "need_personal_recommend",
    "player_so_load",
    "is_android_pad_screen",
    "rom_version",
    "iid",
    "device_id",
    "klink_egdi",
];
const SDI_PREFIX: &[&str] = &[
    "lc_id",
    "platform",
    "device_platform",
    "sdk_ver",
    "sdk_ver_code",
    "app_ver",
    "version_code",
    "aid",
    "sdkid",
    "subaid",
    "iid",
    "did",
    "bd_did",
    "client_type",
    "region_type",
    "mode",
    "full_update_version_code",
];

thread_local! {
    #[cfg_attr(
        target_os = "android",
        expect(
            clippy::missing_const_for_thread_local,
            reason = "Android TLS macro expansion triggers Clippy despite the const initializer"
        )
    )]
    static LADON: Cell<u32> = const { Cell::new(0) };
}

struct WireRequest<'a> {
    origin: &'a str,
    path: &'a str,
    body: Vec<u8>,
    ticket: u64,
    sdk: bool,
}

pub(crate) async fn sign_playback(
    client: &reqwest::Client,
    origin: &str,
    path: &str,
    body: &[u8],
    headers: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<SignedRequest> {
    let metasec = MetaSec::required().await?;
    let (profile_key, session) = metasec.session(&env.device)?;
    let token = session_token(metasec, client, &profile_key, &session, &env.device).await?;
    let request = WireRequest {
        origin,
        path,
        body: body.to_vec(),
        ticket: now_millis()?,
        sdk: false,
    };
    sign(
        metasec,
        &env.device,
        request,
        headers.to_vec(),
        Some(token.as_str()),
    )
}

/// 取出仍在有效期内的 SDI token。官方 SDK 会周期性重新走 `/sdi/get_token`：
/// 缓存里只存签发时间，到期（或状态 202）后用同一设备身份重新交换，并发请求
/// 由 `session.refresh` 串行化，只交换一次。刷新失败保留旧 token 继续签名。
async fn session_token(
    metasec: &MetaSec,
    client: &reqwest::Client,
    profile_key: &str,
    session: &super::Session,
    device: &DeviceProfile,
) -> AppResult<String> {
    if let Some(token) = session.token.read().await.as_ref()
        && token.is_fresh()
    {
        return Ok(token.value.clone());
    }
    let _refresh = session.refresh.lock().await;
    if let Some(token) = session.token.read().await.as_ref()
        && token.is_fresh()
    {
        return Ok(token.value.clone());
    }
    let mut previous = session.token.read().await.clone();
    if let Some(app) = APP.get() {
        let store = app.clone();
        let key = profile_key.to_owned();
        let cached = tokio::task::spawn_blocking(move || store.load(&key))
            .await
            .map_err(|_| AppError::Internal("MetaSec session read task failed".into()))??;
        if let Some(cached) = cached {
            if cached.is_fresh() {
                log::debug!("MetaSec restored SDK token with status {}", cached.status);
                *session.token.write().await = Some(cached.clone());
                return Ok(cached.value);
            }
            if previous.is_none() {
                previous = Some(cached);
            }
        }
    }
    log::info!(
        "[MetaSec] SDI token 已到期或缺失，重新交换（有过往 token={}）",
        previous.is_some()
    );
    // 与官方 SDK 一致：交换请求的字段 2 携带上一份 token；旧缓存没有签发时间，
    // 无法确认是否仍被服务端认可，不作为输入。
    let presented = previous
        .as_ref()
        .filter(|token| token.issued_at_ms > 0)
        .map(|token| token.value.clone());
    let refreshed = async {
        let mut issued =
            exchange_and_save(metasec, client, device, profile_key, presented.as_deref()).await?;
        if issued.status == 202 {
            issued = exchange_and_save(metasec, client, device, profile_key, Some(&issued.value))
                .await?;
        }
        Ok::<_, AppError>(issued)
    }
    .await;
    match refreshed {
        Ok(issued) => {
            log::info!(
                "[MetaSec] SDI 刷新成功 status={} token_len={}",
                issued.status,
                issued.value.len()
            );
            let value = issued.value.clone();
            *session.token.write().await = Some(issued);
            Ok(value)
        }
        Err(error) => {
            if let Some(previous) = previous.filter(|token| token.issued_at_ms > 0) {
                log::warn!("[MetaSec] SDI token 刷新失败，沿用旧 token: {error}");
                return Ok(previous.value);
            }
            Err(error)
        }
    }
}

async fn exchange_and_save(
    metasec: &MetaSec,
    client: &reqwest::Client,
    device: &DeviceProfile,
    profile_key: &str,
    token: Option<&str>,
) -> AppResult<SdiToken> {
    let issued = exchange(metasec, client, device, token).await?;
    if let Some(app) = APP.get() {
        let store = app.clone();
        let key = profile_key.to_owned();
        let session = issued.clone();
        tokio::task::spawn_blocking(move || store.save(&key, &session))
            .await
            .map_err(|_| AppError::Internal("MetaSec session write task failed".into()))??;
    }
    log::debug!(
        "MetaSec SDI exchange returned token status {}",
        issued.status
    );
    Ok(issued)
}

async fn exchange(
    metasec: &MetaSec,
    client: &reqwest::Client,
    device: &DeviceProfile,
    token: Option<&str>,
) -> AppResult<SdiToken> {
    let codec = Codec {
        common_key: metasec.signer.common_key(),
        inner_key: metasec.signer.image().sdi_inner_key(),
    };
    let ticket = now_millis()?;
    let request = WireRequest {
        origin: SDI_ORIGIN,
        path: SDI_PATH,
        ticket,
        sdk: true,
        body: codec.encode_request(
            &sdi_payload(device, metasec.signer.image(), token),
            ticket,
            Entropy {
                nonce: rand::random(),
                frame_head: rand::random(),
            },
        )?,
    };
    let headers = vec![
        ("content-type".into(), "application/octet-stream".into()),
        ("accept".into(), "*/*".into()),
        ("x-tt-request-tag".into(), "t=0;n=0".into()),
        ("x-ss-dp".into(), device.get("aid").into()),
        ("cookie".into(), anonymous_cookie(device)),
    ];
    let signed = sign(metasec, device, request, headers, token)?;
    let mut request = client.post(signed.url);
    for (name, value) in signed.headers {
        request = request.header(name, value);
    }
    let response = request
        .body(signed.body.expect("SDI body"))
        .send()
        .await
        .map_err(|error| AppError::Network(error.without_url().to_string()))?;
    if !response.status().is_success() {
        return Err(AppError::Network(format!(
            "MetaSec SDI HTTP {}",
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| AppError::Network(error.without_url().to_string()))?;
    if bytes.is_empty() {
        return Err(AppError::EmptyResponse(
            "MetaSec SDI returned an empty body".into(),
        ));
    }
    codec.decode_response(&bytes)
}

fn sign(
    metasec: &MetaSec,
    device: &DeviceProfile,
    request: WireRequest<'_>,
    mut headers: Vec<(String, String)>,
    token: Option<&str>,
) -> AppResult<SignedRequest> {
    let query = query(device, request.ticket, request.sdk)?;
    let khronos = (request.ticket / 1000) as u32;
    let url = format!("{}{}?{query}", request.origin, request.path);
    let state = SignatureState::new(device, request.ticket, token, request.sdk);
    let context = RequestContext {
        device_id: device.get("device_id"),
        version_name: device.get("version_name"),
        token,
        counters: &state.counters,
        environment: &state.environment,
        runtime_json: &state.runtime_json,
        flags: if request.sdk { SDI_FLAGS } else { PLAY_FLAGS },
        ladon: LADON.with(|ladon| {
            let next = advance_ladon(ladon.get(), rand::random::<u64>() & !15, khronos);
            ladon.set(next);
            next
        }),
    };
    let factors = metasec
        .signer
        .factors(
            &query,
            Some(&request.body),
            khronos,
            &context,
            &RequestEntropy::draw(),
        )
        .map_err(|error| AppError::Network(error.to_string()))?;
    headers.extend(factors);
    headers.extend([
        ("user-agent".into(), cronet_user_agent(device)),
        ("x-vc-bdturing-sdk-version".into(), "4.0.3.cn".into()),
        (
            "x-ss-stub".into(),
            hongguo_signer::md5_hex_upper(&request.body),
        ),
        (
            "x-tt-trace-id".into(),
            format!(
                "00-{:032x}-{:016x}-01",
                rand::random::<u128>(),
                rand::random::<u64>()
            ),
        ),
    ]);
    if !request.sdk {
        headers.extend([
            (
                "content-type".into(),
                "application/json; charset=utf-8".into(),
            ),
            (
                "accept".into(),
                "application/json; charset=utf-8,application/x-protobuf".into(),
            ),
            ("x-xs-from-web".into(), "0".into()),
            ("sdk-version".into(), "2".into()),
            ("passport-sdk-version".into(), "5051452".into()),
            ("x-ss-req-ticket".into(), request.ticket.to_string()),
            (
                "x-reading-request".into(),
                format!("{}-{}", request.ticket, rand::random::<u32>()),
            ),
        ]);
    }
    Ok(SignedRequest {
        url,
        headers,
        body: Some(request.body),
    })
}

fn query(device: &DeviceProfile, ticket: u64, sdk: bool) -> AppResult<String> {
    let mut url = reqwest::Url::parse("https://query.invalid")
        .map_err(|_| AppError::Internal("MetaSec query URL".into()))?;
    let ticket = ticket.to_string();
    let sdk_version_code = SDK_VERSION_CODE.to_string();
    {
        let mut pairs = url.query_pairs_mut();
        let prefix = if sdk {
            SDI_PREFIX
        } else {
            &["device_platform"]
        };
        for key in prefix {
            let value = match *key {
                "lc_id" => LICENSE_CHANNEL,
                "platform" => "android",
                "sdk_ver" => SDK_VERSION,
                "sdk_ver_code" => &sdk_version_code,
                "app_ver" => device.get("version_name"),
                "did" => device.get("device_id"),
                "client_type" => "inhouse",
                "region_type" => "ml",
                "mode" => "2",
                "full_update_version_code" => device.get("update_version_code"),
                _ => device.get(key),
            };
            pairs.append_pair(key, value);
        }
        for key in QUERY_FIELDS {
            if sdk && matches!(*key, "aid" | "iid" | "version_code") {
                continue;
            }
            let value = match *key {
                "_rticket" => &ticket,
                "need_personal_recommend" => "1",
                "rom_version" => rom_version(device),
                _ => device.get(key),
            };
            pairs.append_pair(key, value);
        }
    }
    let query = url
        .query()
        .ok_or_else(|| AppError::Internal("MetaSec query missing".into()))?;
    if sdk {
        Ok(query.to_owned())
    } else {
        Ok(query.replacen("&host_abi=", "&&host_abi=", 1))
    }
}

fn cronet_user_agent(device: &DeviceProfile) -> String {
    let fingerprint = fingerprint_for_cdid(device.get("cdid"));
    format!(
        "com.phoenix.read/{} (Linux; U; Android {}; zh_CN; {}; Build/{}; Cronet/TTNetVersion:8d40f833 2026-03-03 QuicVersion:21ac1950 2025-11-18)",
        device.get("version_code"),
        fingerprint.os,
        fingerprint.display,
        fingerprint.build
    )
}

fn now_millis() -> AppResult<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .map_err(|_| AppError::Internal("invalid system clock for MetaSec".into()))
}

struct SignatureState {
    counters: Vec<u8>,
    environment: Vec<u8>,
    runtime_json: String,
}

impl SignatureState {
    fn new(device: &DeviceProfile, ticket: u64, token: Option<&str>, sdk: bool) -> Self {
        static SIGNED: AtomicU64 = AtomicU64::new(0);
        let count = SIGNED.fetch_add(1, Ordering::Relaxed) + 1;
        let mut counters = Vec::new();
        for (field, value) in [
            (1, count as i64),
            (2, COLD_COUNTER),
            (3, COLD_COUNTER),
            (5, COLD_COUNTER),
        ] {
            append_signed(&mut counters, field, value);
        }
        let mut environment = Vec::new();
        append_signed(&mut environment, 1, if sdk { 1 } else { count as i64 });
        append_bytes(&mut environment, 6, b"v04.10.03.04-bugfix");
        append_signed(&mut environment, 7, i64::from(std::process::id()));
        append_bytes(&mut environment, 8, SDK_ENVIRONMENT_CHANNEL);
        append_bytes(&mut environment, 12, &signing_device(device));
        append_bytes(&mut environment, 13, &[]);
        append_bytes(&mut environment, 14, device.get("version_name").as_bytes());
        append_signed(&mut environment, 15, 2114);
        append_signed(&mut environment, 19, ticket as i64);
        let runtime_json = serde_json::json!({
            "cmr": 16_777_216, "cmr2": 16_777_216, "vpn": 0,
            "kd": 0, "dyn": "", "do": 0, "tk": token.is_some()
        })
        .to_string();
        Self {
            counters,
            environment,
            runtime_json,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PLAY_FLAGS, SDI_FLAGS};

    #[test]
    fn fresh_anonymous_playback_uses_clean_zero_flags() {
        assert_eq!(PLAY_FLAGS.to_le_bytes(), [0; 8]);
        assert_ne!(PLAY_FLAGS, SDI_FLAGS);
    }
}
