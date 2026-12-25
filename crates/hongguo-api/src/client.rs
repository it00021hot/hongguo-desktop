//! 接口调用：重试与空响应判定。
//!
//! ⚠️ 服务端签名失效返回 HTTP 200 + 0 字节——必须检查响应体长度，
//! 只看状态码会把失败当成功。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Proxy;

use hongguo_common::{AppError, AppResult};

const MAX_RETRIES: u32 = 3;

pub const LQ_API_ORIGIN: &str = "https://api5-normal-lq.fqnovel.com";

pub(crate) const SINFONLINEA_API_ORIGIN: &str = "https://api5-normal-sinfonlinea.fqnovel.com";

pub const SINFONLINEC_API_ORIGIN: &str = "https://api5-normal-sinfonlinec.fqnovel.com";

const RETRY_BASE_DELAY: Duration = Duration::from_secs(2);

/// 与 service 的在线填充侧同源，改这里一处。
pub const STREAM_RETRY_ATTEMPTS: u32 = 3;

pub fn stream_retry_backoff(attempt: u32) -> Duration {
    Duration::from_millis(300 * (attempt as u64 + 1))
}

/// 按配置取 HTTP client（进程级按解析后的代理地址缓存；改代理即换池，免重启）。
pub fn build_client(config: &hongguo_common::model::ProxyConfig) -> AppResult<reqwest::Client> {
    static CLIENTS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, reqwest::Client>>,
    > = std::sync::OnceLock::new();
    let key = config.resolved().unwrap_or_default();
    let clients = CLIENTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut guard = clients
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(client) = guard.get(&key) {
        return Ok(client.clone());
    }
    let client = build_client_uncached(config)?;
    guard.insert(key, client.clone());
    Ok(client)
}

/// UA 与超时是全局契约，不随代理配置变。
fn build_client_uncached(
    config: &hongguo_common::model::ProxyConfig,
) -> AppResult<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .user_agent(hongguo_signer::video_ua())
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(10));
    // Android：platform-verifier 需要 JNI 初始化，缺失时 TLS 全挂，喂 webpki 根
    #[cfg(target_os = "android")]
    let builder = builder.use_preconfigured_tls(hongguo_common::utils::tls::webpki_tls_config()?);

    let mut builder = builder;

    match config.resolved() {
        Some(url) => {
            let proxy =
                Proxy::all(&url).map_err(|e| AppError::Network(format!("代理地址无效: {e}")))?;
            builder = builder.proxy(proxy);
        }
        None => builder = builder.no_proxy(),
    }

    builder
        .build()
        .map_err(|e| AppError::Network(format!("构造 HTTP client 失败: {e}")))
}

/// 一次官方 API 调用的全部环境（从 `AppState` 快照，以值传递防半新半旧）。
#[derive(Debug, Clone)]
pub struct ApiEnv {
    pub proxy: hongguo_common::model::ProxyConfig,
    pub device: hongguo_signer::device::DeviceProfile,
    /// 会话 Cookie（不参与签名，签名后注入）。
    pub cookie: Option<String>,
    /// x-tt-token 长凭据；请求带前 56 位短形式。
    pub x_tt_token: Option<String>,
}

/// 全参数形态（origin + 业务 query + body）。
pub async fn api_call_full(
    origin: &str,
    pathname: &str,
    body: Option<Vec<u8>>,
    biz_query: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    api_call_full_with_headers(origin, pathname, body, biz_query, &[], env).await
}

const STORE_REGION: &str = "cn-gd";

