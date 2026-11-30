use std::ops::Range;

use serde::Deserialize;
use serde_json::Value;

use super::codec_of;

#[derive(Clone, PartialEq, Eq)]
pub struct Track {
    pub url: String,
    pub backup_url: Option<String>,
    pub initialization: Range<u64>,
    pub index: Range<u64>,
    pub key_material: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SegmentBase {
    pub video: Track,
    pub audio: Track,
}

impl std::fmt::Debug for SegmentBase {
    fn fmt(&self, format: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        format.debug_struct("SegmentBase").finish_non_exhaustive()
    }
}

pub(super) struct Tracks<'a> {
    audio: Track,
    pub video: &'a [Value],
}

impl Tracks<'_> {
    pub(super) fn pairing(&self, video: &Value) -> Option<SegmentBase> {
        matches!(
            codec_of(video),
            "h265" | "h265_hvc1" | "hevc" | "hvc1" | "hev1" | "bytevc1"
        )
        .then(|| Track::parse(video))
        .flatten()
        .map(|video| SegmentBase {
            video,
            audio: self.audio.clone(),
        })
    }
}

#[derive(Deserialize)]
struct TrackPayload<'a> {
    main_url: &'a str,
    backup_url: Option<&'a str>,
    base_range_info: RangePayload<'a>,
    encrypt_info: Option<ProtectionPayload<'a>>,
}

#[derive(Deserialize)]
struct RangePayload<'a> {
    init_range: &'a str,
    index_range: &'a str,
}

#[derive(Deserialize)]
struct ProtectionPayload<'a> {
    spade_a: Option<&'a str>,
}

impl Track {
    fn parse(value: &Value) -> Option<Self> {
        let payload = TrackPayload::deserialize(value).ok()?;
        let url = media_url(payload.main_url)?;
        let initialization = inclusive_range(payload.base_range_info.init_range)?;
        let index = inclusive_range(payload.base_range_info.index_range)?;
        if initialization.start != 0 || initialization.end > index.start {
            return None;
        }
        Some(Self {
            url,
            backup_url: payload
                .backup_url
                .filter(|url| *url != payload.main_url)
                .and_then(media_url),
            initialization,
            index,
            key_material: payload
                .encrypt_info
                .and_then(|info| info.spade_a)
                .unwrap_or_default()
                .as_bytes()
                .to_vec(),
        })
    }
}

fn media_url(source: &str) -> Option<String> {
    let url = reqwest::Url::parse(source).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| source.to_owned())
}

pub(super) fn tracks(model: &Value) -> Option<Tracks<'_>> {
    let dynamic = model.get("dynamic_video")?;
    if dynamic.get("dynamic_type")?.as_str()? != "segment_base" {
        return None;
    }
    let audio = dynamic
        .get("dynamic_audio_list")?
        .as_array()?
        .iter()
        .find_map(Track::parse)?;
    let video = dynamic.get("dynamic_video_list")?.as_array()?;
    Some(Tracks { audio, video })
}

fn inclusive_range(value: &str) -> Option<Range<u64>> {
    let (start, end) = value.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let end = end.parse::<u64>().ok()?.checked_add(1)?;
    (end > start).then_some(start..end)
}
