use std::sync::Arc;

use hongguo_common::{AppError, AppResult};
use hongguo_video::{
    r#box::{BoxHeader, find_box, parse_boxes},
    fragmented::{FragmentPackets, PacketTrack},
};

use crate::mp4::{
    EDIT_RATE_ONE, Edit, TrackSpec, build_moov, mdat_data_start, mdat_header, push_run,
};

/// Repack one bounded playback window as a seekable MP4 without decoding samples.
pub fn flatten_segment_window(bytes: Arc<[u8]>, movie_duration: u64) -> AppResult<Arc<[u8]>> {
    let packets = FragmentPackets::parse(bytes)?;
    let bytes = &packets.bytes;
    let file = parse_boxes(bytes, 0, bytes.len());
    let movie = file
        .iter()
        .find(|item| item.is("moov"))
        .ok_or_else(invalid)?;
    let tracks: Vec<_> = parse_boxes(bytes, movie.start, movie.start + movie.size)
        .into_iter()
        .filter(|item| item.is("trak"))
        .collect();
    let [video, audio] = tracks.as_slice() else {
        return Err(invalid());
    };
    let inputs = [&packets.video, &packets.audio];
    let tracks = [
        track_spec(bytes, video, &packets.video, movie_duration, true)?,
        track_spec(bytes, audio, &packets.audio, movie_duration, false)?,
    ];
    let mvhd = set_duration(read_box(bytes, movie, "mvhd")?, (16, 24), movie_duration)?;
    let mut offsets = inputs.map(|track| vec![0; track.packets.len()]);
    let ftyp = super::ftyp();
    let header = build_moov(&mvhd, &tracks, &offsets, false);
    let base = mdat_data_start(ftyp.len(), header.len(), false);
    let mut order: Vec<_> = inputs
        .iter()
        .enumerate()
        .flat_map(|(track, input)| {
            input
                .packets
                .iter()
                .enumerate()
                .map(move |(idx, packet)| (track, idx, &packet.bytes))
        })
        .collect();
    order.sort_unstable_by_key(|(_, _, range)| range.start);
    let mut cursor = base;
    for (track, idx, range) in &order {
        offsets[*track][*idx] = cursor;
        cursor += range.len() as u64;
    }
    if cursor > u64::from(u32::MAX) {
        return Err(invalid());
    }
    let mut output = Vec::with_capacity(cursor as usize);
    output.extend(ftyp);
    output.extend(build_moov(&mvhd, &tracks, &offsets, false));
    output.extend(mdat_header(cursor - base, false));
    for (_, _, range) in order {
        output.extend_from_slice(&bytes[range.clone()]);
    }
    Ok(output.into())
}

fn track_spec(
    bytes: &[u8],
    header: &BoxHeader,
    track: &PacketTrack,
    movie_duration: u64,
    is_video: bool,
) -> AppResult<TrackSpec> {
    let mut sizes = Vec::with_capacity(track.packets.len());
    let mut stts = Vec::new();
    let mut ctts = Vec::new();
    let mut stss = is_video.then(Vec::new);
    let mut dts = 0i64;
    for (index, packet) in track.packets.iter().enumerate() {
        if packet.dts != dts {
            return Err(AppError::Media("分段 MP4: 样本解码时间不连续".into()));
        }
        sizes.push(u32::try_from(packet.bytes.len()).map_err(|_| invalid())?);
        push_run(&mut stts, 1, packet.duration);
        let offset = i32::try_from(packet.pts - dts).map_err(|_| invalid())?;
        push_run(&mut ctts, 1, offset);
        if packet.sync
            && let Some(sync) = &mut stss
        {
            sync.push(index as u32 + 1);
        }
        dts += i64::from(packet.duration);
    }
    if ctts.len() == 1 && ctts[0].1 == 0 {
        ctts.clear();
    }
    Ok(TrackSpec {
        tkhd: set_duration(read_box(bytes, header, "tkhd")?, (20, 28), movie_duration)?,
        mdhd: set_duration(read_box(bytes, header, "mdhd")?, (16, 24), dts as u64)?,
        hdlr: read_box(bytes, header, "hdlr")?,
        stsd: read_box(bytes, header, "stsd")?,
        header: read_box(bytes, header, if is_video { "vmhd" } else { "smhd" })?,
        dinf: read_box(bytes, header, "dinf")?,
        sizes,
        stts,
        ctts,
        stss,
        edits: vec![Edit {
            segment_duration: movie_duration,
            media_time: track.edit_start,
            rate: EDIT_RATE_ONE,
        }],
    })
}

fn read_box(bytes: &[u8], parent: &BoxHeader, kind: &str) -> AppResult<Vec<u8>> {
    let item =
        find_box(bytes, parent.start, parent.start + parent.size, kind).ok_or_else(invalid)?;
    if item.header_size != 8 {
        return Err(invalid());
    }
    Ok(bytes[item.start - item.header_size..item.start + item.size].to_vec())
}

fn set_duration(mut bytes: Vec<u8>, at: (usize, usize), duration: u64) -> AppResult<Vec<u8>> {
    let (offset, value) = match bytes.get(8) {
        Some(0) => (
            at.0 + 8,
            u32::try_from(duration)
                .map_err(|_| invalid())?
                .to_be_bytes()
                .to_vec(),
        ),
        Some(1) => (at.1 + 8, duration.to_be_bytes().to_vec()),
        _ => return Err(invalid()),
    };
    bytes
        .get_mut(offset..offset + value.len())
        .ok_or_else(invalid)?
        .copy_from_slice(&value);
    Ok(bytes)
}

fn invalid() -> AppError {
    AppError::Media("分段 MP4: 无法重建 Windows 播放样本表".into())
}