/// 取流请求级快照（HG_DUMP_REQ_DIR=目录时写入）。用于同进程 PLAY_OK vs 二次进程空的报文对照。
/// 会话票据只保留字段名与长度。
fn dump_signed_play_req(
    tag: &str,
    origin: &str,
    pathname: &str,
    signed: &hongguo_signer::ticket::SignedRequest,
    env: &ApiEnv,
    resp_len: usize,
) {
    let Some(dir) = std::env::var_os("HG_DUMP_REQ_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let seq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = std::env::var("HG_DUMP_REQ_TAG").unwrap_or_else(|_| tag.to_string());

    let url = &signed.url;
    let (path_part, query_part) = match url.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (url.clone(), String::new()),
    };
    // path 可能含 origin
    let path_only = path_part
        .strip_prefix(origin)
        .unwrap_or(pathname)
        .to_string();

    let mut query_map = serde_json::Map::new();
    for pair in query_part.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let value = if k == "klink_egdi" {
            serde_json::json!({ "length": v.len() })
        } else {
            serde_json::Value::String(v.to_string())
        };
        query_map.insert(k.to_string(), value);
    }

    let mut headers = serde_json::Map::new();
    let mut cookie_keys: Vec<String> = Vec::new();
    let mut cookie_has_ttreq = false;
    let mut cookie_ttreq_len = None;
    let mut cookie_has_install_id = false;
    for (k, v) in &signed.headers {
        let lk = k.to_ascii_lowercase();
        if lk == "cookie" {
            for part in v.split(';').map(str::trim).filter(|p| !p.is_empty()) {
                if let Some((ck, cv)) = part.split_once('=') {
                    cookie_keys.push(ck.to_string());
                    if ck == "ttreq" {
                        cookie_has_ttreq = true;
                        cookie_ttreq_len = Some(cv.len());
                    }
                    if ck == "install_id" || ck == "iid" {
                        cookie_has_install_id = true;
                    }
                }
            }
            headers.insert(
                k.clone(),
                serde_json::json!({
                    "keys": cookie_keys,
                    "has_ttreq": cookie_has_ttreq,
                    "ttreq_len": cookie_ttreq_len,
                    "has_install_id": cookie_has_install_id,
                    "raw_len": v.len(),
                }),
            );
        } else if lk == "x-tt-token" {
            headers.insert(k.clone(), serde_json::json!({ "length": v.len() }));
        } else {
            headers.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
    }

    let body_len = signed.body.as_ref().map(|b| b.len()).unwrap_or(0);
    let body_sha = signed
        .body
        .as_ref()
        .map(|b| b.iter().map(|x| format!("{x:02x}")).collect::<String>())
        .unwrap_or_default();
    let body_raw_preview = signed.body.as_ref().and_then(|gz| {
        use flate2::read::GzDecoder;
        use std::io::Read;
        let mut d = GzDecoder::new(gz.as_slice());
        let mut raw = Vec::new();
        d.read_to_end(&mut raw).ok()?;
        Some(String::from_utf8_lossy(&raw).into_owned())
    });

    let iid = env.device.get("iid").to_string();
    let cdid = env.device.get("cdid").to_string();
    let device_id = env.device.get("device_id").to_string();
    let device_ttreq_len = env.device.ttreq().map(str::len);

    let snap = serde_json::json!({
        "tag": label,
        "origin": origin,
        "pathname": pathname,
        "path_in_url": path_only,
        "url_len": url.len(),
        "query": query_map,
        "headers": headers,
        "body_gzip_hex": body_sha,
        "body_gzip_len": body_len,
        "body_ungzip_utf8": body_raw_preview,
        "device": {
            "iid": iid,
            "cdid": cdid,
            "device_id": device_id,
            "ttreq_len": device_ttreq_len,
            "brand": env.device.get("device_brand"),
            "type": env.device.get("device_type"),
        },
        "env": {
            "has_cookie": env.cookie.as_ref().map(|c| !c.is_empty()).unwrap_or(false),
            "has_x_tt_token": env.x_tt_token.as_ref().map(|t| !t.is_empty()).unwrap_or(false),
            "x_tt_token_len": env.x_tt_token.as_ref().map(|t| t.len()).unwrap_or(0),
        },
        "resp_bytes": resp_len,
    });

    let file = dir.join(format!("{seq}-{label}.json"));
    if let Ok(s) = serde_json::to_string_pretty(&snap) {
        let _ = std::fs::write(&file, s);
        // also append one-line index
        let idx = dir.join("INDEX.txt");
        let line = format!(
            "{seq}\t{label}\tiid={}\tresp_bytes={resp_len}\tfile={}\n",
            env.device.get("iid"),
            file.file_name().and_then(|n| n.to_str()).unwrap_or("?")
        );
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(idx)
            .ok();
        if let Some(ref mut f) = f {
            use std::io::Write;
            let _ = f.write_all(line.as_bytes());
        }
        log::info!("[DumpReq] wrote {}", file.display());
    }
}

/// 播放请求使用当前身份的 MetaSec v5 会话签名。
pub(crate) async fn api_call_playback_v5(
    origin: &str,
    pathname: &str,
    payload: Vec<u8>,
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    Ok(api_call_playback_response(origin, pathname, payload, env)
        .await?
        .bytes)
}

#[derive(Clone, Copy)]
pub(crate) struct PlaybackServerClock {
    pub(crate) at_response: SystemTime,
    pub(crate) received_at: Instant,
}

pub(crate) struct PlaybackResponse {
    pub(crate) bytes: Vec<u8>,
    pub(crate) clock: Option<PlaybackServerClock>,
}

