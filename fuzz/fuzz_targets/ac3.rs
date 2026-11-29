#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::ac3::{self, Decoder};

fuzz_target!(|data: &[u8]| {
    let _ = ac3::info(data);
    let _ = ac3::refused(data);
    let _ = ac3::packet_frames(data);
    let channels = u16::from(data.first().copied().unwrap_or(2));
    let mut decoder = Decoder::new(48_000, channels);
    let mut out = Vec::new();
    let _ = decoder.decode_into(data, &mut out);
    let mut rest = data;
    for _ in 0..32 {
        let Some(len) = ac3::frame_len(rest).filter(|&n| n > 0 && n <= rest.len()) else {
            break;
        };
        out.clear();
        let _ = decoder.decode_into(&rest[..len], &mut out);
        rest = &rest[len..];
    }
});
