use hongguo_common::{AppError, AppResult};

use crate::r#box::{BoxHeader, build_box, parse_boxes};

pub fn align_initialization(
    initialization: &mut [u8],
    video_trim: u64,
    audio_trim: u64,
    movie_duration_ticks: u64,
) -> AppResult<()> {
    let file = parse_boxes(initialization, 0, initialization.len());
    let movie = children(initialization, need(&file, b"moov")?);
    let tracks: Vec<_> = movie.iter().filter(|header| header.is("trak")).collect();
    let [video, audio] = tracks.as_slice() else {
        return Err(error("对齐需要一个视频轨和一个音频轨"));
    };
    set_edit(initialization, video, video_trim, movie_duration_ticks)?;
    set_edit(initialization, audio, audio_trim, movie_duration_ticks)
}

fn set_edit(init: &mut [u8], track: &BoxHeader, trim: u64, duration: u64) -> AppResult<()> {
    let track = children(init, track);
    let edits = children(init, need(&track, b"edts")?);
    let list = need(&edits, b"elst")?;
    if field(init, list, 4)? != 1 {
        return Err(error("对齐需要单段播放编辑表"));
    }
    match init[list.start] {
        0 if list.size == 20 => {
            let previous = field(init, list, 12)? as i32;
            let start = shifted_start(i64::from(previous), trim)?;
            let start = i32::try_from(start).map_err(|_| error("媒体编辑偏移越界"))?;
            let duration = u32::try_from(duration).map_err(|_| error("媒体编辑时长越界"))?;
            init[list.start + 8..list.start + 12].copy_from_slice(&duration.to_be_bytes());
            init[list.start + 12..list.start + 16].copy_from_slice(&start.to_be_bytes());
        }
        1 if list.size == 28 => {
            let bytes = &mut init[list.start + 16..list.start + 24];
            let previous = i64::from_be_bytes(bytes[..].try_into().expect("eight bytes"));
            let start = shifted_start(previous, trim)?;
            bytes.copy_from_slice(&start.to_be_bytes());
            init[list.start + 8..list.start + 16].copy_from_slice(&duration.to_be_bytes());
        }
        _ => return Err(error("不支持的媒体编辑表")),
    }
    Ok(())
}

fn shifted_start(previous: i64, trim: u64) -> AppResult<i64> {
    let start = u64::try_from(previous)
        .ok()
        .and_then(|previous| previous.checked_add(trim))
        .and_then(|total| i64::try_from(total).ok())
        .ok_or_else(|| error("媒体编辑偏移越界"))?;
    Ok(start)
}

pub fn merge_initialization(video: &[u8], audio: &[u8]) -> AppResult<Vec<u8>> {
    let video_file = parse_boxes(video, 0, video.len());
    let video_movie = children(video, need(&video_file, b"moov")?);
    let audio_file = parse_boxes(audio, 0, audio.len());
    let audio_movie = children(audio, need(&audio_file, b"moov")?);
    let movie_header = full_box(video, need(&video_movie, b"mvhd")?);
    let video_track = clean_track(video, need(&video_movie, b"trak")?, b"encv")?;
    let audio_track = clean_track(audio, need(&audio_movie, b"trak")?, b"enca")?;
    let video_ext = children(video, need(&video_movie, b"mvex")?);
    let audio_ext = children(audio, need(&audio_movie, b"mvex")?);
    let video_defaults = need(&video_ext, b"trex")?;
    let audio_defaults = need(&audio_ext, b"trex")?;
    if field(video, video_defaults, 4)? == field(audio, audio_defaults, 4)? {
        return Err(error("音视频轨道 ID 重复"));
    }
    let defaults = build_box(
        b"mvex",
        &[
            full_box(video, video_defaults),
            full_box(audio, audio_defaults),
        ]
        .concat(),
    );
    let movie = build_box(
        b"moov",
        &[movie_header, &video_track, &audio_track, &defaults].concat(),
    );
    Ok([full_box(video, need(&video_file, b"ftyp")?), &movie].concat())
}

fn clean_track(init: &[u8], box_header: &BoxHeader, protected: &[u8; 4]) -> AppResult<Vec<u8>> {
    let payload = match &box_header.kind {
        b"trak" | b"mdia" | b"minf" | b"stbl" => clean_container(init, box_header, protected)?,
        b"stsd" => clear_description(init, box_header, protected)?,
        _ => return Ok(full_box(init, box_header).to_vec()),
    };
    Ok(build_box(&box_header.kind, &payload))
}

