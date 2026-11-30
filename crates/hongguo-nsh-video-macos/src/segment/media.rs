use std::{
    ffi::c_void,
    ptr::{self, NonNull},
};

use hongguo_video::{
    fragmented::{Packet, PacketFormat},
    hevc::param_nalus_from_hvcc,
};
use objc2::encode::{Encode, Encoding};

const VALID: u32 = 1;
const SPECIAL_TIME_FLAGS: u32 = 0x1c;
const CLOCK_SCALE: i32 = 90_000;
const ASSURE_MEMORY: u32 = 1;
const AAC_PACKET_FRAMES: u32 = 1024;
const AAC_FORMAT: u32 = u32::from_be_bytes(*b"aac ");
const CF_NUMBER_I64: isize = 4;

type Ref = *mut c_void;

pub(super) struct Media(NonNull<c_void>);

impl Media {
    pub(super) fn retained(raw: *mut c_void) -> Option<Self> {
        NonNull::new(raw).map(Self)
    }
    fn result(status: i32, raw: Ref, action: &str) -> Result<Self, String> {
        if status == 0
            && let Some(raw) = NonNull::new(raw)
        {
            return Ok(Self(raw));
        }
        Err(format!("{action}: CoreMedia status {status}"))
    }

    pub(super) fn raw(&self) -> Ref {
        self.0.as_ptr()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        unsafe { CFRelease(self.raw()) }
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}

unsafe impl Encode for Time {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
    );
}

impl Time {
    pub(super) fn ticks(value: i64, scale: u32) -> Self {
        Self {
            value,
            scale: scale as i32,
            flags: VALID,
            epoch: 0,
        }
    }

    pub(super) fn at(seconds: f64) -> Self {
        Self::ticks(
            (seconds * f64::from(CLOCK_SCALE)).round() as i64,
            CLOCK_SCALE as u32,
        )
    }

    pub(super) fn seconds(self) -> Option<f64> {
        (self.flags & VALID != 0 && self.flags & SPECIAL_TIME_FLAGS == 0 && self.scale > 0)
            .then(|| self.value as f64 / f64::from(self.scale))
    }
}

#[repr(C)]
struct SampleTiming {
    duration: Time,
    pts: Time,
    dts: Time,
}

#[repr(C)]
struct AudioStream {
    sample_rate: f64,
    format: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits_per_channel: u32,
    reserved: u32,
}

pub(super) fn format(config: &PacketFormat) -> Result<Media, String> {
    match config {
        PacketFormat::Hevc {
            configuration,
            aspect,
            ..
        } => video_format(configuration, *aspect),
        PacketFormat::Aac {
            sampling_rate,
            channels,
            configuration,
        } => audio_format(*sampling_rate, u32::from(*channels), configuration),
    }
}

fn video_format(configuration: &[u8], aspect: Option<(u32, u32)>) -> Result<Media, String> {
    let (sets, length) = param_nalus_from_hvcc(configuration).map_err(|error| error.to_string())?;
    let ptrs = sets.iter().map(|set| set.as_ptr()).collect::<Vec<_>>();
    let sizes = sets.iter().map(Vec::len).collect::<Vec<_>>();
    let extensions = aspect.map(pixel_aspect).transpose()?;
    let mut result = ptr::null_mut();
    let status = unsafe {
        CMVideoFormatDescriptionCreateFromHEVCParameterSets(
            ptr::null_mut(),
            sets.len(),
            ptrs.as_ptr(),
            sizes.as_ptr(),
            length as i32,
            extensions.as_ref().map_or(ptr::null_mut(), Media::raw),
            &mut result,
        )
    };
    Media::result(status, result, "HEVC format")
}

fn pixel_aspect((horizontal, vertical): (u32, u32)) -> Result<Media, String> {
    let make_number = |number| {
        Media::retained(unsafe {
            CFNumberCreate(
                ptr::null_mut(),
                CF_NUMBER_I64,
                ptr::from_ref(&i64::from(number)).cast(),
            )
        })
        .ok_or_else(|| "Pixel aspect number allocation failed".to_owned())
    };
    let horizontal = make_number(horizontal)?;
    let vertical = make_number(vertical)?;
    let spacing = dictionary()?;
    let extensions = dictionary()?;
    unsafe {
        CFDictionarySetValue(
            spacing.raw(),
            kCVImageBufferPixelAspectRatioHorizontalSpacingKey,
            horizontal.raw(),
        );
        CFDictionarySetValue(
            spacing.raw(),
            kCVImageBufferPixelAspectRatioVerticalSpacingKey,
            vertical.raw(),
        );
        CFDictionarySetValue(
            extensions.raw(),
            kCVImageBufferPixelAspectRatioKey,
            spacing.raw(),
        );
    }
    Ok(extensions)
}

fn dictionary() -> Result<Media, String> {
    Media::retained(unsafe {
        CFDictionaryCreateMutable(
            ptr::null_mut(),
            0,
            ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast(),
            ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast(),
        )
    })
    .ok_or_else(|| "Format extensions allocation failed".to_owned())
}

