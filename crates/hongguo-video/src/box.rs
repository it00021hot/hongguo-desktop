//! MP4 box 树解析：每个 box 是 `[4 字节长度][4 字节类型][载荷]`；
//! 长度为 1 表示真实长度是 64 位（largesize）、为 0 表示「到文件末尾」，两种都必须正确处理否则解析错位。

use hongguo_common::{AppError, AppResult};

/// 用回调逐个读顶层 box 头，找到 `moov` 后整块读入，返回 `(moov 的文件偏移, moov 字节)`。
/// `moov` 在文件头或尾都能找到；不依赖数据来源，也不依赖编码。
pub fn read_moov_at(
    file_size: u64,
    mut read: impl FnMut(u64, u64, &mut Vec<u8>) -> AppResult<()>,
) -> AppResult<(u64, Vec<u8>)> {
    let mut pos = 0u64;
    let mut header = Vec::with_capacity(16);
    while file_size.saturating_sub(pos) >= 8 {
        read(pos, 8, &mut header)?;
        if header.len() != 8 {
            return Err(AppError::Media("MP4 box 头不完整".into()));
        }
        let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
        let is_moov = &header[4..8] == b"moov";
        let (box_size, header_len) = match size32 {
            1 => {
                if file_size - pos < 16 {
                    return Err(AppError::Media("MP4 扩展头长度越界".into()));
                }
                read(pos + 8, 8, &mut header)?;
                if header.len() != 8 {
                    return Err(AppError::Media("MP4 扩展头不完整".into()));
                }
                (
                    u64::from_be_bytes(header[..8].try_into().expect("8 字节")),
                    16u64,
                )
            }
            0 => (file_size - pos, 8u64),
            n => (u64::from(n), 8u64),
        };
        if box_size < header_len || box_size > file_size - pos {
            return Err(AppError::Media("MP4 box 长度越界".into()));
        }
        if is_moov {
            read(pos, box_size, &mut header)?;
            if header.len() as u64 != box_size {
                return Err(AppError::Media("MP4 moov 不完整".into()));
            }
            return Ok((pos, header));
        }
        pos += box_size;
    }
    Err(AppError::Media("找不到 moov".into()))
}

/// 一个 box 的头部。
#[derive(Debug, Clone, PartialEq)]
pub struct BoxHeader {
    /// box 类型，如 `moov` / `trak`
    pub kind: [u8; 4],
    /// 载荷在文件中的绝对偏移
    pub start: usize,
    /// 载荷长度
    pub size: usize,
    /// 整个 box（含头部）的长度
    pub total_size: usize,
    /// 头部本身的长度：常规 box 是 8，largesize 是 16——把载荷连头带尾原样取出时需要它，直接减 8 在 largesize box 上会错位。
    pub header_size: usize,
}

impl BoxHeader {
    /// 类型转成字符串，便于比较。
    pub fn kind_str(&self) -> String {
        String::from_utf8_lossy(&self.kind).to_string()
    }

    /// 是否是指定类型。
    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind.as_bytes()
    }
}

/// 解析 `[start, end)` 区间内的 box 列表。
pub fn parse_boxes(data: &[u8], start: usize, end: usize) -> Vec<BoxHeader> {
    let mut out = Vec::new();
    let mut pos = start;

    while pos + 8 <= end {
        let size32 =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];

        let (payload_size, header_size) = match size32 {
            // size == 1：真实长度在紧跟其后的 8 字节
            1 => {
                if pos + 16 > end {
                    break;
                }
                let large = u64::from_be_bytes([
                    data[pos + 8],
                    data[pos + 9],
                    data[pos + 10],
                    data[pos + 11],
                    data[pos + 12],
                    data[pos + 13],
                    data[pos + 14],
                    data[pos + 15],
                ]) as usize;
                (large.saturating_sub(16), 16)
            }
            // size == 0：延伸到区间末尾
            0 => (end - pos - 8, 8),
            n => (n.saturating_sub(8), 8),
        };

        let payload_start = pos + header_size;
        // 载荷越界说明文件被截断，停止解析而不是读越界
        if payload_start > end || payload_start + payload_size > end {
            break;
        }

        out.push(BoxHeader {
            kind,
            start: payload_start,
            size: payload_size,
            total_size: header_size + payload_size,
            header_size,
        });

        pos = payload_start + payload_size;
        // 不需要「防停滞」守卫：header_size ≥ 8，pos 每次至少前进 8（size==0 分支也把 pos 推到 end）；
        // 曾放过守卫，把载荷为空的合法 box（恰好 8 字节的 free）误判成停滞、其后所有 box 消失
    }

    out
}

/// 递归查找第一个指定类型的 box。
pub fn find_box(data: &[u8], start: usize, end: usize, kind: &str) -> Option<BoxHeader> {
    for b in parse_boxes(data, start, end) {
        if b.is(kind) {
            return Some(b);
        }
        if matches!(
            b.kind_str().as_str(),
            "moov" | "trak" | "mdia" | "minf" | "stbl" | "moof" | "traf" | "edts"
        ) && let Some(found) = find_box(data, b.start, b.start + b.size, kind)
        {
            return Some(found);
        }
    }
    None
}

/// 构造一个 box 的字节表示。
pub fn build_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_bytes(file: &[u8]) -> AppResult<(u64, Vec<u8>)> {
        read_moov_at(file.len() as u64, |offset, size, bytes| {
            bytes.clear();
            bytes.extend_from_slice(&file[offset as usize..(offset + size) as usize]);
            Ok(())
        })
    }

    #[test]
    fn moov_can_precede_or_follow_media_data() {
        let moov = build_box(b"moov", b"metadata");
        let mdat = build_box(b"mdat", b"not read into memory");
        let leading = [moov.as_slice(), mdat.as_slice()].concat();
        let trailing = [mdat.as_slice(), moov.as_slice()].concat();
        assert_eq!(from_bytes(&leading).unwrap(), (0, moov.clone()));
        assert_eq!(from_bytes(&trailing).unwrap(), (mdat.len() as u64, moov));
    }

    #[test]
    fn moov_accepts_extended_and_end_of_file_sizes() {
        let extended = [b"\0\0\0\x01moov".as_slice(), &17_u64.to_be_bytes(), b"x"].concat();
        let until_eof = b"\0\0\0\0moovx";
        assert_eq!(from_bytes(&extended).unwrap(), (0, extended));
        assert_eq!(from_bytes(until_eof).unwrap(), (0, until_eof.to_vec()));
    }

    #[test]
    fn moov_rejects_missing_invalid_and_incomplete_boxes() {
        for input in [b"".as_slice(), b"\0\0\0\x10moov", b"\0\0\0\x01moov"] {
            assert!(matches!(from_bytes(input), Err(AppError::Media(_))));
        }
        assert!(matches!(
            read_moov_at(8, |_, _, _| Ok(())),
            Err(AppError::Media(_))
        ));
    }
}
