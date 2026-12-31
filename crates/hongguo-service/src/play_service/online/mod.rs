//! 在线播放：取流 → 解密 → 推进内存流（数据面在 [`hongguo_stream`]，这里只负责把数据推进去）。
//! 两条取流路径：**渐进**（首选：首探头部 → 定位 moov → 建解密计划 → 注册协议层 → 顺序填充，
//! seek 由 ReaderDemand 驱动优先填充）与**整集**（回落：整集取回 + 解密一次性交给协议）。
//! 红线：起后台填充任务一律走共用任务运行时 [`crate::runtime`]，不裸 `tokio::spawn`——
//! `resume_fill` 是同步入口、可能被协议/回调线程调用（无 Tokio 上下文，裸 spawn 会 panic→abort）。

pub(crate) mod disk;
mod fill;
mod plain;
mod prepare;
mod progress;
mod segmented;
pub use segmented::{PlaybackWindow, SegmentedEpisode};

pub use fill::{resume_fill, resume_stalled_fill};
pub use plain::fetch_plain_with;
pub(crate) use prepare::fetch_with_registry;
pub(super) use prepare::{ModelRequest, prepare};
pub use prepare::{Prepared, invalidate_stream, prefetch_stream, schedule_next_episode_prefetch};
pub use progress::{OnlineProgressEvent, ProgressReporter, ProgressSink};

use hongguo_stream::cache;

/// 在线缓存现状（条目数、数据面与解密计划的内存字节）。
pub fn status() -> (usize, u64) {
    cache().status()
}

/// 清空在线缓存。
pub fn clear() -> usize {
    let (count, _) = cache().status();
    cache().clear();
    count
}
