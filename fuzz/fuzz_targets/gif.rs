#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::gif::Decoder;

const PIXELS: u64 = 1 << 20;

fuzz_target!(|data: &[u8]| {
    if data.len() < 10 {
        return;
    }
    let side = |at: usize| u64::from(u16::from_le_bytes([data[at], data[at + 1]]));
    if side(6) * side(8) > PIXELS {
        return;
    }
    let Ok(mut decoder) = Decoder::new(data) else {
        return;
    };
    for _ in 0..32 {
        if !matches!(decoder.next_frame(), Ok(Some(_))) {
            break;
        }
    }
});
