//! Single-image HEIC covers. Grids, auxiliary images and transformed items
//! require a full HEIF renderer and must not be displayed as the first tile.

use crate::{
    r#box::{BoxHeader, parse_boxes},
    hevc,
};

pub struct HeicCover {
    pub width: u32,
    pub height: u32,
    pub annex_b: Vec<u8>,
    pub matrix: Option<u16>,
    pub full_range: Option<bool>,
}

pub const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;

pub fn heic_cover(data: &[u8]) -> Option<HeicCover> {
    if data.len() > MAX_COVER_BYTES || data.get(4..12)? != b"ftypheic" {
        return None;
    }
    let root = parse_boxes(data, 0, data.len());
    let meta = payload(data, &root, "meta")?.get(4..)?;
    let media = root.iter().find(|b| b.is("mdat"))?;
    let sample = primary_sample(data, meta, media)?;
    let properties = child(child(meta, "iprp")?, "ipco")?;
    let boxes = parse_boxes(properties, 0, properties.len());
    if boxes
        .iter()
        .any(|b| matches!(&b.kind, b"irot" | b"imir" | b"clap"))
    {
        return None;
    }
    let property = |kind: &str| payload(properties, &boxes, kind);
    let size = property("ispe")?.get(4..)?;
    let color = property("colr").and_then(|colr| colr.strip_prefix(b"nclx"));
    Some(HeicCover {
        width: u32_at(size, 0)?,
        height: u32_at(size, 4)?,
        annex_b: access_unit(property("hvcC")?, sample)?,
        matrix: color.and_then(|c| Some(u16::from_be_bytes(c.get(4..6)?.try_into().ok()?))),
        full_range: color.and_then(|c| Some(c.get(6)? & 0x80 != 0)),
    })
}

fn primary_sample<'a>(data: &'a [u8], meta: &[u8], media: &BoxHeader) -> Option<&'a [u8]> {
    let boxes = parse_boxes(meta, 0, meta.len());
    let primary = payload(meta, &boxes, "pitm")?.strip_prefix(&[0; 4])?;
    let info = payload(meta, &boxes, "iinf")?.strip_prefix(&[0, 0, 0, 0, 0, 1])?;
    let item = child(info, "infe")?;
    let single_hvc1 =
        item.first()? == &2 && item.get(4..6)? == primary && item.get(6..12)? == b"\0\0hvc1";
    if !single_hvc1 {
        return None;
    }
    let (start, len) = extent(payload(meta, &boxes, "iloc")?, primary)?;
    let end = start.checked_add(len)?;
    if start < media.start || end > media.start + media.size {
        return None;
    }
    data.get(start..end)
}

fn access_unit(config: &[u8], sample: &[u8]) -> Option<Vec<u8>> {
    let (params, length_size) = hevc::param_nalus_from_hvcc(config).ok()?;
    // The CDN emits a single length-prefixed IDR. Reject truncated samples
    // and extra pictures before passing any data to the native decoder.
    let nal = sample.get(length_size..)?;
    let length = sample[..length_size]
        .iter()
        .fold(0usize, |n, &b| (n << 8) | b as usize);
    if length != nal.len() || !hevc::is_random_access_nal(nal) {
        return None;
    }
    let mut annex_b = Vec::with_capacity(sample.len() + 256);
    for nal in params.iter().map(Vec::as_slice).chain([nal]) {
        annex_b.extend_from_slice(&[0, 0, 0, 1]);
        annex_b.extend_from_slice(nal);
    }
    Some(annex_b)
}

fn child<'a>(data: &'a [u8], kind: &str) -> Option<&'a [u8]> {
    payload(data, &parse_boxes(data, 0, data.len()), kind)
}

fn payload<'a>(data: &'a [u8], boxes: &[BoxHeader], kind: &str) -> Option<&'a [u8]> {
    let mut matches = boxes.iter().filter(|b| b.is(kind));
    let header = matches.next()?;
    matches
        .next()
        .is_none()
        .then(|| &data[header.start..header.start + header.size])
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// One local, contiguous extent. The CDN uses 32-bit offsets and lengths,
/// with either an absolute offset or an offset relative to a 32-bit base.
fn extent(iloc: &[u8], primary: &[u8]) -> Option<(usize, usize)> {
    if iloc.get(4)? != &0x44 || iloc.get(6..8)? != [0, 1] || iloc.get(8..10)? != primary {
        return None;
    }
    let location = match iloc[0] {
        0 => iloc.get(10..)?,
        1 => iloc.get(10..)?.strip_prefix(&[0, 0])?,
        _ => return None,
    }
    .strip_prefix(&[0, 0])?;
    let (base, extent) = match iloc[5] {
        0 => (0, location),
        0x40 => (u32_at(location, 0)?, location.get(4..)?),
        _ => return None,
    };
    let extent = extent.strip_prefix(&[0, 1])?;
    let start = base.checked_add(u32_at(extent, 0)?)? as usize;
    let len = u32_at(extent, 4)? as usize;
    Some((start, len))
}
