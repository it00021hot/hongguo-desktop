//! chunk → 样本 的换算：`stsz` 只给样本**大小**、`stco`/`co64` 只给 chunk **起点**，
//! 中间缺的一环 `stsc`（「每个 chunk 装几个样本」）由本模块补上。
//! 缺了这一步 `samples[i].0` 会全停在 0、解密去读文件头——**不报错**，产物全是噪声。

use super::sample_table::TrackInfo;

/// 从 `stsc` 读「每 chunk 多少样本」：version+flags(4) | entry_count(4) | entries(first_chunk 4, samples_per_chunk 4, sample_description_index 4)。
/// 只保留前两个字段——`sample_description_index` 在单描述轨道上恒为 1。
pub(super) fn read_stsc(data: &[u8], start: usize, size: usize, info: &mut TrackInfo) {
    if size < 8 {
        return;
    }
    // 畸形 count 防御（口径同 timing::read_entry_count）：卡到 box 容量内
    let count = (u32::from_be_bytes([
        data[start + 4],
        data[start + 5],
        data[start + 6],
        data[start + 7],
    ]) as usize)
        .min(size.saturating_sub(8) / 12)
        .min(data.len());

    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let at = start + 8 + i * 12;
        if at + 12 > start + size {
            break;
        }
        let rd = |o: usize| {
            u32::from_be_bytes([
                data[at + o],
                data[at + o + 1],
                data[at + o + 2],
                data[at + o + 3],
            ])
        };
        entries.push((rd(0), rd(4)));
    }
    // 后续按 chunk 顺序推进到最新生效规则；同起点保持输入顺序。
    entries.sort_by_key(|(first, _)| *first);
    info.stsc = entries;
}

/// 用 `stsc` + `stco` 把 chunk 偏移展开成每个样本的绝对偏移。
/// 缺了 `stsc` 的「每 chunk 装几个样本」，`samples[i].0` 会全停在 0、解密读文件头——**不报错，但产物是乱码**。
pub(super) fn resolve_sample_offsets(info: &mut TrackInfo) {
    if info.chunk_offsets.is_empty() || info.stsc.is_empty() || info.samples.is_empty() {
        return;
    }

    let mut rules = info.stsc.iter().peekable();
    let mut per_chunk = 0;
    let mut samples = info.samples.iter_mut();

    for (chunk_index, &chunk_start) in info.chunk_offsets.iter().enumerate() {
        let chunk_no = chunk_index as u32 + 1;
        while let Some(&(_, count)) = rules.next_if(|entry| entry.0 <= chunk_no) {
            per_chunk = count;
        }

        let mut at = chunk_start;
        for _ in 0..per_chunk {
            let Some((offset, size)) = samples.next() else {
                return;
            };
            *offset = at;
            at += *size;
        }
    }

    for (offset, _) in samples {
        *offset = 0;
    }
}