fn audio_format(rate: u32, channels: u32, configuration: &[u8]) -> Result<Media, String> {
    let stream = AudioStream {
        sample_rate: f64::from(rate),
        format: AAC_FORMAT,
        flags: 0,
        bytes_per_packet: 0,
        frames_per_packet: AAC_PACKET_FRAMES,
        bytes_per_frame: 0,
        channels,
        bits_per_channel: 0,
        reserved: 0,
    };
    let mut result = ptr::null_mut();
    let status = unsafe {
        CMAudioFormatDescriptionCreate(
            ptr::null_mut(),
            &stream,
            0,
            ptr::null(),
            configuration.len(),
            configuration.as_ptr().cast(),
            ptr::null_mut(),
            &mut result,
        )
    };
    Media::result(status, result, "AAC format")
}

pub(super) fn sample(
    format: &Media,
    data: &[u8],
    packet: &Packet,
    scale: u32,
    offset: i64,
    hide: bool,
) -> Result<Media, String> {
    let mut block = ptr::null_mut();
    let status = unsafe {
        CMBlockBufferCreateWithMemoryBlock(
            ptr::null_mut(),
            ptr::null_mut(),
            data.len(),
            ptr::null_mut(),
            ptr::null(),
            0,
            data.len(),
            ASSURE_MEMORY,
            &mut block,
        )
    };
    let block = Media::result(status, block, "sample memory")?;
    let status =
        unsafe { CMBlockBufferReplaceDataBytes(data.as_ptr().cast(), block.raw(), 0, data.len()) };
    if status != 0 {
        return Err(format!("sample write: CoreMedia status {status}"));
    }
    let timing = SampleTiming {
        duration: Time::ticks(i64::from(packet.duration), scale),
        pts: Time::ticks(packet.pts + offset, scale),
        dts: Time::ticks(packet.dts + offset, scale),
    };
    let mut result = ptr::null_mut();
    let status = unsafe {
        CMSampleBufferCreateReady(
            ptr::null_mut(),
            block.raw(),
            format.raw(),
            1,
            1,
            &timing,
            1,
            &data.len(),
            &mut result,
        )
    };
    let result = Media::result(status, result, "sample creation")?;
    if hide || !packet.sync {
        unsafe {
            let array = CMSampleBufferGetSampleAttachmentsArray(result.raw(), 1);
            if !array.is_null() {
                let dict = CFArrayGetValueAtIndex(array, 0);
                if hide {
                    CFDictionarySetValue(dict, kCMSampleAttachmentKey_DoNotDisplay, kCFBooleanTrue);
                }
                if !packet.sync {
                    CFDictionarySetValue(dict, kCMSampleAttachmentKey_NotSync, kCFBooleanTrue);
                }
            }
        }
    }
    Ok(result)
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(reference: Ref);
    fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
    fn CFDictionarySetValue(dictionary: Ref, key: Ref, value: Ref);
    static kCFBooleanTrue: Ref;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreateMutable(
        allocator: Ref,
        capacity: isize,
        keys: *const c_void,
        values: *const c_void,
    ) -> Ref;
    fn CFNumberCreate(allocator: Ref, kind: isize, data: *const c_void) -> Ref;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVImageBufferPixelAspectRatioKey: Ref;
    static kCVImageBufferPixelAspectRatioHorizontalSpacingKey: Ref;
    static kCVImageBufferPixelAspectRatioVerticalSpacingKey: Ref;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMVideoFormatDescriptionCreateFromHEVCParameterSets(
        allocator: Ref,
        count: usize,
        pointers: *const *const u8,
        sizes: *const usize,
        header_length: i32,
        extensions: Ref,
        result: *mut Ref,
    ) -> i32;
    fn CMAudioFormatDescriptionCreate(
        allocator: Ref,
        stream: *const AudioStream,
        channel_layout_size: usize,
        channel_layout: *const c_void,
        cookie_size: usize,
        cookie: *const c_void,
        extensions: Ref,
        result: *mut Ref,
    ) -> i32;
    fn CMBlockBufferCreateWithMemoryBlock(
        allocator: Ref,
        memory: Ref,
        size: usize,
        block_allocator: Ref,
        source: *const c_void,
        offset: usize,
        length: usize,
        flags: u32,
        result: *mut Ref,
    ) -> i32;
    fn CMBlockBufferReplaceDataBytes(
        source: *const c_void,
        target: Ref,
        offset: usize,
        size: usize,
    ) -> i32;
    fn CMSampleBufferCreateReady(
        allocator: Ref,
        data: Ref,
        format: Ref,
        samples: isize,
        timing_count: isize,
        timing: *const SampleTiming,
        size_count: isize,
        sizes: *const usize,
        result: *mut Ref,
    ) -> i32;
    fn CMSampleBufferGetSampleAttachmentsArray(sample: Ref, create: u8) -> Ref;
    static kCMSampleAttachmentKey_NotSync: Ref;
    static kCMSampleAttachmentKey_DoNotDisplay: Ref;
}
