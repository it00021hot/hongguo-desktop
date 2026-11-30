use std::ops::Range;

use aes::Aes128;
use aes::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use hongguo_common::{AppError, AppResult};

use crate::r#box::{BoxHeader, parse_boxes};

const BASE_IS_MOOF: u32 = 0x020000;
const EXPLICIT_BASE_OFFSET: u32 = 0x000001;
const SAMPLE_DESC_INDEX: u32 = 0x000002;
const DEFAULT_SAMPLE_DURATION: u32 = 0x000008;
const DATA_OFFSET: u32 = 0x000001;
const FIRST_SAMPLE_FLAGS: u32 = 0x000004;
const SAMPLE_DURATION: u32 = 0x000100;
const SAMPLE_SIZE: u32 = 0x000200;
const SAMPLE_FLAGS: u32 = 0x000400;
const SAMPLE_CTS: u32 = 0x000800;
const SUBSAMPLE_ENCRYPTION: u32 = 0x000002;

pub fn normalize_fragment(
    bytes: &mut [u8],
    sequence: u32,
    key: Option<&[u8; 16]>,
) -> AppResult<()> {
    let boxes = parse_boxes(bytes, 0, bytes.len());
    let moof = required(&boxes, "moof")?;
    let media = required(&boxes, "mdat")?;
    let children = children(bytes, moof);
    let header = required(&children, "mfhd")?;
    let track = required(&children, "traf")?;
    let track_children = parse_boxes(bytes, track.start, track.start + track.size);
    let tfhd = required(&track_children, "tfhd")?;
    let run = required(&track_children, "trun")?;
    let track_flags = flags(bytes, tfhd)?;
    if track_flags & BASE_IS_MOOF == 0 || track_flags & EXPLICIT_BASE_OFFSET != 0 {
        return Err(invalid("tfhd 必须使用相对片段偏移"));
    }
    let desc = if track_flags & SAMPLE_DESC_INDEX != 0 {
        Some(u32_at(payload(bytes, tfhd), 8)?)
    } else {
        None
    };
    if let Some(senc) = track_children.iter().find(|b| b.is("senc")) {
        if desc.is_some_and(|index| index != 1) {
            return Err(invalid("加密片段的样本描述不匹配"));
        }
        let key = key.ok_or_else(|| invalid("加密片段缺少密钥"))?;
        let samples = sample_ranges(bytes, moof, run, media)?;
        decrypt_samples(bytes, senc, &samples, key)?;
        for child in track_children
            .iter()
            .filter(|b| matches!(&b.kind, b"saiz" | b"saio" | b"senc"))
        {
            bytes[child.start - child.header_size + 4..child.start - child.header_size + 8]
                .copy_from_slice(b"free");
        }
    } else if desc != Some(2) {
        return Err(invalid("片段缺少保护信息或没有标记明文"));
    }
    put_u32(bytes, header.start + 4, sequence)?;
    if desc.is_some() {
        put_u32(bytes, tfhd.start + 8, 1)?;
    }
    Ok(())
}

pub fn fragment_decode_time(bytes: &[u8]) -> AppResult<u64> {
    let header = decode_time_box(bytes)?;
    match bytes[header.start] {
        0 => Ok(u64::from(u32_at(payload(bytes, &header), 4)?)),
        1 => Ok(u64::from_be_bytes(at(payload(bytes, &header), 4)?)),
        _ => Err(invalid("不支持的 tfdt 版本")),
    }
}

pub fn rebase_decode_time(bytes: &mut [u8], origin: u64) -> AppResult<()> {
    let header = decode_time_box(bytes)?;
    let time = fragment_decode_time(bytes)?
        .checked_sub(origin)
        .ok_or_else(|| invalid("片段时间早于窗口起点"))?;
    if bytes[header.start] == 0 {
        let short_time = u32::try_from(time).map_err(|_| invalid("tfdt 时间越界"))?;
        return put_u32(bytes, header.start + 4, short_time);
    }
    bytes[header.start + 4..header.start + 12].copy_from_slice(&time.to_be_bytes());
    Ok(())
}

