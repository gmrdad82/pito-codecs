#![no_main]

use libfuzzer_sys::fuzz_target;
use pito_codecs::av1::cpu::Decoder;
use pito_codecs::av1::parser::{ObuAction, ObuType, Parser};

fn walk(parser: &mut Parser, mut unit: &[u8]) -> bool {
    for _ in 0..64 {
        let used = match parser.read_obu(unit) {
            Ok(ObuAction::Drop(used)) => used,
            Ok(ObuAction::Process(obu)) => {
                match obu.header.obu_type {
                    ObuType::SequenceHeader => {
                        if parser.parse_sequence_header_obu(&obu).is_err() {
                            return false;
                        }
                    }
                    ObuType::TemporalDelimiter => parser.parse_temporal_delimiter_obu(),
                    ObuType::Frame | ObuType::FrameHeader => {
                        let _ = parser.frame_refresh(&obu);
                        if let Ok(header) = parser.parse_frame_header_obu(&obu) {
                            let _ = parser.ref_frame_update(&header);
                        }
                    }
                    _ => {}
                }
                obu.bytes_used
            }
            Err(_) => return false,
        };
        if used == 0 || used >= unit.len() {
            break;
        }
        unit = &unit[used..];
    }
    true
}

fn small(parser: &Parser) -> bool {
    parser.sequence().is_ok_and(|s| {
        (u64::from(s.max_frame_width_minus_1) + 1) * (u64::from(s.max_frame_height_minus_1) + 1)
            <= 1 << 20
    })
}

fuzz_target!(|data: &[u8]| {
    let mut units = Vec::new();
    if data.starts_with(b"DKIF") {
        let mut at = 32;
        while let Some(head) = data.get(at..at + 12) {
            let size = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let body = &data[at + 12..];
            units.push(&body[..size.min(body.len())]);
            at = at.saturating_add(12).saturating_add(size);
            if units.len() == 8 {
                break;
            }
        }
    } else {
        units.push(data);
    }
    let mut parser = Parser::default();
    let mut decoder = Decoder::with_threads(1);
    for (pts, unit) in units.iter().enumerate() {
        if !walk(&mut parser, unit) || !small(&parser) {
            return;
        }
        if decoder.decode_pictures(unit, pts as i64).is_err() {
            return;
        }
    }
    let _ = decoder.flush_pictures();
});
