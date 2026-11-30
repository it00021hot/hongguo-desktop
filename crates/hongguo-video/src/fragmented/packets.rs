use std::{ops::Range, sync::Arc};

use hongguo_common::{AppError, AppResult};

use crate::{
    r#box::{BoxHeader, find_box, parse_boxes},
    sample_table::{TrackInfo, collect_tracks},
};

const SAMPLE_COUNT_LIMIT: u32 = 65_536;
const VISUAL_HEADER_BYTES: usize = 78;
const HAS_DATA_OFFSET: u32 = 0x1;
const HAS_FIRST_FLAGS: u32 = 0x4;
const HAS_DURATION: u32 = 0x100;
const HAS_SIZE: u32 = 0x200;
const HAS_FLAGS: u32 = 0x400;
const HAS_CTS: u32 = 0x800;
const NON_SYNC_SAMPLE: u32 = 0x0001_0000;
const DEFAULT_BASE_IS_MOOF: u32 = 0x020000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketFormat {
    Hevc {
        width: u32,
        height: u32,
        configuration: Vec<u8>,
        aspect: Option<(u32, u32)>,
    },
    Aac {
        sampling_rate: u32,
        channels: u16,
        configuration: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub bytes: Range<usize>,
    pub dts: i64,
    pub pts: i64,
    pub duration: u32,
    pub sync: bool,
}

pub struct PacketTrack {
    pub format: PacketFormat,
    pub scale: u32,
    pub edit_start: i64,
    pub packets: Vec<Packet>,
}

pub struct FragmentPackets {
    pub bytes: Arc<[u8]>,
    pub video: PacketTrack,
    pub audio: PacketTrack,
}

impl FragmentPackets {
    pub fn parse(bytes: Arc<[u8]>) -> AppResult<Self> {
        let tracks = collect_tracks(&bytes)?;
        let video = tracks
            .iter()
            .find(|track| track.is_video)
            .ok_or_else(|| error("缺少视频轨"))?;
        let audio = tracks
            .iter()
            .find(|track| !track.is_video && track.sample_rate > 0)
            .ok_or_else(|| error("缺少音频轨"))?;
        if video.track_id == audio.track_id {
            return Err(error("音视频轨道 ID 重复"));
        }
        let mut packets = Self {
            video: PacketTrack::new(&bytes, video)?,
            audio: PacketTrack::new(&bytes, audio)?,
            bytes,
        };
        let top = parse_boxes(&packets.bytes, 0, packets.bytes.len());
        for group in top.windows(2).filter(|pair| pair[0].is("moof")) {
            let [moof, mdat] = group else { unreachable!() };
            if !mdat.is("mdat") {
                return Err(error("媒体片段缺少 mdat"));
            }
            let fields = Fragment::parse(&packets.bytes, moof, mdat)?;
            let track = if fields.track == video.track_id {
                &mut packets.video
            } else if fields.track == audio.track_id {
                &mut packets.audio
            } else {
                return Err(error("媒体片段轨道不匹配"));
            };
            fields.append(&mut track.packets)?;
        }
        if packets.video.packets.is_empty() || packets.audio.packets.is_empty() {
            return Err(error("媒体片段没有可输出的音视频样本"));
        }
        Ok(packets)
    }
}

impl PacketTrack {
    fn new(bytes: &[u8], track: &TrackInfo) -> AppResult<Self> {
        let format = match track.codec.as_str() {
            "hvc1" | "hev1" => video_format(bytes, track)?,
            "mp4a" if !track.decoder_config.is_empty() => PacketFormat::Aac {
                sampling_rate: track.sample_rate,
                channels: track.channels,
                configuration: track.decoder_config.clone(),
            },
            _ => return Err(error("分轨编码不支持")),
        };
        let edit_start = track
            .edit_list
            .iter()
            .find_map(|edit| (edit.media_time >= 0).then_some(edit.media_time))
            .unwrap_or(0);
        if track.media_timescale == 0 {
            return Err(error("无效的媒体时基"));
        }
        Ok(Self {
            format,
            scale: track.media_timescale,
            edit_start,
            packets: Vec::new(),
        })
    }

    pub fn timeline_offset(&self, origin: f64) -> i64 {
        (origin * f64::from(self.scale)).round() as i64 - self.edit_start
    }
}

fn video_format(bytes: &[u8], track: &TrackInfo) -> AppResult<PacketFormat> {
    let stsd = find_box(
        bytes,
        track.stbl_offset,
        track.stbl_offset + track.stbl_size,
        "stsd",
    )
    .ok_or_else(|| error("缺少样本描述"))?;
    let entries = parse_boxes(bytes, stsd.start + 8, stsd.start + stsd.size);
    let [entry] = entries.as_slice() else {
        return Err(error("分轨样本描述不唯一"));
    };
    let at = entry.start + VISUAL_HEADER_BYTES;
    let config = find_box(bytes, at, entry.start + entry.size, "hvcC")
        .ok_or_else(|| error("缺少 HEVC 解码配置"))?;
    let aspect = find_box(bytes, at, entry.start + entry.size, "pasp").and_then(|pasp| {
        let mut parts = Words(box_payload(bytes, &pasp));
        let horizontal = parts.next().ok()?;
        let vertical = parts.next().ok()?;
        (horizontal != 0 && vertical != 0).then_some((horizontal, vertical))
    });
    Ok(PacketFormat::Hevc {
        width: track.width,
        height: track.height,
        configuration: box_payload(bytes, &config).to_vec(),
        aspect,
    })
}

struct Fragment<'a> {
    track: u32,
    dts: i64,
    offset: usize,
    media_end: usize,
    defaults: Defaults,
    run: &'a [u8],
}

