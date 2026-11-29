use crate::media::Result;
use crate::mp4::boxes::{BoxHeader, Cur};
use crate::mp4::{too_large, truncated};

pub(crate) const MAX_SAMPLES: usize = 1 << 26;
pub(crate) const MAX_EMPTY_SAMPLES: u64 = 1 << 16;
pub(crate) const MAX_HEADER_BOX: u64 = 1 << 30;

pub(crate) fn box_extent(offset: u64, len: u64, h: &BoxHeader) -> (u64, u64) {
    let size = h.size.unwrap_or(len - offset);
    let end = offset.saturating_add(size).min(len);
    let at = offset + h.header_len;
    (at, end.saturating_sub(at))
}

pub(crate) fn header_box(body_len: u64, max: u64) -> Result<()> {
    if body_len > max {
        return Err(too_large("header box"));
    }
    Ok(())
}

pub(crate) fn range_size(len: u64, offset: u64, size: u64) -> Result<usize> {
    let end = offset
        .checked_add(size)
        .ok_or_else(|| truncated("sample"))?;
    if end > len {
        return Err(truncated("sample data"));
    }
    Ok(size as usize)
}

pub(crate) fn stz2_fits(n: usize, bits: usize, remaining: usize) -> Result<()> {
    if n.checked_mul(bits)
        .is_none_or(|b| b.div_ceil(8) > remaining)
    {
        return Err(truncated("stz2"));
    }
    Ok(())
}

pub(crate) fn pcm_chunks(chunks: usize, chunk_half: u64, room: &mut u64) -> Result<usize> {
    if chunks > MAX_SAMPLES {
        return Err(too_large("chunk count"));
    }
    let fit = usize::try_from(*room / chunk_half).unwrap_or(usize::MAX);
    let chunks = chunks.min(fit);
    *room = room.saturating_sub((chunks as u64).saturating_mul(chunk_half));
    Ok(chunks)
}

pub(crate) fn stbl_samples(
    claimed: usize,
    capacity: u64,
    const_size: u32,
    sizes: &[u32],
    entry_half: u64,
    room: &mut u64,
) -> Result<usize> {
    let mut sample_count = claimed.min(usize::try_from(capacity).unwrap_or(usize::MAX));
    if const_size != 0 {
        let cost = const_size as u64 * 2;
        let fit = usize::try_from(*room / cost).unwrap_or(usize::MAX);
        sample_count = sample_count.min(fit);
        *room = room.saturating_sub((sample_count as u64).saturating_mul(cost));
    } else {
        let mut fit = 0usize;
        for &size in sizes.iter().take(sample_count) {
            let cost = size as u64 * 2 + entry_half;
            if cost > *room {
                break;
            }
            *room -= cost;
            fit += 1;
        }
        sample_count = fit;
    }
    if sample_count > MAX_SAMPLES {
        return Err(too_large("sample count"));
    }
    Ok(sample_count)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn trun_samples(
    c: &Cur,
    n: usize,
    per: usize,
    tf: u32,
    def_size: u32,
    have: usize,
    file_len: u64,
    room: &mut u64,
) -> Result<()> {
    let total = (have as u64).saturating_add(n as u64);
    if per > 0 {
        c.check_count(n, per)?;
    } else if def_size == 0 && total > (file_len / 64).max(MAX_EMPTY_SAMPLES) {
        return Err(too_large("trun sample count"));
    }
    let data = if tf & 0x200 == 0 { def_size as u64 } else { 0 };
    let cost = (per as u64 + data)
        .saturating_mul(2)
        .saturating_mul(n as u64);
    if cost > *room {
        return Err(too_large("trun sample count"));
    }
    *room -= cost;
    if have + n > MAX_SAMPLES {
        return Err(too_large("sample count"));
    }
    Ok(())
}