pub fn trim_audio_tail(bytes: &mut [u8], media_end: u64) -> AppResult<()> {
    let start = fragment_decode_time(bytes)?;
    let boxes = parse_boxes(bytes, 0, bytes.len());
    let moof = children(bytes, required(&boxes, "moof")?);
    let traf = children(bytes, required(&moof, "traf")?);
    let tfhd = required(&traf, "tfhd")?;
    let trun = required(&traf, "trun")?;
    let header_flags = flags(bytes, tfhd)?;
    let run = payload(bytes, trun);
    let run_flags = flags(bytes, trun)?;
    if header_flags & EXPLICIT_BASE_OFFSET != 0 || media_end <= start {
        return Err(invalid("音频尾部没有有效样本"));
    }
    let original = u32_at(run, 4)?;
    let retained = if run_flags & SAMPLE_DURATION != 0 {
        let mut at = 8 + 4 * (run_flags & (DATA_OFFSET | FIRST_SAMPLE_FLAGS)).count_ones() as usize;
        let stride = sample_entry_size(run_flags);
        let mut decode = start;
        let mut retained = 0;
        while retained < original && decode < media_end {
            let duration = u64::from(u32_at(run, at)?);
            if duration == 0 {
                return Err(invalid("音频样本时长无效"));
            }
            decode = decode
                .checked_add(duration)
                .ok_or_else(|| invalid("音频时间越界"))?;
            retained += 1;
            at += stride;
        }
        retained
    } else {
        if header_flags & DEFAULT_SAMPLE_DURATION == 0 {
            return Err(invalid("音频片段缺少样本时长"));
        }
        let offset = 8 + 4 * usize::from(header_flags & SAMPLE_DESC_INDEX != 0);
        let duration = u64::from(u32_at(payload(bytes, tfhd), offset)?);
        if duration == 0 {
            return Err(invalid("音频样本时长无效"));
        }
        (media_end - start)
            .div_ceil(duration)
            .min(u64::from(original)) as u32
    };
    retain_run_samples(bytes, trun, original, retained)
}

fn sample_entry_size(flags: u32) -> usize {
    (flags & (SAMPLE_DURATION | SAMPLE_SIZE | SAMPLE_FLAGS | SAMPLE_CTS)).count_ones() as usize * 4
}

fn retain_run_samples(
    bytes: &mut [u8],
    trun: &BoxHeader,
    original: u32,
    retained: u32,
) -> AppResult<()> {
    let run_flags = flags(bytes, trun)?;
    let stride = sample_entry_size(run_flags);
    let removed = usize::try_from(original - retained)
        .map_err(|_| invalid("音频样本数越界"))?
        .checked_mul(stride)
        .filter(|length| *length <= trun.size)
        .ok_or_else(|| invalid("音频样本表越界"))?;
    // Keep following boxes and mdat offsets stable. One four-byte slot cannot hold a free box.
    if removed < 8 {
        return Ok(());
    }
    if trun.header_size != 8 {
        return Err(invalid("音频样本表使用不支持的扩展头"));
    }
    let size = trun.total_size - removed;
    let start = trun.start - trun.header_size;
    let free = start + size;
    put_u32(bytes, start, size as u32)?;
    put_u32(bytes, trun.start + 4, retained)?;
    put_u32(bytes, free, removed as u32)?;
    bytes[free + 4..free + 8].copy_from_slice(b"free");
    Ok(())
}

fn decode_time_box(bytes: &[u8]) -> AppResult<BoxHeader> {
    let boxes = parse_boxes(bytes, 0, bytes.len());
    let moof = children(bytes, required(&boxes, "moof")?);
    let traf = children(bytes, required(&moof, "traf")?);
    let header = required(&traf, "tfdt")?;
    if header.size < 8 {
        return Err(invalid("tfdt 不完整"));
    }
    Ok(header.clone())
}

