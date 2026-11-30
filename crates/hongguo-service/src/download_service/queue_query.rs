//! 下载队列的只读聚合：与 `queue.rs`（写路径）分工，两者挂在同一个
//! `impl DownloadQueue` 上，方法可以直接互相调用。

use super::DownloadQueue;
use hongguo_common::model::{QueueStatus, TaskStatus};
use std::path::Path;

impl DownloadQueue {
    /// 队列状态汇总。
    pub fn status(&self) -> QueueStatus {
        let tasks = self.tasks.read();
        let mut s = QueueStatus {
            limit: *self.limit.read(),
            active: *self.active.read(),
            ..Default::default()
        };
        for t in tasks.iter() {
            match t.status {
                TaskStatus::Pending => s.pending += 1,
                TaskStatus::Running => s.running += 1,
                TaskStatus::Completed => s.completed += 1,
                TaskStatus::Failed => s.failed += 1,
                TaskStatus::Stopped => {}
            }
        }
        s
    }

    /// 返回与选中文件同路径的已完成剧集，不复制任务列表。
    pub fn completed_episode_for_path(&self, path: &Path) -> Option<(String, u32)> {
        self.tasks
            .read()
            .iter()
            .find(|task| {
                task.is_done()
                    && !task.series_id.is_empty()
                    && task.vid_index > 0
                    && same_path(path, Path::new(&task.file_path))
            })
            .map(|task| (task.series_id.clone(), task.vid_index))
    }

    /// 某剧某集已完成任务的成品路径。
    pub fn completed_path(&self, series_id: &str, vid_index: u32) -> Option<String> {
        self.tasks
            .read()
            .iter()
            .find(|t| t.series_id == series_id && t.vid_index == vid_index && t.is_done())
            .map(|t| t.file_path.clone())
    }
}

fn same_path(selected: &Path, tracked: &Path) -> bool {
    if selected == tracked {
        return true;
    }
    #[cfg(windows)]
    if let (Some(a), Some(b)) = (selected.to_str(), tracked.to_str()) {
        return a.len() == b.len()
            && a.bytes().zip(b.bytes()).all(|(a, b)| {
                let separator = |byte| matches!(byte, b'/' | b'\\');
                a.eq_ignore_ascii_case(&b) || (separator(a) && separator(b))
            });
    }
    false
}
