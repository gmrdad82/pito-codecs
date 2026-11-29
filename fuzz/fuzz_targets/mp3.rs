#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::mp3::{self, Decoder};

fuzz_target!(|data: &[u8]| {
    if data.len() > 1 << 16 {
        return;
    }
    let _ = mp3::vbr_tag(data);
    let _ = mp3::packet_frames(data);
    let _ = mp3::decode_file(data);
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    for packet in data.chunks(1441) {
        let _ = decoder.decode_packet(packet, &mut out);
    }
});
