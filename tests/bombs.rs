#![cfg(all(
    feature = "media",
    feature = "audio",
    feature = "aac",
    feature = "ac3",
    feature = "alac",
    feature = "flac",
    feature = "mp3",
    feature = "vorbis",
    feature = "opus",
    feature = "mp4",
    feature = "mkv",
    feature = "gif",
    feature = "webp",
    feature = "png",
    feature = "jpeg",
    feature = "av1",
    feature = "wav",
    feature = "h264",
    feature = "hevc",
    feature = "gpu",
    feature = "filter",
    feature = "vp9"
))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::Cursor;

use pito_codecs::media::{self, TimeBase};

struct Watch;

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

fn note(size: usize) {
    let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
}

unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note(size);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

const SMALL: usize = 4 << 20;

fn bounded<T>(limit: usize, run: impl FnOnce() -> T) -> T {
    LARGEST.set(0);
    let out = run();
    let largest = LARGEST.get();
    assert!(largest <= limit, "an allocation of {largest} bytes");
    out
}

fn refused<T, E: std::fmt::Display>(says: &str, run: impl FnOnce() -> Result<T, E>) {
    match bounded(SMALL, run) {
        Ok(_) => panic!("accepted, expected: {says}"),
        Err(e) => {
            let e = e.to_string();
            assert!(e.contains(says), "{e:?} lacks {says:?}");
        }
    }
}

fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    for (id, data) in chunks {
        body.extend_from_slice(*id);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut x = vec![flags, 0, 0, 0];
    x.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    x.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    x
}

#[test]
fn webp_canvas_over_the_cap() {
    let says = "WebP: 16777216x16777216 is larger than 268435456 pixels";
    for flags in [0x00, 0x10, 0x02, 0x12] {
        let file = riff(&[(b"VP8X", vp8x(flags, 1 << 24, 1 << 24))]);
        refused(says, || pito_codecs::webp::decode(&file));
        refused(says, || pito_codecs::webp::info(&file));
        refused(says, || pito_codecs::webp::decode_animation(&file));
    }
    let just_over = riff(&[(b"VP8X", vp8x(0, 16385, 16384))]);
    refused("16385x16384 is larger", || {
        pito_codecs::webp::decode(&just_over)
    });
}

#[test]
fn webp_animation_with_too_many_huge_frames() {
    let mut frame = vec![0u8; 16];
    frame[15] = 2;
    frame.extend_from_slice(b"VP8L");
    frame.extend_from_slice(&5u32.to_le_bytes());
    frame.extend_from_slice(&[0x2f, 0, 0, 0, 0, 0]);
    let mut chunks = vec![(b"VP8X", vp8x(0x02, 16384, 16384))];
    for _ in 0..5 {
        chunks.push((b"ANMF", frame.clone()));
    }
    let file = riff(&chunks);
    refused(
        "WebP: 5 frames of 16384x16384 are more than 1073741824 pixels",
        || pito_codecs::webp::decode_animation(&file),
    );
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| {
        (0..8).fold(c ^ u32::from(b), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1))
        })
    })
}

#[test]
fn png_header_over_the_cap() {
    let mut file = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend_from_slice(&1_000_000u32.to_be_bytes());
    ihdr.extend_from_slice(&1_000_000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    file.extend_from_slice(&13u32.to_be_bytes());
    file.extend_from_slice(&ihdr);
    file.extend_from_slice(&crc32(&ihdr).to_be_bytes());
    refused("1000000x1000000", || pito_codecs::png::decode(&file));
    refused("1000000x1000000", || pito_codecs::image::decode(&file));
}

#[test]
fn jpeg_header_over_the_cap() {
    let file = [
        0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0xff, 0xff, 0xff, 0xff, 3, 1, 0x22, 0, 2, 0x11, 1, 3,
        0x11, 1, 0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0, 0xff, 0xd9,
    ];
    refused("65535x65535", || pito_codecs::jpeg::decode(&file));
}

#[test]
fn gif_canvas_over_the_cap() {
    let mut file = b"GIF89a".to_vec();
    file.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0x3b]);
    refused("canvas too large", || pito_codecs::gif::decode(&file));
}

fn gif_of_huge_frames(frames: usize) -> Vec<u8> {
    let mut file = b"GIF89a".to_vec();
    file.extend_from_slice(&[0, 0x40, 0, 0x40, 0, 0, 0]);
    file.extend_from_slice(&[0x21, 0xfe]);
    for _ in 0..300 {
        file.push(255);
        file.extend_from_slice(&[b' '; 255]);
    }
    file.push(0);
    for _ in 0..frames {
        file.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0]);
    }
    file.push(0x3b);
    file
}