pub(crate) async fn api_call_playback_response(
    origin: &str,
    pathname: &str,
    payload: Vec<u8>,
    env: &ApiEnv,
) -> AppResult<PlaybackResponse> {
    let mut extra = vec![
        ("x-ss-dp".to_string(), READING_DP.into()),
        ("lc".to_string(), LC.into()),
        ("x-tt-store-region".to_string(), STORE_REGION.into()),
        ("x-tt-store-region-src".to_string(), "did".into()),
        ("Content-Encoding".to_string(), "gzip".into()),
    ];
    if let Some(c) = &env.cookie
        && !c.is_empty()
    {
        extra.push(("Cookie".to_string(), c.clone()));
    }
    // 登录态短形式 token：缺了被服务端按匿名配额处理
    if let Some(full) = &env.x_tt_token
        && !full.is_empty()
    {
        let short: String = full.chars().take(56).collect();
        extra.push(("x-tt-token".into(), short));
    }

    let client = build_client(&env.proxy)?;
    let body = gzip_bytes(&payload)?;
    let signed =
        crate::metasec::sign_playback(&client, origin, pathname, &body, &extra, env).await?;
    let mut req = client.post(&signed.url);
    for (k, v) in &signed.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    // clone body for dump after move into req
    let body_for_dump = signed.body.clone();
    let signed_for_dump = hongguo_signer::ticket::SignedRequest {
        url: signed.url.clone(),
        headers: signed.headers.clone(),
        body: body_for_dump,
    };
    let resp = req
        .body(signed.body.unwrap_or_default())
        .send()
        .await
        .map_err(playback_transport_error)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::Network(format!("HTTP {status}")));
    }
    let clock = playback_server_clock(&resp, origin);
    let response_meta = log::log_enabled!(log::Level::Debug).then(|| {
        let headers = resp.headers();
        let declared_length = headers
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());
        let server_trace_id = headers
            .get("x-tt-logid")
            .and_then(|value| value.to_str().ok())
            .filter(|value| {
                !value.is_empty()
                    && value.len() <= 128
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            })
            .map(str::to_owned);
        (resp.version(), declared_length, server_trace_id)
    });
    let bytes = resp
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(playback_transport_error)?;
    log::debug!("[PlayUrl] {pathname} HTTP {status}, {} bytes", bytes.len());
    if bytes.is_empty()
        && let Some((protocol, declared_length, server_trace_id)) = response_meta
    {
        log::debug!(
            "[PlayUrl] 空响应 path={pathname} protocol={protocol:?} declaredLength={declared_length:?} serverTraceId={server_trace_id:?}"
        );
    }
    dump_signed_play_req(
        "playback_v5",
        origin,
        pathname,
        &signed_for_dump,
        env,
        bytes.len(),
    );
    Ok(PlaybackResponse { bytes, clock })
}

/// Experimental portable V5 probe. Real-device testing shows HTTP 200 / 0 B
/// even with a current, internally consistent identity; the official APK uses
/// the signed playback path in `api_call_playback_response` instead.
#[expect(
    dead_code,
    reason = "kept for isolated protocol probes; production playback follows the official APK signing path"
)]
pub(crate) async fn api_call_portable_playback(
    body: Vec<u8>,
    env: &ApiEnv,
) -> AppResult<PlaybackResponse> {
    const ORIGIN: &str = "https://api5-normal-sinfonlineb.fqnovel.com";
    const PATH: &str = "/novel/player/multi_video_model/v1/";
    let d = &env.device;
    let iid = d.get("iid");
    // Portable V5 signs this exact query (including version, model and OS) into
    // its transport headers. Never send a fixed historical client identity
    // alongside a freshly registered device profile: that mixes two versions
    // and two devices in one signed request. Keep the official parameter order
    // while sourcing every value from the active profile.
    let value = |key: &str, fallback: &str| {
        let current = d.get(key);
        if current.is_empty() {
            fallback.to_owned()
        } else {
            current.to_owned()
        }
    };
    let ua = d.user_agent().to_owned();
    let query = vec![
        ("ac", value("ac", "wifi")),
        (
            "channel",
            value("channel", hongguo_signer::device::BUILD_CHANNEL),
        ),
        ("aid", value("aid", hongguo_signer::device::APP_ID)),
        ("app_name", value("app_name", "novelread")),
        (
            "version_code",
            value("version_code", hongguo_signer::device::APP_VERSION_CODE_STR),
        ),
        (
            "version_name",
            value("version_name", hongguo_signer::device::APP_VERSION_NAME),
        ),
        ("device_platform", value("device_platform", "android")),
        ("os", value("os", "android")),
        ("ssmix", value("ssmix", "a")),
        ("device_type", value("device_type", "")),
        ("device_brand", value("device_brand", "")),
        ("language", value("language", "zh")),
        ("os_api", value("os_api", "")),
        ("os_version", value("os_version", "")),
        (
            "manifest_version_code",
            value(
                "manifest_version_code",
                hongguo_signer::device::APP_VERSION_CODE_STR,
            ),
        ),
        ("resolution", value("resolution", "")),
        ("dpi", value("dpi", "")),
        (
            "update_version_code",
            value(
                "update_version_code",
                hongguo_signer::device::APP_VERSION_CODE_STR,
            ),
        ),
        ("host_abi", value("host_abi", "arm64-v8a")),
        ("dragon_device_type", value("dragon_device_type", "phone")),
        (
            "pv_player",
            value("pv_player", hongguo_signer::device::APP_VERSION_CODE_STR),
        ),
        ("compliance_status", value("compliance_status", "0")),
        ("need_personal_recommend", "1".into()),
        ("player_so_load", value("player_so_load", "1")),
        ("is_android_pad_screen", value("is_android_pad_screen", "0")),
        ("iid", iid.to_owned()),
        ("device_id", d.get("device_id").to_owned()),
        ("cdid", d.get("cdid").to_owned()),
    ];
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| AppError::Network("invalid system clock".into()))?
        .as_millis() as u64;
    let signed = hongguo_signer::portable_v5::sign(
        &format!("{ORIGIN}{PATH}"),
        &query,
        &body,
        now,
        d.get("device_id"),
    )
    .map_err(|e| AppError::Network(e.into()))?;
    let mut req = build_client(&env.proxy)?
        .post(&signed.url)
        .header("User-Agent", ua)
        .header(
            "Accept",
            "application/json; charset=utf-8,application/x-protobuf",
        )
        .header("Content-Type", "application/json; charset=UTF-8")
        .header("x-xs-from-web", "0")
        .header("x-tt-request-tag", "t=0;n=0")
        .header("sdk-version", "2")
        .header("passport-sdk-version", "50561")
        .header("x-vc-bdturing-sdk-version", "3.7.2.cn")
        .header("x-tt-dt", "")
        .header("cookie", format!("install_id={iid}"));
    for (name, value) in &signed.headers {
        req = req.header(*name, value);
    }
    let resp = req
        .body(body)
        .send()
        .await
        .map_err(playback_transport_error)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::Network(format!("HTTP {status}")));
    }
    let clock = playback_server_clock(&resp, ORIGIN);
    let bytes = resp
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(playback_transport_error)?;
    log::debug!(
        "[PlayUrl] portable v5 {PATH} HTTP {status}, {} bytes",
        bytes.len()
    );
    if bytes.is_empty() {
        return Err(AppError::EmptyResponse("新版取流空响应（0B）".into()));
    }
    Ok(PlaybackResponse { bytes, clock })
}

