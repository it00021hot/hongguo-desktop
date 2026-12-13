//! NSH tries WIC first and calls image::load_from_memory on its decode worker
//! when Windows lacks a codec. Keep signed URLs and the NSH image cache intact.

use hongguo_hevc::{Decoder, syntax::Parser};
use hongguo_media_types::{ChromaSampling, NativeFrame};
use hongguo_video::heif::{HeicCover, MAX_COVER_BYTES, heic_cover};
use image::{ColorType, ImageDecoder, ImageError, ImageResult, error::DecodingError, hooks};
use std::io::Read;

const MAX_SIDE: u32 = 4096;

pub(super) fn register_heic_decoder() {
    let hook: hooks::DecodingHook = Box::new(|reader| {
        let mut bytes = Vec::new();
        reader
            .take(MAX_COVER_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        let cover = heic_cover(&bytes).ok_or_else(|| invalid("unsupported HEIC cover"))?;
        if !(1..=MAX_SIDE).contains(&cover.width) || !(1..=MAX_SIDE).contains(&cover.height) {
            return Err(invalid("invalid HEIC dimensions"));
        }
        Ok(Box::new(CoverDecoder(cover)))
    });
    if hooks::register_decoding_hook("heic".into(), hook) {
        // Ignore the variable length of the ftyp box.
        hooks::register_format_detection_hook("heic".into(), b"\0\0\0\0ftypheic", Some(&[0; 4]));
    }
}

struct CoverDecoder(HeicCover);

impl ImageDecoder for CoverDecoder {
    fn dimensions(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    fn color_type(&self) -> ColorType {
        ColorType::Rgba8
    }

    fn read_image(self, buf: &mut [u8]) -> ImageResult<()> {
        let cover = self.0;
        let format = Parser::new()
            .picture(&cover.annex_b)
            .map_err(invalid)?
            .ok_or_else(|| invalid("missing HEIC picture"))?
            .descriptor;
        let size = (cover.width as usize, cover.height as usize);
        if format.width > MAX_SIDE as usize
            || format.height > MAX_SIDE as usize
            || format.bit_depth != 8
            || (format.crop.width, format.crop.height) != size
        {
            return Err(invalid("unsupported HEIC dimensions or precision"));
        }
        let mut decoder = Decoder::new(1, 1).map_err(invalid)?;
        let mut frames = decoder.decode(&cover.annex_b, 0).map_err(invalid)?;
        frames.extend(decoder.drain().map_err(invalid)?);
        let [frame] = frames.as_slice() else {
            return Err(invalid("expected one HEIC picture"));
        };
        if (frame.width, frame.height) != size
            || frame.bit_depth != 8
            || frame.chroma != ChromaSampling::Yuv420
        {
            return Err(invalid("unexpected HEIC output format"));
        }
        rgba(&cover, frame, buf)
    }

    fn read_image_boxed(self: Box<Self>, buf: &mut [u8]) -> ImageResult<()> {
        (*self).read_image(buf)
    }
}

fn rgba(cover: &HeicCover, frame: &NativeFrame, buf: &mut [u8]) -> ImageResult<()> {
    let [y, u, v] = frame.planes.as_slice() else {
        return Err(invalid("missing HEIC planes"));
    };
    let (width, height) = (frame.width, frame.height);
    if buf.len() != width * height * 4
        || [u, v]
            .iter()
            .any(|p| p.width < width.div_ceil(2) || p.height < height.div_ceil(2))
    {
        return Err(invalid("invalid HEIC plane dimensions"));
    }
    // nclx takes precedence over the HEVC VUI. The CDN's sRGB ICC covers
    // omit the matrix and use BT.601. Fixed-point coefficients are scaled by 256.
    let matrix = cover
        .matrix
        .or(frame.color.matrix.map(u16::from))
        .unwrap_or(6);
    let full = cover.full_range.or(frame.color.full_range).unwrap_or(false);
    let (offset, scale, rv, gu, gv, bu) = match (matrix, full) {
        (5 | 6, false) => (16, 298, 409, 100, 208, 516),
        (5 | 6, true) => (0, 256, 359, 88, 183, 454),
        (1, false) => (16, 298, 459, 55, 136, 541),
        (1, true) => (0, 256, 403, 48, 120, 475),
        _ => return Err(invalid("unsupported HEIC color matrix")),
    };
    let channel = |n: i32| ((n + 128) >> 8).clamp(0, 255) as u8;
    for (row, dst) in buf.chunks_exact_mut(width * 4).enumerate() {
        for (col, pixel) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let luma = (i32::from(y.data[row * y.stride + col]) - offset) * scale;
            let cb = i32::from(u.data[row / 2 * u.stride + col / 2]) - 128;
            let cr = i32::from(v.data[row / 2 * v.stride + col / 2]) - 128;
            *pixel = [
                channel(luma + rv * cr),
                channel(luma - gu * cb - gv * cr),
                channel(luma + bu * cb),
                255,
            ];
        }
    }
    Ok(())
}

fn invalid(reason: impl ToString) -> ImageError {
    ImageError::Decoding(DecodingError::new(
        image::error::ImageFormatHint::Name("HEIC".into()),
        reason.to_string(),
    ))
}