#[test]
fn gif_animation_with_too_many_huge_frames() {
    for frames in [5, 40] {
        let file = gif_of_huge_frames(frames);
        let says = format!("GIF: {frames} frames of 16384x16384 are more than 1073741824 pixels");
        refused(&says, || pito_codecs::gif::decode(&file));
    }
    let mut cut = gif_of_huge_frames(5);
    cut.truncate(cut.len() - 3);
    refused("GIF: 5 frames of 16384x16384", || {
        pito_codecs::gif::decode(&cut)
    });
}

#[test]
fn flac_metadata_block_longer_than_the_file() {
    for kind in [0u8, 3, 4] {
        let mut file = b"fLaC".to_vec();
        file.extend_from_slice(&[0x80 | kind, 0xff, 0xff, 0xff, 1, 2, 3, 4]);
        refused(
            "a metadata block of 16777215 bytes is larger than the 4 bytes left",
            || pito_codecs::flac::decode_file(&file),
        );
    }
}

fn mp3_with_vbr_frames(frames: u32) -> Vec<u8> {
    let mut frame = vec![0u8; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
    let mut file = frame.clone();
    file[36..40].copy_from_slice(b"Xing");
    file[43] = 1;
    file[44..48].copy_from_slice(&frames.to_be_bytes());
    for _ in 0..12 {
        file.extend_from_slice(&frame);
    }
    file
}

#[test]
fn mp3_vbr_tag_claiming_billions_of_frames() {
    let file = mp3_with_vbr_frames(u32::MAX);
    let audio = bounded(SMALL, || pito_codecs::mp3::decode_file(&file)).unwrap();
    assert!(
        audio.frames() > 0 && audio.frames() <= 13 * 1152,
        "{}",
        audio.frames()
    );
}

#[test]
fn mp3_id3_tag_claiming_more_than_the_file() {
    let file = [b'I', b'D', b'3', 4, 0, 0, 0x7f, 0x7f, 0x7f, 0x7f, 1, 2, 3];
    refused("MP3: no frame found", || {
        pito_codecs::mp3::decode_file(&file)
    });
}

#[test]
fn ac3_frame_longer_than_its_packet() {
    let mut packet = [0u8; 16];
    packet[..7].copy_from_slice(&[0x0b, 0x77, 0, 0, 0x25, 0x40, 0xe1]);
    let mut decoder = pito_codecs::ac3::Decoder::new(48_000, u16::MAX);
    assert_eq!(decoder.channels(), 8);
    let mut out = Vec::new();
    refused("AC-3 frame of 2560 bytes in 16 remaining", || {
        decoder.decode_into(&packet, &mut out)
    });
    assert!(out.is_empty());
}

fn alac_cookie(frame_length: u32, channels: u8) -> Vec<u8> {
    let mut c = frame_length.to_be_bytes().to_vec();
    c.extend_from_slice(&[0, 16, 40, 10, 14, channels, 0, 255]);
    c.extend_from_slice(&[0; 8]);
    c.extend_from_slice(&48_000u32.to_be_bytes());
    c
}

#[test]
fn alac_cookie_asking_for_huge_frames() {
    refused("ALAC frames of 4294967295 samples", || {
        pito_codecs::alac::Decoder::new(&alac_cookie(u32::MAX, 2))
    });
    refused("ALAC with 255 channels", || {
        pito_codecs::alac::Decoder::new(&alac_cookie(4096, 255))
    });
}

fn vorbis_ident() -> Vec<u8> {
    let mut p = vec![1];
    p.extend_from_slice(b"vorbis");
    p.extend_from_slice(&0u32.to_le_bytes());
    p.push(2);
    p.extend_from_slice(&48_000u32.to_le_bytes());
    p.extend_from_slice(&[0; 12]);
    p.extend_from_slice(&[0xb8, 1]);
    p
}

fn vorbis_comment(vendor: u32, comments: u32) -> Vec<u8> {
    let mut p = vec![3];
    p.extend_from_slice(b"vorbis");
    p.extend_from_slice(&vendor.to_le_bytes());
    p.extend_from_slice(&comments.to_le_bytes());
    p.push(1);
    p
}

#[test]
fn vorbis_headers_claiming_huge_tables() {
    let mut setup = vec![5];
    setup.extend_from_slice(b"vorbis");
    setup.extend_from_slice(&[0, 0x42, 0x43, 0x56, 1, 0, 0xff, 0xff, 0xff, 0, 0, 0]);
    let open = |comment: &[u8], setup: &[u8]| {
        pito_codecs::vorbis::Decoder::from_headers(&vorbis_ident(), comment, setup)
    };
    refused("Vorbis", || open(&vorbis_comment(u32::MAX, 0), &setup));
    refused("Vorbis", || open(&vorbis_comment(0, u32::MAX), &setup));
    refused("Vorbis", || open(&vorbis_comment(0, 0), &setup));
}

#[test]
fn aac_frame_longer_than_its_data() {
    let file = [0xff, 0xf1, 0x4c, 0x83, 0xff, 0xff, 0xfc];
    refused("no ADTS frames", || pito_codecs::aac::split_adts(&file));
}

#[test]
fn opus_stream_head_with_every_channel() {
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 255, 0, 0, 0x80, 0xbb, 0, 0, 0, 0, 255, 255, 255]);
    refused("truncated channel mapping table", || {
        pito_codecs::opus::Decoder::new(&head)
    });
}

