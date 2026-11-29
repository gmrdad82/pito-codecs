#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::webp;

const PIXELS: u64 = 1 << 20;

fuzz_target!(|data: &[u8]| {
    let Ok(info) = webp::info(data) else {
        return;
    };
    let pixels = u64::from(info.width) * u64::from(info.height);
    if pixels > PIXELS {
        return;
    }
    let _ = webp::decode(data);
    if let Ok(mut animation) = webp::AnimDecoder::new(data) {
        for _ in 0..8 {
            if !matches!(animation.next_frame(), Ok(Some(_))) {
                break;
            }
        }
    }
});