struct Defaults {
    duration: u32,
    size: u32,
    flags: u32,
}

impl<'a> Fragment<'a> {
    fn parse(bytes: &'a [u8], moof: &BoxHeader, mdat: &BoxHeader) -> AppResult<Self> {
        let traf = need(bytes, moof, "traf")?;
        let tfhd = need(bytes, &traf, "tfhd")?;
        let tfdt = need(bytes, &traf, "tfdt")?;
        let trun = need(bytes, &traf, "trun")?;
        let mut header = Words(box_payload(bytes, &tfhd));
        let flags = header.next()?;
        let track = header.next()?;
        if flags & DEFAULT_BASE_IS_MOOF == 0 || flags & 0x1 != 0 {
            return Err(error("不支持的片段数据偏移"));
        }
        header.optional(flags & 0x2 != 0, 0)?;
        let defaults = Defaults {
            duration: header.optional(flags & 0x8 != 0, 0)?,
            size: header.optional(flags & 0x10 != 0, 0)?,
            flags: header.optional(flags & 0x20 != 0, 0)?,
        };
        let mut time = Words(box_payload(bytes, &tfdt));
        let dts = match time.next()? >> 24 {
            0 => u64::from(time.next()?),
            1 => (u64::from(time.next()?) << 32) | u64::from(time.next()?),
            _ => return Err(error("不支持的片段时间版本")),
        };
        let dts = i64::try_from(dts).map_err(|_| error("片段时间越界"))?;
        let run = box_payload(bytes, &trun);
        let mut row = Words(run);
        if row.next()? & HAS_DATA_OFFSET == 0 {
            return Err(error("片段缺少数据偏移"));
        }
        row.next()?;
        let offset = (moof.start - moof.header_size)
            .checked_add_signed(row.next()? as i32 as isize)
            .filter(|at| *at >= mdat.start)
            .ok_or_else(|| error("片段偏移越界"))?;
        Ok(Self {
            track,
            dts,
            offset,
            media_end: mdat.start + mdat.size,
            defaults,
            run,
        })
    }

