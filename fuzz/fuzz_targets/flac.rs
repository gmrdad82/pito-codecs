#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::flac::{Decoder, Reader};
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let mut packets = Decoder::new(None);
    let mut out = Vec::new();
    let _ = packets.decode_packet(data, &mut out);
    if let Ok(mut configured) = Decoder::from_config(data) {
        let _ = configured.decode_packet(data.get(42..).unwrap_or_default(), &mut out);
    }
    let Ok(mut reader) = Reader::new(Cursor::new(data)) else {
        return;
    };
    let mut ints = Vec::new();
    for _ in 0..16 {
        ints.clear();
        if !matches!(reader.read_i32(&mut ints), Ok(n) if n > 0) {
            break;
        }
    }
    let total = reader.total().unwrap_or(0);
    for at in [0, total / 2, total, u64::MAX] {
        if reader.seek(at).is_ok() {
            out.clear();
            let _ = reader.read_f32(&mut out);
        }
    }
});
