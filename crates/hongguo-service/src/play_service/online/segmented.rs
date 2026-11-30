use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use futures_util::{StreamExt, TryStreamExt, stream};
use hongguo_api::client::{build_client, get_video_range_with_backup};
use hongguo_api::stream_pick::SegmentTrack;
use hongguo_common::{AppError, AppResult};
use hongguo_video::fragmented::{
    SegmentIndex, SegmentReference, align_initialization, fragment_decode_time,
    merge_initialization, normalize_fragment, rebase_decode_time, trim_audio_tail,
};

use crate::app_state::AppState;

const MAX_INDEX_BYTES: u64 = 1024 * 1024;
const MAX_WINDOW_BYTES: u64 = 16 * 1024 * 1024;
const MIN_WINDOW_SECONDS: f64 = 12.0;
const MAX_PARALLEL_RANGES: usize = 4;

pub struct SegmentedEpisode {
    client: reqwest::Client,
    video: Track,
    audio: Track,
    initialization: Vec<u8>,
    movie_scale: u32,
    audio_edit_start: f64,
    duration: f64,
}

pub struct PlaybackWindow {
    pub bytes: Arc<[u8]>,
    pub origin: f64,
    pub next_at: Option<f64>,
    pub playable_end: f64,
}

struct Track {
    index: SegmentIndex,
    source: Arc<TrackSource>,
}

struct TrackSource {
    endpoints: Endpoints,
    scale: f64,
    key: Option<[u8; 16]>,
}

struct Endpoints {
    primary: String,
    backup: Option<String>,
    prefer_backup: AtomicBool,
}

struct Chunk {
    source: Arc<TrackSource>,
    range: Range<u64>,
}

struct Loaded {
    source: Arc<TrackSource>,
    decode_time: u64,
    bytes: Vec<u8>,
}

impl SegmentedEpisode {
    pub async fn open(state: &AppState, vid: &str, definition: u32) -> AppResult<Self> {
        let play =
            hongguo_api::play_url::cached_play(vid, Some(definition), crate::device::stream_cap())
                .filter(|play| play.definition == definition)
                .and_then(|play| play.segment_base)
                .ok_or_else(|| invalid("分轨流表已失效"))?;
        let client = build_client(&state.settings().proxy)?;
        let ((video, video_init), (audio, audio_init)) = tokio::try_join!(
            Track::open(&client, play.video),
            Track::open(&client, play.audio)
        )?;
        let initialization = merge_initialization(&video_init, &audio_init)?;
        let movie_scale = hongguo_video::timing::movie_timescale(&initialization)?;
        let tracks = hongguo_video::sample_table::collect_tracks(&initialization)?;
        if [&video, &audio].into_iter().any(|track| {
            !tracks.iter().any(|info| {
                info.track_id == track.index.reference_id
                    && info.media_timescale == track.index.timescale.get()
            })
        }) {
            return Err(invalid("分轨索引时基与媒体时基不一致"));
        }
        let audio_edit_start = tracks
            .into_iter()
            .find(|track| !track.is_video)
            .ok_or_else(|| invalid("缺少音轨时间轴"))?
            .edit_media_start_secs;
        let duration = video.end().max(audio.end());
        Ok(Self {
            client,
            video,
            audio,
            initialization,
            movie_scale,
            audio_edit_start,
            duration,
        })
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub async fn window(&self, target: f64) -> AppResult<PlaybackWindow> {
        self.overlapping_window(target, target).await
    }

    /// Separates the logical handoff from the decoder's preroll start.
    pub async fn overlapping_window(&self, target: f64, start: f64) -> AppResult<PlaybackWindow> {
        if !start.is_finite()
            || !target.is_finite()
            || start < 0.0
            || start > target
            || target >= self.duration
        {
            return Err(invalid("分轨播放位置不在时长内"));
        }
        let (chunks, next_at, playable_end) = self.plan(target, start);
        let size: u64 = chunks.iter().map(|chunk| chunk.range.len_u64()).sum();
        if size > MAX_WINDOW_BYTES {
            return Err(invalid("分轨窗口超出大小预算"));
        }
        let mut loaded: Vec<Loaded> = stream::iter(chunks)
            .map(|chunk| chunk.load(&self.client))
            .buffer_unordered(MAX_PARALLEL_RANGES)
            .try_collect()
            .await?;
        loaded.sort_by(|left, right| left.seconds().total_cmp(&right.seconds()));
        let first_ticks = |track: &Track| {
            loaded
                .iter()
                .find(|part| Arc::ptr_eq(&part.source, &track.source))
                .map(|part| part.decode_time)
                .ok_or_else(|| invalid("分轨窗口缺少音频或视频"))
        };
        let video_start = first_ticks(&self.video)?;
        let audio_start = first_ticks(&self.audio)?;
        let origin =
            (video_start as f64 / self.video.scale()).max(audio_start as f64 / self.audio.scale());
        let mut initialization = self.initialization.clone();
        let duration = playable_end - origin;
        if duration <= 0.0 {
            return Err(invalid("分轨窗口时长无效"));
        }
        let movie_duration = (duration * f64::from(self.movie_scale)).round() as u64;
        align_initialization(
            &mut initialization,
            ((origin * self.video.scale()).round() as u64).saturating_sub(video_start),
            ((origin * self.audio.scale()).round() as u64).saturating_sub(audio_start),
            movie_duration,
        )?;
        let mut output = Vec::with_capacity(self.initialization.len() + size as usize);
        output.extend_from_slice(&initialization);
        let audio_end = (self.audio_decode_end(playable_end) * self.audio.scale()).round() as u64;
        let mut sequence = 1;
        for mut part in loaded {
            let is_video = Arc::ptr_eq(&part.source, &self.video.source);
            if !is_video && part.decode_time >= audio_end {
                continue;
            }
            let local_origin = if is_video { video_start } else { audio_start };
            normalize_fragment(&mut part.bytes, sequence, part.source.key.as_ref())?;
            if !is_video {
                trim_audio_tail(&mut part.bytes, audio_end)?;
            }
            rebase_decode_time(&mut part.bytes, local_origin)?;
            output.extend(part.bytes);
            sequence += 1;
        }
        let bytes = output.into();
        #[cfg(target_os = "windows")]
        let bytes = hongguo_media::mux::flatten_segment_window(bytes, movie_duration)?;
        Ok(PlaybackWindow {
            bytes,
            origin,
            next_at,
            playable_end,
        })
    }

    fn plan(&self, target: f64, start: f64) -> (Vec<Chunk>, Option<f64>, f64) {
        let video = &self.video.index.references;
        let start = video
            .partition_point(|reference| self.video.start(reference) <= start)
            .saturating_sub(1);
        let stop = video
            .partition_point(|reference| self.video.start(reference) < target + MIN_WINDOW_SECONDS)
            .max(start + 1);
        let begin = self.video.start(&video[start]);
        let next_at = video.get(stop).map(|reference| self.video.start(reference));
        // The outgoing Media Engine keeps playing until the incoming engine
        // reports real playback, not just metadata. Keep one common GOP.
        let stop = if cfg!(target_os = "windows") {
            (stop + 1).min(video.len())
        } else {
            stop
        };
        let end = video
            .get(stop)
            .map_or(self.duration, |reference| self.video.start(reference));
        let audio = &self.audio.index.references;
        let audio_start = audio.partition_point(|reference| self.audio.finish(reference) <= begin);
        let audio_end = audio
            .partition_point(|reference| self.audio.start(reference) < self.audio_decode_end(end));
        let chunks = video[start..stop]
            .iter()
            .map(|segment| Chunk {
                source: self.video.source.clone(),
                range: segment.bytes.clone(),
            })
            .chain(audio[audio_start..audio_end].iter().map(|segment| Chunk {
                source: self.audio.source.clone(),
                range: segment.bytes.clone(),
            }))
            .collect();
        (chunks, next_at, end)
    }

    fn audio_decode_end(&self, movie_end: f64) -> f64 {
        // Include both the source edit and the decoder's AAC priming at the item edge.
        movie_end + 2.0 * self.audio_edit_start
    }
}

impl Track {
    async fn open(client: &reqwest::Client, track: SegmentTrack) -> AppResult<(Self, Vec<u8>)> {
        let range = track.initialization.start..track.index.end;
        if range.len_u64() > MAX_INDEX_BYTES || range.start != 0 {
            return Err(invalid("分轨初始化范围超出预算"));
        }
        let endpoints = Endpoints {
            primary: track.url,
            backup: track.backup_url,
            prefer_backup: AtomicBool::new(false),
        };
        let body = endpoints.read(client, range).await?;
        let index = SegmentIndex::parse(&body[track.index.start as usize..], track.index.start)?;
        let key = if track.key_material.is_empty() {
            None
        } else {
            Some(hongguo_video::crypto::key_derive::derive_key(
                &track.key_material,
            )?)
        };
        let init = body[..track.initialization.end as usize].to_vec();
        let source = Arc::new(TrackSource {
            endpoints,
            scale: f64::from(index.timescale.get()),
            key,
        });
        Ok((Self { index, source }, init))
    }