    fn append(self, output: &mut Vec<Packet>) -> AppResult<()> {
        let mut reader = Words(self.run);
        let flags = reader.next()?;
        let count = reader.next()?;
        if count == 0 || count > SAMPLE_COUNT_LIMIT || flags >> 24 > 1 {
            return Err(error("无效的片段样本表"));
        }
        reader.next()?;
        let first_flags = reader.optional(flags & HAS_FIRST_FLAGS != 0, self.defaults.flags)?;
        let mut start = self.offset;
        let mut dts = self.dts;
        for row in 0..count {
            let duration = reader.optional(flags & HAS_DURATION != 0, self.defaults.duration)?;
            let size = reader.optional(flags & HAS_SIZE != 0, self.defaults.size)?;
            let base_flags = if row == 0 {
                first_flags
            } else {
                self.defaults.flags
            };
            let sample_flags = reader.optional(flags & HAS_FLAGS != 0, base_flags)?;
            let cts = reader.optional(flags & HAS_CTS != 0, 0)?;
            let composition = if flags >> 24 == 1 {
                i64::from(cts as i32)
            } else {
                i64::from(cts)
            };
            if duration == 0 || size == 0 {
                return Err(error("分轨样本缺少大小或时长"));
            }
            let end = start
                .checked_add(size as usize)
                .filter(|end| *end <= self.media_end)
                .ok_or_else(|| error("分轨样本超出媒体区间"))?;
            let pts = dts
                .checked_add(composition)
                .ok_or_else(|| error("分轨显示时间越界"))?;
            output.push(Packet {
                bytes: start..end,
                dts,
                pts,
                duration,
                sync: sample_flags & NON_SYNC_SAMPLE == 0,
            });
            dts = dts
                .checked_add(i64::from(duration))
                .ok_or_else(|| error("分轨解码时间越界"))?;
            start = end;
        }
        Ok(())
    }
}

struct Words<'a>(&'a [u8]);

impl Words<'_> {
    fn next(&mut self) -> AppResult<u32> {
        let Some((word, rest)) = self.0.split_first_chunk::<4>() else {
            return Err(error("分轨样本字段越界"));
        };
        self.0 = rest;
        Ok(u32::from_be_bytes(*word))
    }

    fn optional(&mut self, present: bool, fallback: u32) -> AppResult<u32> {
        if present { self.next() } else { Ok(fallback) }
    }
}

fn box_payload<'a>(bytes: &'a [u8], box_: &BoxHeader) -> &'a [u8] {
    &bytes[box_.start..box_.start + box_.size]
}

fn need(bytes: &[u8], parent: &BoxHeader, kind: &str) -> AppResult<BoxHeader> {
    find_box(bytes, parent.start, parent.start + parent.size, kind)
        .ok_or_else(|| error(&format!("缺少 {kind}")))
}

fn error(detail: &str) -> AppError {
    AppError::Media(format!("分轨读样本: {detail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_run_retains_signed_composition_time_in_decode_order() {
        let run = [
            0x0100_0000 | HAS_DATA_OFFSET | HAS_FIRST_FLAGS | HAS_SIZE | HAS_CTS,
            2,
            0,
            0,
            100,
            20,
            200,
            (-10i32) as u32,
        ]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect::<Vec<_>>();
        let fragment = Fragment {
            track: 1,
            dts: 100,
            offset: 16,
            media_end: 316,
            defaults: Defaults {
                duration: 40,
                size: 0,
                flags: NON_SYNC_SAMPLE,
            },
            run: &run,
        };
        let mut result = Vec::new();
        fragment.append(&mut result).unwrap();
        assert_eq!(
            result,
            [
                Packet {
                    bytes: 16..116,
                    dts: 100,
                    pts: 120,
                    duration: 40,
                    sync: true
                },
                Packet {
                    bytes: 116..316,
                    dts: 140,
                    pts: 130,
                    duration: 40,
                    sync: false
                },
            ]
        );
    }

    #[test]
    fn fragmented_run_rejects_media_overrun() {
        let run = [HAS_DATA_OFFSET | HAS_SIZE, 1, 0, 99u32]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>();
        let fragment = Fragment {
            track: 1,
            dts: 0,
            offset: 10,
            media_end: 20,
            defaults: Defaults {
                duration: 40,
                size: 0,
                flags: 0,
            },
            run: &run,
        };
        assert!(fragment.append(&mut Vec::new()).is_err());
    }
}
