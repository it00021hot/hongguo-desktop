//! 清晰度择优：从 `video_list` 里挑出最该下的那一条。
//! 播放使用内置解码约束；下载允许按独立的编码能力选择源文件。

mod model;
mod segment_base;

pub use model::{DecoderCapability, PlayStream, StreamScore};
pub use segment_base::{SegmentBase, Track as SegmentTrack};

use std::collections::BTreeSet;

use serde_json::Value;

/// 编码器偏好：不可播 / 未识别。
const UNRANKED_CODEC: u8 = 3;
/// `bytevc2` 可播时的偏好位（次于 bytevc1；需 `cap.bytevc2`）。
const BYTEVC2_RANK: u8 = 2;
const LEGACY_STREAM_KEYS: [&str; 8] = [
    "video_1", "video_2", "video_3", "video_4", "video_5", "video_6", "video_7", "video_8",
];

#[derive(Clone, Copy)]
pub(crate) enum VideoCandidate<'a> {
    Nested(&'a Value),
    Legacy(&'a Value),
}

impl<'a> VideoCandidate<'a> {
    fn metadata(self) -> Option<&'a Value> {
        match self {
            Self::Nested(entry) => entry.get("video_meta"),
            Self::Legacy(entry) => Some(entry),
        }
    }

    fn codec(self) -> Option<&'a str> {
        self.metadata()?.get("codec_type")?.as_str()
    }

    pub(crate) fn file_hash(self) -> Option<&'a str> {
        self.metadata()?.get("file_hash")?.as_str()
    }

    fn dimension(self, key: &str) -> u32 {
        self.metadata()
            .and_then(|metadata| metadata.get(key))
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32
    }

    fn url(self) -> Option<&'a str> {
        match self {
            Self::Nested(entry) => main_url(entry),
            Self::Legacy(entry) => main_url(entry).filter(|url| {
                entry.get("encrypt_info").is_none_or(Value::is_null) && is_media_url(url)
            }),
        }
    }

    pub(crate) fn score(self) -> StreamScore {
        let metadata = self.metadata();
        let definition = metadata
            .and_then(|value| value.get("definition"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let bitrate = metadata
            .and_then(|value| value.get("bitrate").or_else(|| value.get("real_bitrate")))
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32;

        StreamScore {
            def_num: parse_definition(definition),
            pixels: self
                .dimension("vwidth")
                .saturating_mul(self.dimension("vheight")),
            codec_rank: codec_rank(self.codec().unwrap_or_default()),
            bitrate,
        }
    }
}

fn muxed_streams(model: &Value) -> impl Iterator<Item = VideoCandidate<'_>> {
    let list = model.get("video_list");
    let array = list.and_then(Value::as_array);
    let legacy = list.and_then(Value::as_object);
    array
        .into_iter()
        .flatten()
        .map(VideoCandidate::Nested)
        .chain(
            LEGACY_STREAM_KEYS
                .into_iter()
                .filter_map(move |key| legacy?.get(key).map(VideoCandidate::Legacy)),
        )
}

/// 编码偏好：HEVC > bytevc1 > bytevc2 > 其余。
fn codec_rank(codec: &str) -> u8 {
    if hongguo_media_types::codec::is_bytevc2(codec) {
        return BYTEVC2_RANK;
    }
    match codec {
        "h265" | "h265_hvc1" | "hevc" | "hvc1" | "hev1" => 0,
        "bytevc1" => 1,
        _ => UNRANKED_CODEC,
    }
}

/// `video_meta.codec_type`，取不到按空串处理。
fn codec_of(v: &Value) -> &str {
    VideoCandidate::Nested(v).codec().unwrap_or_default()
}

fn main_url(v: &Value) -> Option<&str> {
    v.get("main_url")?
        .as_str()
        .filter(|url| !url.trim().is_empty())
}