fn wav(channels: u16, rate: u32, data: u32) -> Vec<u8> {
    let align = channels.wrapping_mul(2);
    let mut f = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0".to_vec();
    f.extend_from_slice(&channels.to_le_bytes());
    f.extend_from_slice(&rate.to_le_bytes());
    f.extend_from_slice(&rate.wrapping_mul(u32::from(align)).to_le_bytes());
    f.extend_from_slice(&align.to_le_bytes());
    f.extend_from_slice(&16u16.to_le_bytes());
    f.extend_from_slice(b"data");
    f.extend_from_slice(&data.to_le_bytes());
    f.extend_from_slice(&[1, 0, 2, 0]);
    f
}

#[test]
fn wav_data_chunk_is_held_to_the_file() {
    let file = wav(2, 48_000, 0xffff_fff0);
    let audio = bounded(SMALL, || media::wav::decode(&file)).unwrap();
    assert_eq!(audio.frames(), 1);
    let mut reader = media::wav::Reader::new(Cursor::new(&file)).unwrap();
    let mut out = Vec::new();
    bounded(SMALL, || reader.read(usize::MAX, &mut out)).unwrap();
    assert_eq!(out.len(), 2);
}

#[test]
fn wav_with_too_many_channels() {
    let file = wav(32_000, 48_000, 4);
    refused("WAV: 32000 channels is more than 64", || {
        media::wav::decode(&file)
    });
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tmp/bombs");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn raw_pcm_track_with_absurd_channels_or_rate() {
    for (name, channels, rate, says) in [
        ("channels.mka", 65_535, 48_000, "PCM with 65535 channels"),
        ("rate.mka", 2, u32::MAX, "PCM at 4294967295 Hz"),
    ] {
        let mut cfg = pito_codecs::mkv::TrackConfig::new(
            pito_codecs::mkv::TrackKind::Audio,
            "A_PCM/INT/LIT",
            TimeBase::new(1, 1000),
        );
        cfg.channels = channels;
        cfg.sample_rate = rate;
        let mut w = pito_codecs::mkv::Writer::new(Cursor::new(Vec::new()), Default::default());
        let track = w.add_track(cfg).unwrap();
        let packet = media::Packet {
            data: vec![0; 64],
            pts: 0,
            dts: 0,
            keyframe: true,
        };
        w.push(track, &packet).unwrap();
        let path = scratch(name);
        std::fs::write(&path, w.finish().unwrap().into_inner()).unwrap();
        let prefs = media::Prefs::default();
        refused(says, || media::audio_pcm(&path, 0, 48_000, false, &prefs));
    }
}

fn patch(file: &mut [u8], find: &[u8], skip: usize, with: &[u8]) {
    let at = file.windows(find.len()).position(|w| w == find).unwrap() + skip;
    file[at..at + with.len()].copy_from_slice(with);
}

