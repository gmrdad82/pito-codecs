use super::boxes::{Cur, boxes, parse_box_header};
use super::caps::{
    box_extent, header_box, pcm_chunks, range_size, stbl_samples, stz2_fits, trun_samples,
};

const HEADER_BOUND: usize = 32;
const WALK_BOUND: usize = 32;
const SIZES_BOUND: usize = 4;
const SAMPLES: usize = 67_108_864;
const HEADER_BOX: u64 = 1_073_741_824;

fn no_message(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(18)]
fn mp4_box_header() {
    let data: [u8; HEADER_BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= HEADER_BOUND);
    if let Ok(h) = parse_box_header(&data[..len]) {
        assert!(h.header_len <= len as u64);
        assert!(h.size.is_none_or(|s| s >= h.header_len));
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(18)]
fn mp4_box_walk_step() {
    let data: [u8; WALK_BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= WALK_BOUND);
    let mut walk = boxes(&data[..len]);
    if let Some(Ok(b)) = walk.next() {
        assert!(
            walk.pos >= 8 && walk.pos <= len,
            "the walk left its container"
        );
        assert!(
            b.payload.len() + 8 <= walk.pos,
            "a box reaches past its end"
        );
        kani::cover!(!b.payload.is_empty(), "some box has a payload");
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(18)]
fn mp4_top_level_box() {
    let len: u64 = kani::any();
    let offset: u64 = kani::any();
    kani::assume(offset <= len && len - offset >= 8);
    let head: [u8; HEADER_BOUND] = kani::any();
    let n = (len - offset).min(HEADER_BOUND as u64) as usize;
    let Ok(h) = parse_box_header(&head[..n]) else {
        return;
    };
    let (at, body_len) = box_extent(offset, len, &h);
    assert!(at <= len && body_len <= len - at);
    let max: u64 = kani::any();
    kani::assume(max <= HEADER_BOX);
    if header_box(body_len, max).is_ok() {
        assert!(body_len <= HEADER_BOX, "a header box over the cap");
        match range_size(len, at, body_len) {
            Ok(size) => assert!(size as u64 == body_len),
            Err(_) => unreachable!("a box inside the file was refused"),
        }
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
fn mp4_sample_range() {
    let (len, offset, size): (u64, u64, u64) = (kani::any(), kani::any(), kani::any());
    if let Ok(n) = range_size(len, offset, size) {
        assert!(n as u64 == size && size <= len && offset <= len - size);
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
fn mp4_table_count() {
    let data = [0u8; 64];
    let len: usize = kani::any();
    let pos: usize = kani::any();
    kani::assume(len <= data.len() && pos <= len);
    let mut c = Cur::new(&data[..len], "table");
    c.pos = pos;
    let n: usize = kani::any();
    let which: u8 = kani::any();
    let entry = match which % 4 {
        0 => 4,
        1 => 8,
        2 => 12,
        _ => 20,
    };
    if c.check_count(n, entry).is_ok() {
        assert!(n <= (len - pos) / entry, "a table longer than its box");
    }
    let bits = match which % 3 {
        0 => 4,
        1 => 8,
        _ => 16,
    };
    if stz2_fits(n, bits, len - pos).is_ok() {
        assert!(n <= (len - pos) * 8 / bits, "sizes longer than their box");
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(6)]
fn mp4_sample_table() {
    let claimed: usize = kani::any();
    let capacity: u64 = kani::any();
    let const_size: u32 = kani::any();
    let sizes: [u32; SIZES_BOUND] = kani::any();
    let held: usize = kani::any();
    kani::assume(held <= SIZES_BOUND);
    let entry_half: u64 = kani::any();
    kani::assume(entry_half >= 1 && entry_half <= 8);
    let mut room: u64 = kani::any();
    let before = room;
    let result = stbl_samples(
        claimed,
        capacity,
        const_size,
        &sizes[..held],
        entry_half,
        &mut room,
    );
    assert!(room <= before);
    if let Ok(n) = result {
        assert!(n <= SAMPLES, "more samples than the cap");
        assert!(n <= claimed && n as u64 <= capacity);
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
fn mp4_pcm_chunks() {
    let chunks: usize = kani::any();
    let chunk_half: u64 = if kani::any() { 8 } else { 16 };
    let mut room: u64 = kani::any();
    let before = room;
    if let Ok(n) = pcm_chunks(chunks, chunk_half, &mut room) {
        assert!(n <= SAMPLES, "more chunks than the cap");
        assert!(n <= chunks && room <= before);
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
fn mp4_fragment_samples() {
    let data = [0u8; 64];
    let len: usize = kani::any();
    kani::assume(len <= data.len());
    let c = Cur::new(&data[..len], "trun");
    let n: u32 = kani::any();
    let tf: u32 = kani::any();
    let per = [0x100u32, 0x200, 0x400, 0x800]
        .iter()
        .filter(|&&f| tf & f != 0)
        .count()
        * 4;
    let have: usize = kani::any();
    kani::assume(have <= SAMPLES);
    let mut room: u64 = kani::any();
    let before = room;
    let result = trun_samples(
        &c,
        n as usize,
        per,
        tf,
        kani::any(),
        have,
        kani::any(),
        &mut room,
    );
    kani::cover!(result.is_ok() && n > 0, "some fragment is accepted");
    assert!(room <= before);
    if result.is_ok() {
        assert!(have + n as usize <= SAMPLES, "more samples than the cap");
        assert!(
            per == 0 || n as usize <= len / per,
            "a run longer than its box"
        );
    }
}