fn playback_server_clock(resp: &reqwest::Response, origin: &str) -> Option<PlaybackServerClock> {
    let received_at = Instant::now();
    if resp.url().scheme() != "https"
        || resp.url().origin() != reqwest::Url::parse(origin).ok()?.origin()
    {
        return None;
    }
    let dates = resp.headers().get_all(reqwest::header::DATE);
    let mut dates = dates.iter();
    let date = dates.next()?.to_str().ok()?;
    if dates.next().is_some() {
        return None;
    }
    let seconds = chrono::DateTime::parse_from_rfc2822(date).ok()?.timestamp();
    let seconds = u64::try_from(seconds).ok()?;
    let at_response = UNIX_EPOCH.checked_add(Duration::from_secs(seconds))?;
    Some(PlaybackServerClock {
        at_response,
        received_at,
    })
}

fn playback_transport_error(error: reqwest::Error) -> AppError {
    let interrupted = error.is_connect() || error.is_timeout() || error.is_body();
    let message = error.without_url().to_string();
    if interrupted {
        AppError::Transport(message)
    } else {
        AppError::Network(message)
    }
}

/// [`api_call_full`] 的带额外头版本。
pub async fn api_call_full_with_headers(
    origin: &str,
    pathname: &str,
    body: Option<Vec<u8>>,
    biz_query: &[(String, String)],
    extra_headers: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    api_call_full_response(origin, pathname, body, biz_query, extra_headers, env)
        .await
        .map(|r| r.bytes)
}

/// 响应体 + Set-Cookie + 全部响应头（登录捕获会话 / x-tt-token 用）。
pub struct ApiCallResponse {
    pub bytes: Vec<u8>,
    /// Set-Cookie 原始行（未清洗）。
    pub set_cookies: Vec<String>,
    /// 全部响应头（小写名）。
    pub headers: Vec<(String, String)>,
}

/// reading 系统一入口：轻签名头 + POST body 一律 gzip。
pub async fn api_call_reading(
    origin: &str,
    pathname: &str,
    body: Option<Vec<u8>>,
    biz_query: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    let (headers, body) = reading_payload(body)?;
    api_call_full_with_headers(origin, pathname, body, biz_query, &headers, env).await
}

