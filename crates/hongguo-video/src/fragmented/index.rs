use std::num::NonZeroU32;
use std::ops::Range;

use hongguo_common::{AppError, AppResult};

use crate::r#box::parse_boxes;

const INDEX_ENTRY_BYTES: usize = 12;
const REFERENCE_TYPE: u32 = 1 << 31;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentReference {
    pub bytes: Range<u64>,
    pub earliest_pts: u64,
    pub duration: u32,
    pub sap: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentIndex {
    pub reference_id: u32,
    pub timescale: NonZeroU32,
    pub references: Vec<SegmentReference>,
}

impl SegmentIndex {
    pub fn parse(container: &[u8], offset: u64) -> AppResult<Self> {
        let header = parse_boxes(container, 0, container.len())
            .into_iter()
            .find(|header| header.is("sidx"))
            .ok_or_else(|| invalid("找不到 sidx"))?;
        let end = header.start + header.size;
        let data = &container[header.start..end];
        let reference_id = u32_at(data, 4)?;
        let timescale =
            NonZeroU32::new(u32_at(data, 8)?).ok_or_else(|| invalid("sidx 时间单位不能为零"))?;
        let (time, first_offset, next) = timing(data)?;
        let count = u16::from_be_bytes(at(data, next + 2)?) as usize;
        let entries = data
            .get(next + 4..)
            .ok_or_else(|| invalid("sidx 缺少引用表"))?;
        if count == 0 || entries.len() != count * INDEX_ENTRY_BYTES {
            return Err(invalid("sidx 引用表长度不匹配"));
        }
        let first = checked_add(checked_add(offset, end as u64)?, first_offset)?;
        let references = references(entries, first, time)?;
        Ok(Self {
            reference_id,
            timescale,
            references,
        })
    }
}

fn timing(data: &[u8]) -> AppResult<(u64, u64, usize)> {
    match data.first() {
        Some(0) => Ok((
            u64::from(u32_at(data, 12)?),
            u64::from(u32_at(data, 16)?),
            20,
        )),
        Some(1) => Ok((
            u64::from_be_bytes(at(data, 12)?),
            u64::from_be_bytes(at(data, 20)?),
            28,
        )),
        _ => Err(invalid("不支持的 sidx 版本")),
    }
}

fn references(data: &[u8], mut start: u64, mut time: u64) -> AppResult<Vec<SegmentReference>> {
    let mut references = Vec::with_capacity(data.len() / INDEX_ENTRY_BYTES);
    for entry in data.as_chunks::<INDEX_ENTRY_BYTES>().0 {
        let size = u32_at(entry, 0)?;
        let duration = u32_at(entry, 4)?;
        if size == 0 || duration == 0 || size & REFERENCE_TYPE != 0 {
            return Err(invalid("sidx 不是直接媒体片段引用"));
        }
        let end = checked_add(start, u64::from(size))?;
        references.push(SegmentReference {
            bytes: start..end,
            earliest_pts: time,
            duration,
            sap: u32_at(entry, 8)?,
        });
        start = end;
        time = checked_add(time, u64::from(duration))?;
    }
    Ok(references)
}

fn u32_at(data: &[u8], offset: usize) -> AppResult<u32> {
    Ok(u32::from_be_bytes(at(data, offset)?))
}

fn at<const N: usize>(data: &[u8], offset: usize) -> AppResult<[u8; N]> {
    data.get(offset..offset + N)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| invalid("sidx 字段越界"))
}

fn checked_add(base: u64, delta: u64) -> AppResult<u64> {
    base.checked_add(delta)
        .ok_or_else(|| invalid("sidx 区间溢出"))
}

fn invalid(reason: &str) -> AppError {
    AppError::Media(format!("分段 MP4: {reason}"))
}
