use super::{Decoder, exif, frame_size};

const FRAME_BOUND: usize = 20;
const FILE_BOUND: usize = 24;
const EXIF_BOUND: usize = 32;
const PIXELS: u64 = 268_435_456;

fn no_message(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
fn jpeg_frame_size() {
    let body: [u8; FRAME_BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= FRAME_BOUND);
    let strict: bool = kani::any();
    let result = frame_size(&body[..len], strict);
    kani::cover!(
        result.is_ok() && strict,
        "some frame is accepted for decoding"
    );
    if let Ok(f) = result {
        let pixels = (f.width as u64) * (f.height as u64);
        assert!(f.width > 0 && f.height > 0, "a zero side was accepted");
        if strict {
            assert!(pixels <= PIXELS, "the accepted size is over the pixel cap");
        }
        assert!(
            f.large == (pixels > PIXELS),
            "a size over the pixel cap is not marked"
        );
        assert!(
            pixels <= PIXELS || !f.decodable(kani::any()),
            "a size over the pixel cap is decodable"
        );
        assert!(f.rest.len() == f.components * 3);
    }
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(26)]
fn jpeg_marker_and_segment() {
    let data: [u8; FILE_BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len >= 2 && len <= FILE_BOUND);
    kani::assume(data[0] == 0xff && data[1] == 0xd8);
    let Ok(mut d) = Decoder::new(&data[..len]) else {
        return;
    };
    let pos: usize = kani::any();
    kani::assume(pos <= len);
    d.pos = pos;
    if kani::any() {
        if d.marker().is_ok() {
            assert!(d.pos > pos && d.pos <= len);
        }
    } else if let Ok(body) = d.segment(kani::any()) {
        assert!(d.pos >= pos + 2 && d.pos <= len);
        assert!(body.len() + 2 == d.pos - pos);
    }
    std::mem::forget(d);
}

#[kani::proof]
#[kani::unwind(8)]
fn jpeg_exif_orientation() {
    let mut app1: [u8; EXIF_BOUND] = kani::any();
    app1[..6].copy_from_slice(b"Exif\0\0");
    let len: usize = kani::any();
    kani::assume(len <= EXIF_BOUND);
    if let Some(o) = exif::orientation(&app1[..len]) {
        assert!((1..=8).contains(&o));
    }
}
