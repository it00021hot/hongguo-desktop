//! 设置校验、持久化与即时应用；落库成功后更新内存、调度器和缓存根。
pub mod proxy;

use crate::app_state::AppState;
use hongguo_common::model::Settings;
use hongguo_common::{AppError, AppResult};

/// 缓存占用上限的档位上限（MB）。超过 1TB 的上限没有实际意义，收敛掉
/// 免得用户手改 JSON 时把清理策略搞得离谱。
const MAX_CACHE_LIMIT_MB: u32 = 1024 * 1024;

/// 缓存保留周期的档位上限（天）。一年前的缓存没有留着的价值。
const MAX_CACHE_TTL_DAYS: u32 = 365;

/// 保存设置（立即生效，无需重启）。
pub fn update(
    state: &AppState,
    edit: impl FnOnce(Settings) -> AppResult<Settings>,
) -> AppResult<()> {
    // Read, merge, and persist under the same lock as account/profile writes.
    // Otherwise a concurrent writer can save a stale copy over newer settings.
    let mut current = state.settings.write();
    let normalized = normalize(edit(current.clone())?)?;
    if normalized == *current {
        return Ok(());
    }
    state.store.save_settings(&normalized)?;
    // 并发上限立即应用到调度器：调高并发时在途任务数不会自己涨，保存后补一轮派发
    //（降低或不变时 kick 因坑满/无可跑任务自然空转）。
    state.queue().set_limit(normalized.max_concurrency);
    // 缓存根即时生效于新写入（旧目录残留不迁移）
    apply_cache_root(&normalized);
    *current = normalized;
    drop(current);
    crate::download_service::kick(state.clone());

    Ok(())
}

/// 启动装载后把持久化的缓存根应用到 `hongguo_store::paths`（两壳各调一次，
/// 与 [`update`] 走同一映射，别在壳里各写一份 trim/判空）。
pub(crate) fn apply_cache_root(settings: &Settings) {
    hongguo_store::paths::set_cache_root_override(
        settings.cache_override().map(std::path::PathBuf::from),
    );
}

/// 未配置 `cache_dir` 时，各类缓存共用数据目录作为根目录。
/// 设置页留空时要把实际路径显示出来；两壳共用这一段解析，别在各自壳里拼路径。
pub fn default_cache_dir() -> String {
    hongguo_store::paths::data_dir().display().to_string()
}

/// 归一化并校验设置，两步是一体的：校验的是**归一化之后**的结果，
/// 拆成两个函数会留下「先校验再归一化」顺序写反的窗口。
pub(crate) fn normalize(settings: Settings) -> AppResult<Settings> {
    let mut settings = settings;
    settings.clamp_concurrency();
    settings.download_dir = settings.download_dir.trim().to_string();
    if settings.download_dir.is_empty() {
        settings.download_dir = Settings::default().download_dir;
    }
    // cache_dir 允许空（= 跟随数据目录），只裁空白
    settings.cache_dir = settings.cache_dir.trim().to_string();
    settings.boss_key = settings.boss_key.trim().to_string();
    // 缓存自动清理两档：上限 0 = 不限、周期 0 = 关闭；旧库/手改的 JSON 可能给负数，按 0 处理。
    settings.cache_limit_mb = settings.cache_limit_mb.min(MAX_CACHE_LIMIT_MB);
    settings.cache_ttl_days = settings.cache_ttl_days.min(MAX_CACHE_TTL_DAYS);

    // 后置条件检查点：clamp_concurrency 一旦失效，队列会带着 0 并发启动且无处报错。
    if settings.download_dir.is_empty() {
        return Err(AppError::InvalidArgs("下载目录不能为空".into()));
    }
    if !(1..=10).contains(&settings.max_concurrency) {
        return Err(AppError::InvalidArgs("并发数必须在 1–10 之间".into()));
    }
    Ok(settings)
}