/// One reading request without retrying an empty body. Used only when the
/// caller has an equivalent fallback route that should be tried immediately.
pub(crate) async fn api_call_reading_once(
    origin: &str,
    pathname: &str,
    body: Option<Vec<u8>>,
    biz_query: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    let (headers, body) = reading_payload(body)?;
    let client = build_client(&env.proxy)?;
    let response = send_once(
        &client,
        origin,
        pathname,
        body.as_deref(),
        biz_query,
        &headers,
        env,
    )
    .await?;
    if response.bytes.is_empty() {
        return Err(AppError::EmptyResponse(format!("{origin}{pathname}")));
    }
    Ok(response.bytes)
}

/// Use when the caller verifies an ambiguous result with a read, rather than replaying a write.
pub(crate) async fn api_post_reading_once(
    origin: &str,
    pathname: &str,
    body: Vec<u8>,
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    api_call_reading_once(origin, pathname, Some(body), &[], env).await
}

type ReadingPayload = (Vec<(String, String)>, Option<Vec<u8>>);

fn reading_payload(body: Option<Vec<u8>>) -> AppResult<ReadingPayload> {
    let mut headers = reading_headers();
    let body = match body {
        Some(raw) if !raw.is_empty() => {
            headers.push(("Content-Encoding".into(), "gzip".into()));
            Some(gzip_bytes(&raw)?)
        }
        other => other,
    };
    Ok((headers, body))
}

/// body 原样（multipart 上传），签名仍按原始 body 算摘要。
pub async fn api_call_reading_raw(
    origin: &str,
    pathname: &str,
    body: Vec<u8>,
    content_type: &str,
    biz_query: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<Vec<u8>> {
    let mut headers = reading_headers();
    headers.push(("Content-Type".into(), content_type.to_string()));
    api_call_full_with_headers(origin, pathname, Some(body), biz_query, &headers, env).await
}

/// gzip 压缩（reading 系 POST body 形态）。
pub fn gzip_bytes(raw: &[u8]) -> AppResult<Vec<u8>> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(raw)
        .and_then(|_| encoder.finish())
        .map_err(|e| AppError::Network(format!("gzip 压缩失败: {e}")))
}

/// x-ss-dp：红果 App 的 aid。
const READING_DP: &str = "8662";
/// lc：reading 系固定头。
const LC: &str = "101";

/// reading 系轻签名头（不带 x-gorgon 族，只要这三样）。
pub fn reading_headers() -> Vec<(String, String)> {
    let ticket_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    vec![
        ("x-ss-dp".into(), READING_DP.into()),
        ("lc".into(), LC.into()),
        (
            "x-reading-request".into(),
            format!("{ticket_ms}-{}", rand::random::<u32>()),
        ),
    ]
}

