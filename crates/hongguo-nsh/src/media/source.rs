use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone)]
pub(super) struct Source {
    kind: SourceKind,
    revoked: Arc<AtomicBool>,
    audio_view: Option<Arc<hongguo_video::audio_view::AudioView>>,
    only_audio: bool,
    pub(super) codec: Option<String>,
    pub(super) video_short_edge: Option<u32>,
    pub(super) precision_extension: bool,
    buffering: Arc<Vec<super::buffering::BufferingTrack>>,
    rate: Arc<AtomicU64>,
}

#[derive(Clone)]
enum SourceKind {
    Memory(Arc<[u8]>),
    File {
        file: Arc<Mutex<File>>,
        len: u64,
    },
    Online {
        vid: String,
        definition: u32,
        len: u64,
        generation: hongguo_stream::StreamGeneration,
    },
}

impl Source {
    pub(super) fn memory(bytes: Arc<[u8]>) -> Self {
        Self::new(SourceKind::Memory(bytes))
    }
    pub(super) fn prepare(mut self) -> Result<(Self, String), String> {
        let length = self.len().ok_or("media length is unavailable")?;
        let (offset, moov) = hongguo_video::r#box::read_moov_at(length, |offset, count, bytes| {
            *bytes = self
                .read_with(offset, count, &|| false)
                .map_err(hongguo_common::AppError::Media)?;
            Ok(())
        })
        .map_err(|error| error.to_string())?;
        self.audio_view = hongguo_video::audio_view::AudioView::from_moov(offset, &moov)
            .map_err(|error| error.to_string())?
            .map(Arc::new);
        let tracks = hongguo_video::sample_table::collect_tracks(&moov)
            .map_err(|error| error.to_string())?;
        if matches!(&self.kind, SourceKind::Online { .. }) {
            self.buffering = Arc::new(
                tracks
                    .iter()
                    .filter(|track| track.is_video || track.sample_rate > 0)
                    .map(super::buffering::BufferingTrack::new)
                    .collect::<hongguo_common::AppResult<Vec<_>>>()
                    .map_err(|error| error.to_string())?,
            );
        }
        let track = tracks
            .into_iter()
            .find(|track| track.is_video)
            .ok_or_else(|| "media source has no video track".to_string())?;
        if cfg!(any(target_os = "windows", target_os = "android"))
            && matches!(track.codec.as_str(), "hvc1" | "hev1")
        {
            let (configuration, color) = hongguo_playback::video_configuration(
                &moov,
                &track,
                hongguo_playback::TrackCodec::Hevc,
            )
            .map_err(|error| error.to_string())?;
            self.precision_extension = configuration.get(17).is_some_and(|depth| depth & 7 != 0)
                || matches!(color.transfer, Some(16 | 18));
        }
        let short_edge = track.width.min(track.height);
        self.video_short_edge = (short_edge > 0).then_some(short_edge);
        let codec = track.codec;
        self.codec = Some(codec.clone());
        Ok((self, codec))
    }

    pub(super) fn audio_view(&self) -> Option<Self> {
        self.audio_view.as_ref()?;
        let mut source = self.clone();
        source.only_audio = true;
        Some(source)
    }

    pub(super) fn file(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err("media source is not a nonempty file".into());
        }
        Ok(Self::new(SourceKind::File {
            file: Arc::new(Mutex::new(file)),
            len: metadata.len(),
        }))
    }

    pub(super) fn online(vid: String, definition: u32) -> Result<Self, String> {
        let (generation, len) = hongguo_stream::cache()
            .open_ready_stream(&vid, definition)
            .ok_or("media stream is not ready")?;
        Ok(Self::new(SourceKind::Online {
            vid,
            definition,
            len,
            generation,
        }))
    }

    fn new(kind: SourceKind) -> Self {
        Self {
            kind,
            revoked: Arc::new(AtomicBool::new(false)),
            audio_view: None,
            only_audio: false,
            codec: None,
            video_short_edge: None,
            precision_extension: false,
            buffering: Arc::default(),
            rate: Arc::new(AtomicU64::new(1.0_f64.to_bits())),
        }
    }

    pub(super) fn is_current(&self) -> bool {
        !self.revoked.load(Ordering::Acquire)
            && match &self.kind {
                SourceKind::File { .. } | SourceKind::Memory(_) => true,
                SourceKind::Online { generation, .. } => {
                    hongguo_stream::cache().is_current_generation(generation)
                }
            }
    }

    pub(super) fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
    }

    pub(super) fn set_playback_rate(&self, rate: f32) {
        self.rate
            .store(f64::from(rate).to_bits(), Ordering::Release);
    }

    pub(super) fn len(&self) -> Option<u64> {
        match &self.kind {
            SourceKind::File { len, .. } | SourceKind::Online { len, .. } => Some(*len),
            SourceKind::Memory(bytes) => Some(bytes.len() as u64),
        }
    }

    pub(super) fn read(
        &self,
        start: u64,
        count: u64,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        self.read_with(start, count, &|| cancelled.load(Ordering::Acquire))
    }

    pub(super) fn read_with(
        &self,
        start: u64,
        count: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        let interrupted = || !self.is_current() || cancelled();
        if interrupted() {
            return Err("media read cancelled or expired".into());
        }
        let mut bytes = match &self.kind {
            SourceKind::Memory(bytes) => {
                let start = usize::try_from(start).ok();
                let count = usize::try_from(count).ok();
                start
                    .zip(count)
                    .and_then(|(start, count)| bytes.get(start..start.checked_add(count)?))
                    .map(<[u8]>::to_vec)
                    .ok_or_else(|| "media range is outside the segment window".to_string())
            }
            SourceKind::File { file, .. } => {
                let mut file = file.lock().map_err(|_| "media file lock poisoned")?;
                if interrupted() {
                    return Err("media read cancelled".into());
                }
                file.seek(SeekFrom::Start(start))
                    .map_err(|error| error.to_string())?;
                let mut bytes = vec![0; count as usize];
                file.read_exact(&mut bytes)
                    .map_err(|error| error.to_string())?;
                Ok(bytes)
            }
            SourceKind::Online {
                vid, definition, ..
            } => {
                let rate = f64::from_bits(self.rate.load(Ordering::Acquire));
                for track in self.buffering.iter() {
                    if let Some((first, last)) =
                        track.reserve(start, start.saturating_add(count), rate)
                    {
                        let entered = std::time::Instant::now();
                        hongguo_stream::wait_range_cancellable(
                            vid,
                            *definition,
                            first,
                            last,
                            interrupted,
                        )
                        .map_err(|error| error.to_string())?;
                        track.mark_ready(first, last, rate);
                        log::debug!(target: "hongguo_nsh::media::buffering", "vid={vid} definition={definition} rate={rate} start={first} end={last} waitMillis={}", entered.elapsed().as_millis());
                    }
                }
                hongguo_stream::read_range_cancellable(
                    vid,
                    *definition,
                    start,
                    Some(count),
                    interrupted,
                )
                .map(|chunk| chunk.bytes)
                .map_err(|error| error.to_string())
            }
        }?;
        if interrupted() {
            return Err("media read cancelled or expired".into());
        }
        if self.only_audio
            && let Some(view) = &self.audio_view
        {
            view.apply(start, &mut bytes);
        }
        Ok(bytes)
    }
}
