use serde::{Deserialize, Serialize};

use crate::ResizeMode;

pub const COMPONENT: &str = "hongguo.segment-queue";
pub const EVENT: &str = "queue";
pub const PROP: &str = "state";
pub const SEEK: &str = "seek";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub url: String,
    pub origin_seconds: f64,
    pub start_seconds: f64,
    pub end_seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Props {
    pub current: Item,
    pub next: Option<Item>,
    pub paused: bool,
    pub muted: bool,
    pub volume: f32,
    pub rate: f32,
    pub progress_interval_ms: u32,
    pub duration_seconds: f64,
    pub resize_mode: ResizeMode,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    Ready {
        url: String,
        width: f64,
        height: f64,
    },
    Progress {
        url: String,
        seconds: f64,
    },
    Buffer {
        url: String,
        buffering: bool,
    },
    End {
        url: String,
    },
    Error {
        url: String,
        detail: String,
    },
}

type Buffers = std::collections::HashMap<String, std::sync::Weak<[u8]>>;

fn buffers() -> std::sync::MutexGuard<'static, Buffers> {
    static LIVE: std::sync::OnceLock<std::sync::Mutex<Buffers>> = std::sync::OnceLock::new();
    LIVE.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct Registration(String);

pub fn register(url: &str, bytes: &std::sync::Arc<[u8]>) -> Registration {
    buffers().insert(url.to_owned(), std::sync::Arc::downgrade(bytes));
    Registration(url.to_owned())
}

pub fn open(url: &str) -> Option<std::sync::Arc<[u8]>> {
    buffers().get(url).and_then(std::sync::Weak::upgrade)
}

impl Drop for Registration {
    fn drop(&mut self) {
        buffers().remove(&self.0);
    }
}