fn is_media_url(source: &str) -> bool {
    reqwest::Url::parse(source).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

/// 内置软解器能解的编码：HEVC 系（服务端称 `h265` / `bytevc1`，容器里是 `hvc1` / `hev1`）
/// 与 ByteVC2。接口的编码名和 MP4 四字码都认——在线选流拿到的是前者，本地文件探到的是后者。
/// H.264 不在其中：在线播放不回落到系统解码器。
pub fn builtin_decodable(codec: &str) -> bool {
    hongguo_media_types::codec::is_bytevc2(codec)
        || matches!(
            codec,
            "h265" | "h265_hvc1" | "hevc" | "hvc1" | "hev1" | "bytevc1"
        )
}

/// 这条流是否满足当前解码能力；`bytevc2` 需内置解码器支持。
/// 没报编码器按能播处理（明确不可播才排除）。
/// [`DecoderCapability::builtin_only`] 下口径反过来——只有认得出、内置解码器能解的才算，
/// 没报编码的不赌。
pub fn is_playable(v: &Value, cap: DecoderCapability) -> bool {
    codec_is_playable(codec_of(v), cap)
}

fn codec_is_playable(codec: &str, cap: DecoderCapability) -> bool {
    if cap.builtin_only {
        return builtin_decodable(codec)
            && (cap.bytevc2 || !hongguo_media_types::codec::is_bytevc2(codec));
    }
    if codec.is_empty() {
        return true;
    }
    if hongguo_media_types::codec::is_bytevc2(codec) {
        return cap.bytevc2;
    }
    codec_rank(codec) < UNRANKED_CODEC
}

/// 这一集有流、但没有一条内置解码器能解时，说出服务端实际给了哪些编码（去重、保序，
/// 没标编码的记作「未标注」）。有可播的流、流表为空或不在内置模式时返回 `None`——
/// 那些情况各有各的报法，不归这里。
pub fn refused_codecs(model: &Value, cap: DecoderCapability) -> Option<String> {
    if !cap.builtin_only {
        return None;
    }
    let mut offered: Vec<&str> = Vec::new();
    for stream in muxed_streams(model) {
        if stream.url().is_none() {
            continue;
        }
        let codec = stream.codec().unwrap_or_default();
        if codec_is_playable(codec, cap) {
            return None;
        }
        let codec = match codec {
            "" => "未标注",
            codec => codec,
        };
        if !offered.contains(&codec) {
            offered.push(codec);
        }
    }
    (!offered.is_empty()).then(|| offered.join("、"))
}

/// 计算一条流在指定能力模式下的分数。
pub fn stream_score(v: &Value) -> StreamScore {
    VideoCandidate::Nested(v).score()
}

/// 解析 `definition` 为数值：优先取 `"1080p"` 里的数字，取不到按常见档位名映射。
fn parse_definition(s: &str) -> u32 {
    if let Some(v) = definition_digits(s) {
        return v;
    }
    match s.to_ascii_lowercase().as_str() {
        "4k" => 2160,
        "2k" => 1440,
        "fhd" | "fullhd" => 1080,
        "hd" => 720,
        "sd" => 480,
        "ld" => 360,
        _ => 0,
    }
}

/// 从 `"1080p"` 这类字符串取数字部分，数字后必须跟可选空白 + `p`（对应 JS `/(\d+)\s*p/i`）——
/// 不带约束 `"4K"` 会被截成 4，2160 档映射走不到。
fn definition_digits(s: &str) -> Option<u32> {
    let bytes = s.as_bytes();
    let start = bytes.iter().position(u8::is_ascii_digit)?;
    let digits_end = bytes[start..]
        .iter()
        .position(|b| !b.is_ascii_digit())
        .map_or(bytes.len(), |i| start + i);

    let mut tail = digits_end;
    while tail < bytes.len() && bytes[tail].is_ascii_whitespace() {
        tail += 1;
    }
    if bytes.get(tail)?.eq_ignore_ascii_case(&b'p') {
        s[start..digits_end].parse().ok()
    } else {
        None
    }
}

/// 一集实际提供的清晰度档位（= [`hongguo_common::model::VideoDefinition`]，
/// 取流与 IPC 两头都用，另立类型只会在中间多一层转换）。
pub use hongguo_common::model::VideoDefinition as Definition;

/// 列出一集**能播**的清晰度档位，按高到低（同档位多条流只给一项）；播不了的档位
/// 不进菜单，过滤必须逐集判断。
pub fn list_definitions(model: &Value, cap: DecoderCapability) -> Vec<Definition> {
    let mut seen: BTreeSet<Definition> = BTreeSet::new();
    for stream in video_candidates(model, cap) {
        let score = stream.score();
        // def_num 为 0 说明元数据缺失，列出来只会让菜单多一个看不懂的项
        if score.def_num == 0 {
            continue;
        }
        seen.insert(Definition {
            value: score.def_num,
            width: stream.dimension("vwidth"),
            height: stream.dimension("vheight"),
        });
    }

    seen.into_iter().rev().collect()
}

pub(crate) fn video_candidates(model: &Value, cap: DecoderCapability) -> Vec<VideoCandidate<'_>> {
    let muxed: Vec<_> = muxed_streams(model)
        .filter(|stream| {
            stream.url().is_some() && codec_is_playable(stream.codec().unwrap_or_default(), cap)
        })
        .collect();
    if !muxed.is_empty() {
        return muxed;
    }
    if let Some(tracks) = cap
        .builtin_only
        .then(|| segment_base::tracks(model))
        .flatten()
    {
        return tracks
            .video
            .iter()
            .filter(|stream| tracks.pairing(stream).is_some())
            .map(VideoCandidate::Nested)
            .collect();
    }
    Vec::new()
}

pub fn pick_segment_base(
    model: &Value,
    target: Option<u32>,
    cap: DecoderCapability,
) -> Option<(u32, SegmentBase, String)> {
    if !cap.builtin_only {
        return None;
    }
    let tracks = segment_base::tracks(model)?;
    let best = |target: Option<u32>| {
        tracks
            .video
            .iter()
            .filter_map(|video| {
                let score = stream_score(video);
                if target.is_some_and(|target| score.def_num != target) {
                    return None;
                }
                Some((score, tracks.pairing(video)?, codec_of(video)))
            })
            .max_by_key(|(score, _, _)| *score)
    };
    let (score, pair, codec) = best(target).or_else(|| best(None))?;
    Some((score.def_num, pair, codec.to_owned()))
}

