#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::alac::{self, Config, Decoder};

fuzz_target!(|data: &[u8]| {
    let _ = alac::refused(Some(data));
    let _ = alac::find_cookie(data);
    let (cookie, packets) = data.split_at(data.len().min(24));
    let Ok(config) = Config::parse(cookie) else {
        return;
    };
    if config.frame_length > 1 << 14 {
        let _ = config.check();
        return;
    }
    let Ok(mut decoder) = Decoder::from_config(config) else {
        return;
    };
    let mut out = Vec::new();
    let mut rest = packets;
    for _ in 0..16 {
        let Some((size, tail)) = rest.split_first_chunk::<2>() else {
            break;
        };
        let size = usize::from(u16::from_be_bytes(*size)).min(tail.len());
        let _ = decoder.decode_into(&tail[..size], &mut out);
        rest = &tail[size..];
    }
});