fn sample_ranges(
    bytes: &[u8],
    moof: &BoxHeader,
    run: &BoxHeader,
    media: &BoxHeader,
) -> AppResult<Vec<Range<usize>>> {
    let data = payload(bytes, run);
    let flags = flags(bytes, run)?;
    if flags & (DATA_OFFSET | SAMPLE_SIZE) != DATA_OFFSET | SAMPLE_SIZE {
        return Err(invalid("trun 缺少样本大小或媒体偏移"));
    }
    let count = u32_at(data, 4)? as usize;
    let signed_offset = i32::from_be_bytes(at(data, 8)?);
    let mut offset = (moof.start - moof.header_size)
        .checked_add_signed(signed_offset as isize)
        .filter(|position| *position >= media.start)
        .ok_or_else(|| invalid("trun 媒体偏移越界"))?;
    let mut cursor = 12 + usize::from(flags & FIRST_SAMPLE_FLAGS != 0) * 4;
    let duration_field = usize::from(flags & SAMPLE_DURATION != 0) * 4;
    let entry_size = duration_field
        + 4
        + usize::from(flags & SAMPLE_FLAGS != 0) * 4
        + usize::from(flags & SAMPLE_CTS != 0) * 4;
    if data.len().saturating_sub(cursor) / entry_size < count {
        return Err(invalid("trun 样本表不完整"));
    }
    let mut ranges = Vec::with_capacity(count);
    for _ in 0..count {
        let size = u32_at(data, cursor + duration_field)? as usize;
        let end = offset
            .checked_add(size)
            .filter(|end| *end <= media.start + media.size)
            .ok_or_else(|| invalid("trun 样本越过 mdat"))?;
        ranges.push(offset..end);
        offset = end;
        cursor += entry_size;
    }
    Ok(ranges)
}

fn decrypt_samples(
    bytes: &mut [u8],
    senc: &BoxHeader,
    ranges: &[Range<usize>],
    key: &[u8; 16],
) -> AppResult<()> {
    let (before, media) = bytes.split_at_mut(senc.start + senc.size);
    let info = &before[senc.start..];
    let flags = u32_at(info, 0)?;
    if flags & !SUBSAMPLE_ENCRYPTION != 0 || u32_at(info, 4)? as usize != ranges.len() {
        return Err(invalid("senc 格式或样本数不匹配"));
    }
    let mut cursor = 8;
    for range in ranges {
        let mut ctr = Ctr128BE::<Aes128>::new(key.into(), &at::<16>(info, cursor)?.into());
        cursor += 16;
        let media_start = range
            .start
            .checked_sub(before.len())
            .ok_or_else(|| invalid("senc 与媒体区间相交"))?;
        let sample = &mut media[media_start..media_start + range.len()];
        if flags & SUBSAMPLE_ENCRYPTION == 0 {
            ctr.apply_keystream(sample);
        } else {
            cursor = decrypt_subsamples(info, cursor, sample, &mut ctr)?;
        }
    }
    if cursor != info.len() {
        return Err(invalid("senc 表长度与样本不符"));
    }
    Ok(())
}

fn decrypt_subsamples(
    info: &[u8],
    mut cursor: usize,
    sample: &mut [u8],
    cipher: &mut Ctr128BE<Aes128>,
) -> AppResult<usize> {
    let entries = u16::from_be_bytes(at(info, cursor)?);
    cursor += 2;
    let mut position = 0usize;
    for _ in 0..entries {
        let plain = u16::from_be_bytes(at(info, cursor)?) as usize;
        let encrypted = u32_at(info, cursor + 2)? as usize;
        cursor += 6;
        let start = position
            .checked_add(plain)
            .ok_or_else(|| invalid("明文子样本偏移溢出"))?;
        let end = start
            .checked_add(encrypted)
            .ok_or_else(|| invalid("密文子样本偏移溢出"))?;
        let range = sample
            .get_mut(start..end)
            .ok_or_else(|| invalid("子样本超出样本边界"))?;
        cipher.apply_keystream(range);
        position = end;
    }
    if entries > 0 && position != sample.len() {
        return Err(invalid("子样本表未覆盖完整样本"));
    }
    Ok(cursor)
}