    fn scale(&self) -> f64 {
        self.source.scale
    }

    fn end(&self) -> f64 {
        self.index
            .references
            .last()
            .map_or(0.0, |reference| self.finish(reference))
    }

    fn start(&self, reference: &SegmentReference) -> f64 {
        reference.earliest_pts as f64 / self.scale()
    }

    fn finish(&self, reference: &SegmentReference) -> f64 {
        self.start(reference) + f64::from(reference.duration) / self.scale()
    }
}

impl Chunk {
    async fn load(self, client: &reqwest::Client) -> AppResult<Loaded> {
        let bytes = self.source.endpoints.read(client, self.range).await?;
        let decode_time = fragment_decode_time(&bytes)?;
        Ok(Loaded {
            source: self.source,
            decode_time,
            bytes,
        })
    }
}

impl Loaded {
    fn seconds(&self) -> f64 {
        self.decode_time as f64 / self.source.scale
    }
}

impl Endpoints {
    async fn read(&self, client: &reqwest::Client, range: Range<u64>) -> AppResult<Vec<u8>> {
        let backup = self.backup.as_deref();
        let primary = self.primary.as_str();
        let prefer_backup = backup.is_some() && self.prefer_backup.load(Ordering::Relaxed);
        let (first, second) = if let Some(backup) = backup
            && prefer_backup
        {
            (backup, Some(primary))
        } else {
            (primary, backup)
        };
        let (bytes, used_second) =
            get_video_range_with_backup(client, first, second, range.start, range.end - 1).await?;
        if bytes.len() as u64 != range.len_u64() {
            return Err(invalid("媒体 CDN 返回了错误的字节数"));
        }
        self.prefer_backup
            .store(prefer_backup ^ used_second, Ordering::Relaxed);
        Ok(bytes)
    }
}

trait Length {
    fn len_u64(&self) -> u64;
}

impl Length for Range<u64> {
    fn len_u64(&self) -> u64 {
        self.end - self.start
    }
}

fn invalid(detail: &str) -> AppError {
    AppError::Media(detail.into())
}
