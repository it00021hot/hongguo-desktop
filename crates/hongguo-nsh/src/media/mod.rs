mod buffering;
mod cancellation;
mod direct;
mod response;
mod source;

use axum::{Router, routing::get};
use source::Source;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::{net::TcpListener, task::JoinHandle};

#[derive(Clone)]
struct Routes {
    authority: String,
    sources: Arc<Mutex<HashMap<String, Source>>>,
}

impl Routes {
    fn source(
        &self,
        id: &str,
        headers: &axum::http::HeaderMap,
    ) -> Result<Source, axum::http::StatusCode> {
        use axum::http::{StatusCode, header};
        if headers.contains_key(header::ORIGIN) {
            return Err(StatusCode::FORBIDDEN);
        }
        if headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            != Some(self.authority.as_str())
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let source = self
            .sources
            .lock()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .get(id)
            .cloned()
            .ok_or(StatusCode::NOT_FOUND)?;
        if source.is_current() {
            Ok(source)
        } else {
            Err(StatusCode::GONE)
        }
    }
}

pub(crate) struct MediaServer {
    routes: Routes,
    task: JoinHandle<()>,
}

impl MediaServer {
    pub(crate) async fn start() -> Result<Self, String> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|error| error.to_string())?;
        let routes = Routes {
            authority: listener
                .local_addr()
                .map_err(|error| error.to_string())?
                .to_string(),
            sources: Arc::new(Mutex::new(HashMap::new())),
        };
        let router = Router::new()
            .route("/media/{id}", get(response::serve))
            .route("/media/{id}/audio", get(response::serve_audio))
            .with_state(routes.clone());
        let task = hongguo_service::runtime::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                log::error!("[NSH media] serve failed: {error}");
            }
        });
        Ok(Self { routes, task })
    }

    pub(crate) fn playback_file(&self, path: &Path) -> Result<MediaLease, String> {
        self.register(Source::file(path)?)
    }

    pub(crate) fn segment(&self, bytes: Arc<[u8]>) -> Result<MediaLease, String> {
        let source = Source::memory(bytes.clone());
        // Windows receives an indexed MP4 window. Other hosts play fragmented MP4.
        #[cfg(target_os = "windows")]
        let source = source.prepare()?.0;
        let mut lease = self.publish(uuid::Uuid::new_v4().to_string(), source, None)?;
        lease.segment_data = Some(hongguo_nsh_video_api::segment_queue::register(
            lease.url(),
            &bytes,
        ));
        Ok(lease)
    }

    pub(crate) fn online(&self, vid: String, definition: u32) -> Result<MediaLease, String> {
        self.register(Source::online(vid, definition)?)
    }

    fn register(&self, source: Source) -> Result<MediaLease, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let (source, codec) = source.prepare()?;
        let lease = self.publish(id, source, None)?;
        let (stream_entries, stream_bytes) = hongguo_service::play_service::online::status();
        log::debug!(
            "[NSH media] sourceId={} stage=registered codec={codec} imageCacheBytes={} streamEntries={stream_entries} streamMemoryBytes={stream_bytes}",
            lease.id,
            nsh_core::image::budget().used()
        );
        Ok(lease)
    }

    fn publish(
        &self,
        id: String,
        source: Source,
        frames: Option<hongguo_nsh_video_api::frames::FrameRegistration>,
    ) -> Result<MediaLease, String> {
        let video_short_edge = source.video_short_edge;
        let supports_codec_extension = source.codec.as_deref().is_some_and(|codec| {
            hongguo_media_types::codec::is_bytevc2(codec) || matches!(codec, "hvc1" | "hev1")
        });
        self.routes
            .sources
            .lock()
            .map_err(|_| "media routes lock poisoned")?
            .insert(id.clone(), source);
        let url = format!("http://{}/media/{id}", self.routes.authority);
        Ok(MediaLease {
            url,
            id,
            video_short_edge,
            supports_codec_extension,
            sources: self.routes.sources.clone(),
            frames: Mutex::new(frames),
            segment_data: None,
        })
    }
}

impl Drop for MediaServer {
    fn drop(&mut self) {
        self.task.abort();
        if let Ok(mut sources) = self.routes.sources.lock() {
            for source in sources.values() {
                source.revoke();
            }
            sources.clear();
        }
    }
}

pub(crate) struct MediaLease {
    id: String,
    url: String,
    pub(crate) video_short_edge: Option<u32>,
    pub(crate) supports_codec_extension: bool,
    sources: Arc<Mutex<HashMap<String, Source>>>,
    frames: Mutex<Option<hongguo_nsh_video_api::frames::FrameRegistration>>,
    segment_data: Option<hongguo_nsh_video_api::segment_queue::Registration>,
}

impl MediaLease {
    pub(crate) fn is_current(&self) -> bool {
        self.sources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&self.id)
            .is_some_and(Source::is_current)
    }

    pub(crate) fn set_playback_rate(&self, rate: f32) -> Result<(), String> {
        let sources = self
            .sources
            .lock()
            .map_err(|_| "media routes lock poisoned")?;
        let source = sources
            .get(&self.id)
            .ok_or("media source is no longer registered")?;
        source.set_playback_rate(rate);
        Ok(())
    }

    pub(crate) fn prepare_codec_extension(&self, position_secs: f64) -> Result<(), String> {
        let needs_extension = {
            let sources = self
                .sources
                .lock()
                .map_err(|_| "media routes lock poisoned")?;
            let source = sources
                .get(&self.id)
                .ok_or("media source is no longer registered")?;
            source.precision_extension
                || source
                    .codec
                    .as_deref()
                    .is_some_and(hongguo_media_types::codec::is_bytevc2)
        };
        if needs_extension {
            self.enable_codec_extension(position_secs)?;
        }
        Ok(())
    }

    pub(crate) fn url(&self) -> &str {
        &self.url
    }

    pub(crate) fn frame_source(&self) -> Option<String> {
        self.frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|frames| frames.url().to_owned())
    }

    pub(crate) fn enable_codec_extension(&self, position_secs: f64) -> Result<String, String> {
        let mut registered = self
            .frames
            .lock()
            .map_err(|_| "frame registration lock poisoned")?;
        if let Some(frames) = registered.as_ref() {
            return Ok(frames.url().to_owned());
        }
        let source = self
            .sources
            .lock()
            .map_err(|_| "media routes lock poisoned")?
            .get(&self.id)
            .cloned()
            .ok_or("media source is no longer registered")?;
        if !self.supports_codec_extension {
            return Err("no codec extension for this native video format".into());
        }
        let session = Arc::new(
            hongguo_playback::PlaybackSession::open(
                Arc::new(source.clone()),
                hongguo_playback::SessionConfig {
                    defer_decoder_binding: true,
                    start_position_secs: position_secs,
                    ..Default::default()
                },
            )
            .map_err(|error| error.to_string())?,
        );
        let audio_url = source.audio_view().map(|_| format!("{}/audio", self.url));
        let frames = hongguo_nsh_video_api::frames::register_frames(
            &self.id,
            Arc::new(direct::Frames::new(session, audio_url)),
        )?;
        let url = frames.url().to_owned();
        *registered = Some(frames);
        Ok(url)
    }
}

impl Drop for MediaLease {
    fn drop(&mut self) {
        drop(
            self.frames
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take(),
        );
        if let Ok(mut sources) = self.sources.lock()
            && let Some(source) = sources.remove(&self.id)
        {
            source.revoke();
        }
    }
}