fn children(bytes: &[u8], parent: &BoxHeader) -> Vec<BoxHeader> {
    parse_boxes(bytes, parent.start, parent.start + parent.size)
}
fn required<'a>(boxes: &'a [BoxHeader], kind: &str) -> AppResult<&'a BoxHeader> {
    let mut matches = boxes.iter().filter(|header| header.is(kind));
    let header = matches
        .next()
        .ok_or_else(|| AppError::Media(format!("分段 MP4 缺少 {kind}")))?;
    if matches.next().is_some() {
        return Err(AppError::Media(format!("分段 MP4 包含多个 {kind}")));
    }
    Ok(header)
}
fn payload<'a>(bytes: &'a [u8], header: &BoxHeader) -> &'a [u8] {
    &bytes[header.start..header.start + header.size]
}
fn flags(bytes: &[u8], hdr: &BoxHeader) -> AppResult<u32> {
    let value = u32_at(payload(bytes, hdr), 0)?;
    (value >> 24 == 0)
        .then_some(value)
        .ok_or_else(|| invalid("不支持的片段 box 版本"))
}
fn put_u32(bytes: &mut [u8], start: usize, value: u32) -> AppResult<()> {
    bytes
        .get_mut(start..start + 4)
        .ok_or_else(|| invalid("片段字段越界"))?
        .copy_from_slice(&value.to_be_bytes());
    Ok(())
}
fn u32_at(bytes: &[u8], offset: usize) -> AppResult<u32> {
    Ok(u32::from_be_bytes(at(bytes, offset)?))
}
fn at<const N: usize>(bytes: &[u8], offset: usize) -> AppResult<[u8; N]> {
    bytes
        .get(offset..offset + N)
        .and_then(|data| data.try_into().ok())
        .ok_or_else(|| invalid("片段字段越界"))
}
fn invalid(message: &str) -> AppError {
    AppError::Media(format!("分段 MP4: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::r#box::build_box;

    #[test]
    fn audio_tail_with_explicit_durations_keeps_samples_starting_before_cut() {
        let mut run = [
            (DATA_OFFSET | SAMPLE_DURATION | SAMPLE_SIZE).to_be_bytes(),
            4u32.to_be_bytes(),
            0u32.to_be_bytes(),
        ]
        .concat();
        for duration in [1024u32, 1024, 768, 1024] {
            run.extend_from_slice(&duration.to_be_bytes());
            run.extend_from_slice(&10u32.to_be_bytes());
        }
        let traf = [
            build_box(
                b"tfhd",
                &[BASE_IS_MOOF.to_be_bytes(), 2u32.to_be_bytes()].concat(),
            ),
            build_box(
                b"tfdt",
                &[0u32.to_be_bytes(), 10_000u32.to_be_bytes()].concat(),
            ),
            build_box(b"trun", &run),
        ]
        .concat();
        let mut bytes = build_box(b"moof", &build_box(b"traf", &traf));
        trim_audio_tail(&mut bytes, 12_048).unwrap();
        let top = parse_boxes(&bytes, 0, bytes.len());
        let movie = children(&bytes, &top[0]);
        let fields = children(&bytes, &movie[0]);
        let trimmed = required(&fields, "trun").unwrap();
        assert_eq!(u32_at(payload(&bytes, trimmed), 4).unwrap(), 2);
    }

    #[test]
    fn audio_run_trimming_keeps_a_valid_run_and_preserves_mdat_offset() {
        let count = 5u32;
        let expected = 2u32;
        let mut run = [
            (DATA_OFFSET | SAMPLE_SIZE).to_be_bytes(),
            count.to_be_bytes(),
            800u32.to_be_bytes(),
        ]
        .concat();
        for size in [100u32, 200, 300, 400, 500] {
            run.extend_from_slice(&size.to_be_bytes());
        }
        let mut bytes = build_box(b"trun", &run);
        let mdat_offset = bytes.len();
        bytes.extend(build_box(b"mdat", &[1, 2, 3]));
        let boxes = parse_boxes(&bytes, 0, bytes.len());
        retain_run_samples(&mut bytes, &boxes[0], count, expected).unwrap();
        let updated = parse_boxes(&bytes, 0, bytes.len());
        assert_eq!(
            updated.iter().map(|box_| box_.kind).collect::<Vec<_>>(),
            [*b"trun", *b"free", *b"mdat"]
        );
        assert_eq!(updated[2].start - updated[2].header_size, mdat_offset);
        assert_eq!(u32_at(payload(&bytes, &updated[0]), 4).unwrap(), expected);
        assert_eq!(u32_at(payload(&bytes, &updated[0]), 8).unwrap(), 800);
        assert_eq!(updated[0].size, 12 + expected as usize * 4);
    }
}
