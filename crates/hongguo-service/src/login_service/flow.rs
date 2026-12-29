//! 登录流程编排：发码 / 提交 / MFA 单次校验 / 取消 / 退出 / 状态 / 资料刷新。
//! 编排只有这一份：Tauri 命令与 GPUI 面板都调这里。MFA 后台轮询经
//! `polling::spawn_mfa_polling` 起，状态经事件总线（`LoginMfaStateEvent`）送达壳。

use serde::Serialize;

use super::account::{self, account_from_login, complete_login};
use super::csrf;
use super::polling;
use crate::app_state::AppState;
use hongguo_api::login::{self, LoginOutcome, MfaContext, MfaFlow, PassportUser};
use hongguo_common::{AppError, AppResult};

/// 手机号形态校验：E.164 带区号（`+区号+本地号`）或旧的大陆 11 位号。
pub fn validate_mobile(mobile: &str) -> AppResult<()> {
    let ok = if let Some(digits) = mobile.strip_prefix('+') {
        (6..=15).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
            && (!digits.starts_with("86") || (digits.len() == 13 && digits.as_bytes()[2] == b'1'))
    } else {
        mobile.len() == 11 && mobile.starts_with('1') && mobile.bytes().all(|b| b.is_ascii_digit())
    };
    if ok {
        Ok(())
    } else {
        Err(AppError::Auth("手机号格式不正确".into()))
    }
}

/// 发送短信验证码。发码会话的 csrf 凭据暂存 AppState（提交时消费）。
pub async fn send_code(state: &AppState, mobile: &str) -> AppResult<login::SendCodeOutcome> {
    validate_mobile(mobile)?;
    let env = state.api_env();
    match login::send_sms_code(&env, mobile).await {
        Ok(outcome) => {
            log::info!("[Login] 发码成功: {}", outcome.message);
            if !outcome.csrf_cookie.is_empty() {
                *state.login_csrf.write() = Some(outcome.csrf_cookie.clone());
            }
            Ok(outcome)
        }
        Err(e) => {
            log::warn!("[Login] 发码失败: {e}");
            Err(e)
        }
    }
}

/// 短信验证码登录。成功即落库账号；MFA 需二次验证时暂存流程、转后台轮询
/// （用户回复短信后自动重登并发状态事件——前端界面关掉也不丢状态）。
pub async fn submit(
    state: &AppState,
    mobile: &str,
    code: &str,
    mfa: Option<(&str, &str)>,
) -> AppResult<LoginResult> {
    validate_mobile(mobile)?;
    let code = code.trim().to_string();
    if code.is_empty() {
        return Err(AppError::Auth("验证码不能为空".into()));
    }
    let env = csrf::with_csrf(state, state.api_env());
    let outcome = login::sms_login(&env, mobile, &code, mfa).await;
    if let Err(e) = &outcome {
        log::warn!("[Login] 登录失败: {e}");
    }
    match outcome? {
        LoginOutcome::Success {
            cookies,
            user,
            token,
        } => {
            log::info!("[Login] 登录成功: {} ({})", user.name, user.user_id);
            let account = account_from_login(mobile.to_string(), cookies, &user, token);
            complete_login(state, account)?;
            Ok(LoginResult::Success { user })
        }
        LoginOutcome::Mfa(ctx) => {
            log::info!("[Login] 需要短信上行验证，转后台自动轮询");
            *state.login_mfa.write() = Some(MfaFlow {
                ctx: (*ctx).clone(),
                mobile: mobile.to_string(),
                code,
            });
            polling::spawn_mfa_polling(state.clone());
            Ok(mfa_view(&ctx))
        }
    }
}

/// 取消进行中的 MFA 验证（后台轮询循环会随流程清空自行退出）。
pub fn cancel_mfa(state: &AppState) {
    *state.login_mfa.write() = None;
}

/// 退出登录（清空账号设置；纯本地操作）。
pub fn logout(state: &AppState) -> AppResult<()> {
    *state.login_csrf.write() = None;
    *state.login_mfa.write() = None;
    account::persist_account(state, None)
}

/// MFA 上下文 → 前端返回（展示回复方式，凭据不回传）。
pub(crate) fn mfa_view(ctx: &MfaContext) -> LoginResult {
    LoginResult::Mfa {
        retry_tag: ctx.retry_tag.clone(),
        sms_code_key: ctx.sms_code_key.clone(),
        channel_mobile: ctx.channel_mobile.clone(),
        sms_content: ctx.sms_content.clone(),
        tips: polling::mfa_tips(ctx),
    }
}

/// 登录命令的统一返回：成功 / 需 MFA / MFA 等待中。
#[derive(Debug, Clone, Serialize)]
// enum 级 rename_all 只作用于变体名（tag 值）；变体字段必须各自再标一次 camelCase，
// 否则 Mfa 序列化成 retry_tag 之类 snake_case，前端 zod 校验直接挂
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum LoginResult {
    #[serde(rename_all = "camelCase")]
    Success {
        user: PassportUser,
    },
    #[serde(rename_all = "camelCase")]
    Mfa {
        retry_tag: String,
        sms_code_key: String,
        /// 上行短信通道号（如 9515211003）
        channel_mobile: String,
        /// 要回复的内容（如 "YZ"）
        sms_content: String,
        tips: String,
    },
    MfaWaiting,
}