/// 在候选列表里挑最优流。
fn best_in<'a>(
    list: impl Iterator<Item = VideoCandidate<'a>>,
    cap: DecoderCapability,
    target: Option<u32>,
) -> Option<(StreamScore, VideoCandidate<'a>)> {
    let mut best: Option<(StreamScore, VideoCandidate<'a>)> = None;
    for stream in list {
        let codec = stream.codec().unwrap_or_default();
        if stream.url().is_none() || !codec_is_playable(codec, cap) {
            continue;
        }
        let score = stream.score();
        if target.is_some_and(|t| score.def_num != t) {
            continue;
        }
        log::debug!(
            target: "hongguo_api::stream_pick",
            "candidate requestedDefinition={target:?} definition={} pixels={} codec={codec} bitrate={}",
            score.def_num,
            score.pixels,
            score.bitrate
        );
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, stream));
        }
    }
    best
}

/// 从 `video_model` 里挑指定清晰度的那条流：`target` 为 `None` 挑最高档，指定档位在
/// 该档内按编码偏好 > 码率择优；播不了的流不参与挑选（缺档/私有编码档静默回退能播的最高档）；
pub fn pick_stream_at(
    model: &Value,
    target: Option<u32>,
    cap: DecoderCapability,
) -> Option<PlayStream> {
    let choose = |cap| {
        best_in(muxed_streams(model), cap, target)
            .or_else(|| target.and_then(|_| best_in(muxed_streams(model), cap, None)))
    };
    let chosen = choose(cap).or_else(|| cap.download_fallback().and_then(choose));
    let (score, stream) = chosen?;
    let codec = stream.codec();
    log::debug!(
        target: "hongguo_api::stream_pick",
        "selected requestedDefinition={target:?} definition={} pixels={} codec={} bitrate={}",
        score.def_num,
        score.pixels,
        codec.unwrap_or_default(),
        score.bitrate
    );
    Some(PlayStream {
        url: stream.url()?.to_owned(),
        file_hash: stream
            .file_hash()
            .filter(|hash| !hash.is_empty())
            .map(str::to_owned),
        spade: match stream {
            VideoCandidate::Nested(entry) => entry
                .get("encrypt_info")
                .and_then(|value| value.get("spade_a"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            VideoCandidate::Legacy(_) => String::new(),
        },
        codec: codec.map(str::to_owned),
        definition: score.def_num,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        DecoderCapability, Definition, list_definitions, pick_segment_base, pick_stream_at,
        video_candidates,
    };
    use serde_json::json;

    #[test]
    fn legacy_object_uses_flat_metadata_and_numbered_slots() {
        let track = json!({
            "main_url": "https://example.test/video-1.mp4",
            "codec_type": "h265",
            "definition": "720p",
            "vwidth": 1280,
            "vheight": 720,
            "real_bitrate": 800_000,
            "file_hash": "known-file"
        });
        let mut equal = track.clone();
        equal["main_url"] = "https://example.test/video-2.mp4".into();
        let mut unknown = track.clone();
        unknown["definition"] = "1080p".into();
        let model = json!({"video_list": {"video_2": equal, "video_1": track, "video_9": unknown}});
        let cap = DecoderCapability::builtin();

        let selected = pick_stream_at(&model, None, cap).unwrap();
        assert_eq!(selected.url, "https://example.test/video-1.mp4");
        assert_eq!(selected.codec.as_deref(), Some("h265"));
        assert_eq!(selected.file_hash.as_deref(), Some("known-file"));
        assert_eq!(selected.definition, 720);
        assert_eq!(video_candidates(&model, cap)[0].score().bitrate, 800_000);
        assert_eq!(
            list_definitions(&model, cap),
            [Definition {
                value: 720,
                width: 1280,
                height: 720,
            }]
        );
    }

    #[test]
    fn legacy_object_with_no_plain_stream_preserves_segment_base_candidates() {
        let model = json!({
            "video_list": {
                "video_1": {
                    "main_url": "file:///tmp/local.mp4", "codec_type": "h265", "definition": "1080p"
                },
                "video_2": {
                    "main_url": "https://example.test/protected.mp4", "codec_type": "h265",
                    "definition": "1080p", "encrypt_info": {}
                }
            },
            "dynamic_video": segment_base_tracks()
        });
        let cap = DecoderCapability::builtin();

        assert!(pick_stream_at(&model, None, cap).is_none());
        assert_eq!(list_definitions(&model, cap)[0].value, 720);
        assert_eq!(pick_segment_base(&model, None, cap).unwrap().0, 720);
    }

    fn segment_base_tracks() -> serde_json::Value {
        json!({
            "dynamic_type": "segment_base",
            "dynamic_video_list": [{
                "main_url": "https://example.test/video.mp4",
                "base_range_info": {"init_range": "0-10", "index_range": "11-20"},
                "video_meta": {"codec_type": "h265", "definition": "720p"}
            }],
            "dynamic_audio_list": [{
                "main_url": "https://example.test/audio.mp4",
                "base_range_info": {"init_range": "0-10", "index_range": "11-20"}
            }]
        })
    }
}