/// 全参数 + Set-Cookie 捕获版本。
pub async fn api_call_full_response(
    origin: &str,
    pathname: &str,
    body: Option<Vec<u8>>,
    biz_query: &[(String, String)],
    extra_headers: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<ApiCallResponse> {
    let client = build_client(&env.proxy)?;
    let mut last_error = None;
    let mut consecutive_empty = 0_u32;

    for attempt in 0..MAX_RETRIES {
        match send_once(
            &client,
            origin,
            pathname,
            body.as_deref(),
            biz_query,
            extra_headers,
            env,
        )
        .await
        {
            Ok(resp) if !resp.bytes.is_empty() => return Ok(resp),
            Ok(_) => {
                consecutive_empty += 1;
                last_error = None;
                log::warn!(
                    "[Api] 空响应：{origin}{pathname}（biz_query={} 项，body={} 字节）",
                    biz_query.len(),
                    body.as_deref().map(|b| b.len()).unwrap_or(0)
                );
            }
            Err(error) => {
                consecutive_empty = 0;
                last_error = Some(error);
            }
        }
        if attempt + 1 < MAX_RETRIES {
            tokio::time::sleep(RETRY_BASE_DELAY * (attempt + 1)).await;
        }
    }

    Err(exhausted_call_error(
        origin,
        pathname,
        last_error,
        consecutive_empty,
    ))
}

fn exhausted_call_error(
    origin: &str,
    pathname: &str,
    last_error: Option<AppError>,
    consecutive_empty: u32,
) -> AppError {
    last_error.unwrap_or_else(|| {
        AppError::EmptyResponse(format!(
            "{origin}{pathname}，连续 {consecutive_empty} 次空响应"
        ))
    })
}

/// 请求视频 CDN 直链（下载与在线取流共用）：裸 UA 优先，403 补官网
/// Referer 重试一次。
pub async fn get_video_stream(client: &reqwest::Client, url: &str) -> AppResult<reqwest::Response> {
    let send = |referer: bool| {
        let mut req = client
            .get(url)
            .header("User-Agent", hongguo_signer::video_ua())
            // MP4 已压缩，HTTP gzip 会破坏 Range 偏移：必须按原始字节收
            .header(reqwest::header::ACCEPT_ENCODING, "identity");
        if referer {
            req = req.header("Referer", hongguo_signer::VIDEO_REFERER);
        }
        req
    };

    let first = send(false)
        .send()
        .await
        .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    if first.status().as_u16() != 403 {
        return ensure_stream(url, first);
    }

    log::info!("[CDN] 直链被 403 拒（裸 UA），补 Referer 重试一次");
    let second = send(true)
        .send()
        .await
        .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    ensure_stream(url, second)
}

/// 把非成功状态转成统一口径的错误。
fn ensure_stream(url: &str, resp: reqwest::Response) -> AppResult<reqwest::Response> {
    if resp.status().is_success() {
        Ok(resp)
    } else {
        Err(AppError::Network(format!(
            "取流失败: HTTP {}（{}）",
            resp.status(),
            host_of(url)
        )))
    }
}

fn host_of(url: &str) -> &str {
    url.split("//")
        .nth(1)
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or(url)
}

/// 探测请求的总超时（只取 1 字节）。
const VIDEO_RANGE_PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// 等响应头的上限。
const VIDEO_RANGE_HEADER_TIMEOUT: Duration = Duration::from_secs(8);

/// 读取停滞超时：「卡死」与「慢但仍在传」的分界。
const VIDEO_RANGE_STALL_TIMEOUT: Duration = Duration::from_secs(8);

/// 单次 Range 请求总上限（兜底假活跃/慢速滴流连接，避免拖垮起播与重试窗口）。
const VIDEO_RANGE_TOTAL_TIMEOUT: Duration = Duration::from_secs(20);

/// `Range: bytes=0-0` 探测直链总长；CDN 不支持 Range（回 200）即 Err，403 补 Referer 重试一次。
pub async fn probe_video_len(client: &reqwest::Client, url: &str) -> AppResult<u64> {
    let send = |referer: bool| {
        let mut req = client
            .get(url)
            .timeout(VIDEO_RANGE_PROBE_TIMEOUT)
            .header("User-Agent", hongguo_signer::video_ua())
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .header("Range", "bytes=0-0");
        if referer {
            req = req.header("Referer", hongguo_signer::VIDEO_REFERER);
        }
        req
    };
    let mut resp = send(false)
        .send()
        .await
        .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    if resp.status().as_u16() == 403 {
        log::info!("[CDN] Range 探测被 403 拒（裸 UA），补 Referer 重试一次");
        resp = send(true)
            .send()
            .await
            .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    }
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(AppError::Network(format!(
            "CDN 不支持 Range 请求: HTTP {}",
            resp.status()
        )));
    }
    let (_, total) = read_partial_response(resp, 0, 0, RangeExtent::Available).await?;
    total.ok_or_else(|| AppError::Network("Range 探测没有返回资源总长".into()))
}

/// 普通读取允许服务器按真实 EOF 截断；索引分块与已探明文件大小的缓存要求完整覆盖。
#[derive(Clone, Copy)]
enum RangeExtent {
    Available,
    Exact,
    File(u64),
}

/// 取直链的一段密文（失败重试 3 次；CDN 忽略 Range 回 200 时按字节
/// 切片自愈；403 补 Referer 重试一次）。
pub async fn get_video_range(
    client: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
) -> AppResult<Vec<u8>> {
    request_video_range(client, url, None, start, end, RangeExtent::Available)
        .await
        .map(|(bytes, _)| bytes)
}

/// 为已探明长度的稀疏媒体文件读取完整区间，写缓存前验证资源长度和区间。
pub async fn get_video_range_for_file(
    client: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
    file_size: u64,
) -> AppResult<Vec<u8>> {
    request_video_range(client, url, None, start, end, RangeExtent::File(file_size))
        .await
        .map(|(bytes, _)| bytes)
}

/// 分轨索引给出的区间必须完整，主址返回缺块时仍可试同轨备址。
pub async fn get_video_range_with_backup(
    client: &reqwest::Client,
    url: &str,
    backup: Option<&str>,
    start: u64,
    end: u64,
) -> AppResult<(Vec<u8>, bool)> {
    request_video_range(client, url, backup, start, end, RangeExtent::Exact).await
}