fn clean_container(init: &[u8], box_header: &BoxHeader, protected: &[u8; 4]) -> AppResult<Vec<u8>> {
    let mut rewritten = Vec::new();
    for child in children(init, box_header) {
        rewritten.extend(clean_track(init, &child, protected)?);
    }
    Ok(rewritten)
}

fn clear_description(
    init: &[u8],
    container: &BoxHeader,
    protected: &[u8; 4],
) -> AppResult<Vec<u8>> {
    if field(init, container, 4)? != 2 {
        return Err(error("stsd 没有预期的加密和明文描述"));
    }
    let entries = parse_boxes(init, container.start + 8, container.start + container.size);
    let [denied, clear] = entries.as_slice() else {
        return Err(error("stsd 样本描述数不匹配"));
    };
    let expected = if protected == b"encv" {
        matches!(&clear.kind, b"hvc1" | b"hev1")
    } else {
        &clear.kind == b"mp4a"
    };
    if &denied.kind != protected || !expected {
        return Err(error("stsd 编码组合不支持"));
    }
    let full_flags = &init[container.start..container.start + 4];
    Ok([full_flags, &1u32.to_be_bytes(), full_box(init, clear)].concat())
}

fn field(data: &[u8], header: &BoxHeader, offset: usize) -> AppResult<u32> {
    let end = offset + 4;
    if end > header.size {
        return Err(error("初始化片段字段不完整"));
    }
    Ok(u32::from_be_bytes(
        data[header.start + offset..header.start + end]
            .try_into()
            .expect("four bytes"),
    ))
}

fn children(data: &[u8], header: &BoxHeader) -> Vec<BoxHeader> {
    parse_boxes(data, header.start, header.start + header.size)
}

fn need<'a>(boxes: &'a [BoxHeader], kind: &[u8; 4]) -> AppResult<&'a BoxHeader> {
    let mut matches = boxes.iter().filter(|header| &header.kind == kind);
    let header = matches
        .next()
        .ok_or_else(|| error("初始化片段缺少必需的 box"))?;
    if matches.next().is_some() {
        return Err(error("初始化片段包含重复的 box"));
    }
    Ok(header)
}

fn full_box<'a>(data: &'a [u8], header: &BoxHeader) -> &'a [u8] {
    &data[header.start - header.header_size..header.start + header.size]
}

fn error(detail: &str) -> AppError {
    AppError::Media(format!("分段 MP4: {detail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO_EDIT: u32 = 3584;
    const AUDIO_EDIT: u32 = 2048;
    const AUDIO_LEAD: u64 = 220_147;
    const WINDOW_MS: u64 = 15_000;

    fn track(edit: u32) -> Vec<u8> {
        let rate = 1u32 << 16;
        let entry = [
            0u32.to_be_bytes(),
            1u32.to_be_bytes(),
            2_830_000u32.to_be_bytes(),
            edit.to_be_bytes(),
            rate.to_be_bytes(),
        ]
        .concat();
        build_box(b"trak", &build_box(b"edts", &build_box(b"elst", &entry)))
    }

    #[test]
    fn rebased_window_crops_audio_preroll_without_shifting_video() {
        let mut movie = build_box(b"moov", &[track(VIDEO_EDIT), track(AUDIO_EDIT)].concat());
        align_initialization(&mut movie, 0, AUDIO_LEAD, WINDOW_MS).unwrap();
        let root = parse_boxes(&movie, 0, movie.len());
        let entries = children(&movie, &root[0]);
        let edit_fields: Vec<_> = entries
            .iter()
            .map(|track| {
                let edits = children(&movie, track);
                let children = children(&movie, &edits[0]);
                (
                    field(&movie, &children[0], 8).unwrap(),
                    field(&movie, &children[0], 12).unwrap(),
                )
            })
            .collect();
        assert_eq!(
            edit_fields,
            [
                (WINDOW_MS as u32, VIDEO_EDIT),
                (WINDOW_MS as u32, AUDIO_EDIT + AUDIO_LEAD as u32)
            ]
        );
    }
}