fn pcm_mp4() -> Vec<u8> {
    let mut w = pito_codecs::mp4::Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let track = w
        .add_track(pito_codecs::mp4::TrackConfig::new(
            pito_codecs::mp4::SampleEntry::aac(vec![0x11, 0x90], 2, 48_000, 128_000),
            48_000,
        ))
        .unwrap();
    for i in 0..4 {
        let packet = media::Packet {
            data: vec![0; 32],
            pts: i * 1024,
            dts: i * 1024,
            keyframe: true,
        };
        w.push(track, &packet).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn mp4_tables_claiming_billions_of_entries() {
    for (kind, skip) in [(b"stco", 8), (b"stsc", 8), (b"stts", 8), (b"stsz", 8)] {
        let mut file = pcm_mp4();
        let skip = if kind == b"stsz" { 12 } else { skip };
        patch(&mut file, kind, skip, &[0xff; 4]);
        if kind == b"stsz" {
            patch(&mut file, kind, 8, &[0; 4]);
        }
        refused("truncated", || pito_codecs::mp4::Reader::new(file));
    }
}

#[test]
fn mkv_block_claiming_petabytes() {
    let cfg = pito_codecs::mkv::TrackConfig::aac(vec![0x11, 0x90], 48_000, 2);
    let mut w = pito_codecs::mkv::Writer::new(Cursor::new(Vec::new()), Default::default());
    let track = w.add_track(cfg).unwrap();
    let packet = media::Packet {
        data: vec![0x5a; 300],
        pts: 0,
        dts: 0,
        keyframe: true,
    };
    w.push(track, &packet).unwrap();
    let mut file = w.finish().unwrap().into_inner();
    let payload = file.windows(300).position(|w| w == [0x5a; 300]).unwrap();
    let block = payload - 4;
    let id = (0..block).rev().find(|&i| file[i] == 0xa3).unwrap();
    file.truncate(payload + 300);
    file.splice(
        id + 1..block,
        [0x01, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe],
    );
    let frames = bounded(SMALL, || {
        pito_codecs::mkv::Reader::new(file)
            .map(|r| r.tracks.iter().map(|t| t.samples.len()).sum::<usize>())
    });
    assert_eq!(frames.unwrap_or(0), 0);
}

#[cfg(feature = "cli")]
#[test]
fn pcod_refuses_a_video_whose_container_claims_an_absurd_picture() {
    for (name, width, height, says) in [
        (
            "huge.mkv",
            65_535,
            65_535,
            "video: 65535x65535 is larger than 268435456 pixels",
        ),
        (
            "wide.mkv",
            1_000_000,
            16,
            "video: 270000000x4320 is larger than 268435456 pixels",
        ),
    ] {
        let cfg = pito_codecs::mkv::TrackConfig::vp9(width, height, TimeBase::new(1, 1000));
        let mut w = pito_codecs::mkv::Writer::new(Cursor::new(Vec::new()), Default::default());
        let track = w.add_track(cfg).unwrap();
        for i in 0..3 {
            let packet = media::Packet {
                data: vec![0x82, 0x49, 0x83, 0x42, 0],
                pts: i * 40,
                dts: i * 40,
                keyframe: true,
            };
            w.push(track, &packet).unwrap();
        }
        let path = scratch(name);
        std::fs::write(&path, w.finish().unwrap().into_inner()).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_pcod"))
            .arg("stills")
            .arg(&path)
            .args([
                "--from", "0", "--to", "0.1", "--height", "4320", "--force", "--out",
            ])
            .arg(scratch("frames"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(says), "{err}");
    }
}

#[test]
fn mp3_vbr_tag_with_the_reserved_sample_rate() {
    let mut frame = [0x10u8; 64];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0xff, 0xf3]);
    assert_eq!(pito_codecs::mp3::vbr_tag(&frame), None);
}

fn claimed(name: &str, mp4: bool) -> std::path::PathBuf {
    let (w, h) = (32_768u32, 32_768u32);
    let tb = TimeBase::new(1, 1000);
    let frame = [0x82, 0x49, 0x83, 0x42, 0];
    let bytes = if mp4 {
        let config = pito_codecs::mp4::VpcConfig::new((0, 8, 1), (1, false), (w, h), (10, 1));
        let entry = pito_codecs::mp4::SampleEntry::vp9(config, w as u16, h as u16);
        let mut out =
            pito_codecs::mp4::Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
        let t = out
            .add_track(pito_codecs::mp4::TrackConfig::new(entry, 1000))
            .unwrap();
        for i in 0..3 {
            out.push_sample(t, &frame, i * 40, i * 40, 40, true)
                .unwrap();
        }
        out.finish().unwrap().into_inner()
    } else {
        let mut out = pito_codecs::mkv::Writer::new(Cursor::new(Vec::new()), Default::default());
        let t = out
            .add_track(pito_codecs::mkv::TrackConfig::vp9(w, h, tb))
            .unwrap();
        for i in 0..3 {
            out.push_sample(t, &frame, i * 40, Some(40), true).unwrap();
        }
        out.finish().unwrap().into_inner()
    };
    assert!(bytes.len() < 3 << 10, "{} bytes", bytes.len());
    let path = scratch(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn the_library_refuses_a_container_claiming_an_absurd_picture() {
    let says = "video: 32768x32768 is larger than 268435456 pixels";
    let prefs = media::Prefs::default();
    for (name, mp4) in [("claimed.mp4", true), ("claimed.mkv", false)] {
        let path = claimed(name, mp4);
        refused(says, || {
            media::decode_video(&path, 0.0, None, &prefs).map(|_| ())
        });
        refused(says, || {
            media::decode_video_gpu(&path, 0.0, None, &prefs).map(|_| ())
        });
        refused(says, || media::first_frame(&path, 360, &prefs).map(|_| ()));
        refused(says, || {
            media::frames_at(&path, &[0.0], 360, &prefs).map(|_| ())
        });
        refused(says, || media::Stills::open(&path, 360, &prefs).map(|_| ()));
    }
}