async fn request_video_range(
    client: &reqwest::Client,
    url: &str,
    backup: Option<&str>,
    start: u64,
    end: u64,
    extent: RangeExtent,
) -> AppResult<(Vec<u8>, bool)> {
    if start > end || matches!(extent, RangeExtent::File(size) if end >= size) {
        return Err(AppError::Network("请求的媒体区间越界".into()));
    }
    let mut last_err = None;
    for attempt in 0..STREAM_RETRY_ATTEMPTS {
        let started = std::time::Instant::now();
        let mut used_backup = false;
        let mut received = get_video_range_once(client, url, start, end, extent).await;
        if received.is_err()
            && let Some(backup) = backup
        {
            used_backup = true;
            received = get_video_range_once(client, backup, start, end, extent).await;
        }
        match received {
            Ok(bytes) => {
                crate::resolution_policy::record_transfer(bytes.len(), started.elapsed());
                return Ok((bytes, used_backup));
            }
            Err(e) => {
                log::warn!("[CDN] Range {start}-{end} 第 {} 次失败: {e}", attempt + 1);
                last_err = Some(e);
                if attempt + 1 < STREAM_RETRY_ATTEMPTS {
                    tokio::time::sleep(stream_retry_backoff(attempt)).await;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| AppError::Network("Range 请求重试耗尽".into())))
}

async fn get_video_range_once(
    client: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
    extent: RangeExtent,
) -> AppResult<Vec<u8>> {
    let send = |referer: bool| {
        let mut req = client
            .get(url)
            .timeout(VIDEO_RANGE_TOTAL_TIMEOUT)
            .header("User-Agent", hongguo_signer::video_ua())
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .header("Range", format!("bytes={start}-{end}"));
        if referer {
            req = req.header("Referer", hongguo_signer::VIDEO_REFERER);
        }
        req
    };
    let mut resp = send_range_request(send(false), start, end).await?;
    if resp.status().as_u16() == 403 {
        log::info!("[CDN] Range 请求被 403 拒（裸 UA），补 Referer 重试一次");
        resp = send_range_request(send(true), start, end).await?;
    }
    let status = resp.status();
    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        return read_partial_response(resp, start, end, extent)
            .await
            .map(|(bytes, _)| bytes);
    }
    if status != reqwest::StatusCode::OK {
        return Err(AppError::Network(format!(
            "CDN 不支持 Range 请求: HTTP {status}"
        )));
    }

    let total = resp.content_length();
    if let RangeExtent::File(size) = extent
        && total.is_some_and(|length| length != size)
    {
        return Err(AppError::Network("媒体资源的长度发生变化".into()));
    }
    // 200：CDN 忽略了 Range 回全量——边收边切，收满即断流。
    let mut cutter = RangeCutter::new(start, end);
    use futures_util::StreamExt;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = tokio::time::timeout(VIDEO_RANGE_STALL_TIMEOUT, stream.next())
        .await
        .map_err(|_| range_stalled(start, end))?
    {
        let chunk = chunk.map_err(|error| AppError::Network(error.without_url().to_string()))?;
        if cutter.push(&chunk) {
            break;
        }
    }
    cutter.finish(extent)
}

fn range_stalled(start: u64, end: u64) -> AppError {
    AppError::Network(format!(
        "Range {start}-{end} 读取停滞超过 {}s（无新字节）",
        VIDEO_RANGE_STALL_TIMEOUT.as_secs()
    ))
}

async fn read_partial_response(
    resp: reqwest::Response,
    start: u64,
    end: u64,
    extent: RangeExtent,
) -> AppResult<(Vec<u8>, Option<u64>)> {
    use futures_util::StreamExt;
    let (expected, total) = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|header| partial_range(header, start, end, extent))
        .ok_or_else(|| AppError::Network("206 响应的 Content-Range 与请求不符".into()))?;
    let wrong_length = || AppError::Network("206 响应体长度与 Content-Range 不符".into());
    if resp
        .content_length()
        .is_some_and(|length| length != expected as u64)
    {
        return Err(wrong_length());
    }
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = tokio::time::timeout(VIDEO_RANGE_STALL_TIMEOUT, stream.next())
        .await
        .map_err(|_| range_stalled(start, end))?
    {
        let chunk = chunk.map_err(|error| AppError::Network(error.without_url().to_string()))?;
        if chunk.len() > expected - bytes.len() {
            return Err(wrong_length());
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() != expected {
        return Err(wrong_length());
    }
    Ok((bytes, total))
}

fn partial_range(
    header: &str,
    start: u64,
    end: u64,
    extent: RangeExtent,
) -> Option<(usize, Option<u64>)> {
    fn decimal(field: &str) -> Option<u64> {
        if field.bytes().all(|byte| byte.is_ascii_digit()) {
            field.parse().ok()
        } else {
            None
        }
    }
    let (unit, range) = header.split_once(' ')?;
    let (interval, total) = range.split_once('/')?;
    let (first, last) = interval.split_once('-')?;
    let (first, last) = (decimal(first)?, decimal(last)?);
    let total = if total == "*" {
        None
    } else {
        Some(decimal(total)?)
    };
    if !unit.eq_ignore_ascii_case("bytes")
        || first != start
        || last < first
        || total.is_some_and(|size| last >= size)
    {
        return None;
    }
    let expected_last = match extent {
        RangeExtent::Available => total.map_or(end, |size| end.min(size - 1)),
        RangeExtent::File(size) if total.is_some_and(|reported| size != reported) => return None,
        RangeExtent::File(_) | RangeExtent::Exact => end,
    };
    if last != expected_last {
        return None;
    }
    Some((usize::try_from((last - first).checked_add(1)?).ok()?, total))
}

/// 发一次 Range 请求，只对「等响应头」计时；body 的停滞由调用方逐块计时。
async fn send_range_request(
    request: reqwest::RequestBuilder,
    start: u64,
    end: u64,
) -> AppResult<reqwest::Response> {
    match tokio::time::timeout(VIDEO_RANGE_HEADER_TIMEOUT, request.send()).await {
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(e)) => Err(AppError::Network(e.without_url().to_string())),
        Err(_) => Err(AppError::Network(format!(
            "Range {start}-{end} 等响应头超时（{}s）",
            VIDEO_RANGE_HEADER_TIMEOUT.as_secs()
        ))),
    }
}

/// 200 全量响应里切 `[start, end]` 的状态机（独立成结构以便单测）。
struct RangeCutter {
    skip_left: u64,
    want: usize,
    out: Vec<u8>,
}

impl RangeCutter {
    fn new(start: u64, end: u64) -> Self {
        Self {
            skip_left: start,
            want: usize::try_from((end - start).saturating_add(1)).unwrap_or(usize::MAX),
            out: Vec::new(),
        }
    }

    /// 喂一段响应字节；true = 目标区间已收满，调用方应立即断流。
    fn push(&mut self, chunk: &[u8]) -> bool {
        let mut rest = chunk;
        if self.skip_left > 0 {
            let skip = self.skip_left.min(rest.len() as u64) as usize;
            rest = &rest[skip..];
            self.skip_left -= skip as u64;
        }
        if self.out.len() < self.want {
            let take = (self.want - self.out.len()).min(rest.len());
            self.out.extend_from_slice(&rest[..take]);
        }
        self.out.len() >= self.want
    }

    /// 取出切好的区间；一个字节都没落到说明 start 越界，按错误处理。
    fn finish(self, extent: RangeExtent) -> AppResult<Vec<u8>> {
        if self.out.is_empty() {
            return Err(AppError::Network("200 全量响应未覆盖请求区间的起点".into()));
        }
        if !matches!(extent, RangeExtent::Available) && self.out.len() != self.want {
            return Err(AppError::Network("200 全量响应未覆盖请求的完整区间".into()));
        }
        Ok(self.out)
    }
}

/// 签名在此生成；Cookie 不参与签名，签名后注入。
async fn send_once(
    client: &reqwest::Client,
    origin: &str,
    pathname: &str,
    body: Option<&[u8]>,
    biz_query: &[(String, String)],
    extra_headers: &[(String, String)],
    env: &ApiEnv,
) -> AppResult<ApiCallResponse> {
    let mut extra: Vec<(String, String)> = extra_headers.to_vec();
    if let Some(c) = &env.cookie
        && !c.is_empty()
    {
        extra.push(("Cookie".into(), c.clone()));
    }
    if let Some(full) = &env.x_tt_token
        && !full.is_empty()
    {
        let short: String = full.chars().take(56).collect();
        extra.push(("x-tt-token".into(), short));
    }
    let signed = match body {
        Some(bytes) => hongguo_signer::sign_request_with(
            origin,
            pathname,
            Some(bytes.to_vec()),
            &env.device,
            biz_query,
            &extra,
        ),
        None => hongguo_signer::sign_request_with(
            origin,
            pathname,
            None,
            &env.device,
            biz_query,
            &extra,
        ),
    };

    let mut req = match &signed.body {
        Some(bytes) => client.post(&signed.url).body(bytes.clone()),
        None => client.get(&signed.url),
    };
    for (k, v) in &signed.headers {
        req = req.header(k, v);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!("HTTP {}", resp.status())));
    }
    let set_cookies = resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect();
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_ascii_lowercase(), v.to_string()))
        })
        .collect();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Network(e.without_url().to_string()))?;
    Ok(ApiCallResponse {
        bytes: bytes.to_vec(),
        set_cookies,
        headers,
    })
}

#[cfg(test)]
mod tests {
    use super::{AppError, exhausted_call_error};

    #[test]
    fn exhausted_calls_preserve_the_last_transport_error() {
        let error = exhausted_call_error(
            "https://example.invalid",
            "/model",
            Some(AppError::Transport("timed out".into())),
            0,
        );
        assert!(matches!(error, AppError::Transport(message) if message == "timed out"));
    }

    #[test]
    fn exhausted_calls_report_only_consecutive_empty_responses() {
        let error = exhausted_call_error("https://example.invalid", "/model", None, 3);
        assert!(
            matches!(error, AppError::EmptyResponse(message) if message.ends_with("连续 3 次空响应"))
        );
    }
}
