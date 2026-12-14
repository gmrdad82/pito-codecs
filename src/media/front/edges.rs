use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::demux::Demux;
use super::export::{ExportOptions, Exported, Piece, export};
use super::mux::BROKEN;
use super::route::{Choice, Prefs};
use super::video::decode_video;
use crate::gpu::{Backend, Color, Direction, available};
use crate::media::{Codec, Error, Route};
use crate::testref::{Clip, Refs};

#[allow(dead_code)]
#[path = "refs.rs"]
mod refs;

type Look = Option<((u16, u16), Color)>;

fn dir() -> PathBuf {
    crate::testref::scratch(refs::AREA)
}

fn on_va(codec: Codec) -> bool {
    let all = available();
    let has = |d: Direction| {
        all.iter()
            .any(|&(c, dd, b)| c == codec && dd == d && b == Backend::VaApi)
    };
    has(Direction::Decode) && has(Direction::Encode)
}

fn ready(codec: Codec) -> bool {
    if !on_va(codec) {
        eprintln!("no VA-API {codec} decoder and encoder: skipped");
        return false;
    }
    true
}

fn h264_clip(size: (u32, u32), name: &str) -> PathBuf {
    let mut clip = Clip::new(size, (refs::FPS, 1), refs::FRAMES);
    clip.gop = refs::GOP;
    clip.make(refs::AREA, name)
}

fn h264_1080p() -> PathBuf {
    h264_clip(refs::BIG, "edges-h264-1080p.mp4")
}

fn h264_small() -> PathBuf {
    h264_clip(refs::SMALL, "edges-h264-small.mp4")
}

fn fixture(name: &str) -> PathBuf {
    Refs::open(refs::AREA).path(name)
}

fn pieces(path: &Path) -> Vec<Piece> {
    (0..refs::PIECES)
        .map(|k| {
            let (from, to) = refs::piece_span(k);
            Piece {
                path: path.to_path_buf(),
                from,
                to,
            }
        })
        .collect()
}

fn gpu_options(codec: Codec) -> ExportOptions {
    ExportOptions {
        video: codec,
        prefs: Prefs {
            decode: Choice::Gpu,
            encode: Choice::Gpu,
            ..Prefs::default()
        },
        ..ExportOptions::default()
    }
}

fn cut(src: &Path, codec: Codec, name: &str, broken: bool) -> (Exported, Duration) {
    let out = dir().join(name);
    let work = std::path::absolute(out.with_extension("parts")).unwrap();
    if broken {
        BROKEN.lock().unwrap().push(work.clone());
    }
    let start = Instant::now();
    let done = export(&out, &pieces(src), gpu_options(codec), |_| true);
    let wall = start.elapsed();
    if broken {
        BROKEN.lock().unwrap().retain(|w| *w != work);
    }
    (done.unwrap(), wall)
}

fn sps_look(codec: Codec, nal: &[u8]) -> Look {
    let vui = match codec {
        Codec::H264 => {
            let rbsp = crate::syntax::bits::unescape_rbsp(nal.get(1..)?);
            let v = crate::syntax::h264::params::Sps::parse(&rbsp)
                .unwrap_or_else(|e| panic!("an H.264 SPS that does not parse: {e}"))
                .vui?;
            (
                v.sar,
                v.full_range,
                v.colour_primaries,
                v.transfer_characteristics,
                v.matrix_coefficients,
            )
        }
        Codec::Hevc => {
            let rbsp = crate::syntax::bits::unescape_rbsp(nal.get(2..)?);
            let v = crate::syntax::hevc::params::Sps::parse(&rbsp)
                .unwrap_or_else(|e| panic!("an HEVC SPS that does not parse: {e}"))
                .vui?;
            (
                v.sar,
                v.full_range,
                v.colour_primaries,
                v.transfer_characteristics,
                v.matrix_coefficients,
            )
        }
        _ => return None,
    };
    let (sar, full_range, primaries, transfer, matrix) = vui;
    let sar = if sar.0 == 0 || sar.1 == 0 {
        (0, 0)
    } else {
        sar
    };
    Some((
        sar,
        Color {
            primaries,
            transfer,
            matrix,
            full_range,
        },
    ))
}

fn is_sps(codec: Codec, nal: &[u8]) -> bool {
    match codec {
        Codec::H264 => nal.first().is_some_and(|h| h & 0x1f == 7),
        _ => nal.first().is_some_and(|h| (h >> 1) & 0x3f == 33),
    }
}

fn nals(data: &[u8], length_size: usize) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut at = 0;
    while length_size > 0 && at + length_size <= data.len() {
        let len = data[at..at + length_size]
            .iter()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b));
        at += length_size;
        let Some(nal) = data.get(at..at + len) else {
            break;
        };
        out.push(nal);
        at += len;
    }
    out
}

fn frame_looks(path: &Path, codec: Codec) -> Vec<Look> {
    let d = Demux::open(path).unwrap();
    let r = d.mp4().expect("an mp4");
    let track = d.video().unwrap();
    let t = &r.tracks[track];
    let mut buf = Vec::new();
    let mut looks = Vec::with_capacity(t.samples.len());
    for (i, s) in t.samples.iter().enumerate() {
        let entry = &t.entries[s.entry as usize];
        let length_size = match &entry.codec {
            crate::mp4::CodecConfig::Avc(c) => c.length_size,
            crate::mp4::CodecConfig::Hevc(c) => c.length_size,
            other => panic!("{}: a {} sample", path.display(), other.name()),
        };
        let mut look = entry
            .codec
            .extradata()
            .and_then(|x| crate::gpu::look(codec, &x));
        r.read_into(track, i, &mut buf).unwrap();
        for nal in nals(&buf, usize::from(length_size)) {
            if is_sps(codec, nal) {
                look = sps_look(codec, nal);
            }
        }
        looks.push(plain(look));
    }
    looks
}

fn plain(look: Look) -> Look {
    look.or(Some(((0, 0), Color::UNKNOWN)))
}

fn lumas(path: &Path) -> Vec<Vec<u8>> {
    let prefs = Prefs {
        decode: Choice::Cpu,
        ..Prefs::default()
    };
    let video = decode_video(path, 0.0, None, &prefs).unwrap();
    let mut out = Vec::new();
    for f in video {
        let f = f.unwrap_or_else(|e| panic!("{} frame {}: {e}", path.display(), out.len()));
        let p = &f.planes[0];
        let mut y = Vec::with_capacity(p.width * p.height);
        for row in p.data.chunks(p.stride.max(1)).take(p.height) {
            y.extend_from_slice(&row[..p.width.min(row.len())]);
        }
        out.push(y);
    }
    out
}

fn decodes_clean(path: &Path) -> u64 {
    lumas(path).len() as u64
}

#[derive(Debug, PartialEq)]
struct Matched {
    exact: u64,
    worst: f64,
}

fn match_source(source: &[Vec<u8>], cut: &[Vec<u8>]) -> Matched {
    let mut from = 0;
    let mut m = Matched {
        exact: 0,
        worst: f64::INFINITY,
    };
    for (n, frame) in cut.iter().enumerate() {
        let end = (from + refs::SEARCH).min(source.len());
        let best = (from..end)
            .map(|j| {
                let s = &source[j];
                let db = if s == frame {
                    f64::INFINITY
                } else if s.len() != frame.len() {
                    0.0
                } else {
                    crate::testref::psnr(frame, s)
                };
                (j, db)
            })
            .fold(None, |b: Option<(usize, f64)>, c| match b {
                Some(b) if b.1 >= c.1 => Some(b),
                _ => Some(c),
            });
        let Some((j, db)) = best else {
            panic!("cut frame {n} has no source frame left after {from}");
        };
        if db.is_infinite() {
            m.exact += 1;
        }
        m.worst = m.worst.min(db);
        from = j + 1;
    }
    m
}

fn matches_the_source(src: &Path, e: &Exported, what: &str) {
    let got = lumas(&e.path);
    assert_eq!(got.len() as u64, e.frames, "{what} doesn't decode whole");
    let m = match_source(&lumas(src), &got);
    eprintln!("{what}: {} frames exact, worst {:.1} dB", m.exact, m.worst);
    assert!(m.exact >= e.copied, "{what}: {m:?}, {} copied", e.copied);
    assert!(m.worst >= refs::EDGE_PSNR, "{what}: {m:?}");
}

fn per_edge(e: &Exported) -> f64 {
    e.sessions.setup.as_secs_f64() * 1000.0 / f64::from(e.sessions.edges.max(1))
}

fn report(label: &str, e: &Exported, wall: Duration) {
    eprintln!(
        "{label}: {} edges, {} sessions opened, {} reused, {} refreshed, setup {:.1} ms per edge, cut {:.0} ms",
        e.sessions.edges,
        e.sessions.opened,
        e.sessions.reused,
        e.sessions.refreshed,
        per_edge(e),
        wall.as_secs_f64() * 1000.0
    );
}

fn source_look(src: &Path, codec: Codec, tag: &str) -> Look {
    let want = frame_looks(src, codec);
    let first = *want.first().unwrap();
    assert!(want.iter().all(|t| *t == first), "{tag} source tags vary");
    assert_eq!(want.len() as u64, refs::FRAMES, "{tag} source frames");
    first
}

fn keeps_the_look(src: &Path, e: &Exported, codec: Codec, first: Look, what: &str) {
    matches_the_source(src, e, what);
    let got = frame_looks(&e.path, codec);
    assert_eq!(got.len() as u64, e.frames, "{what}");
    for (n, t) in got.iter().enumerate() {
        assert_eq!(*t, first, "{what} frame {n}");
    }
}

fn smart_cut_on_va(src: &Path, codec: Codec, tag: &str) {
    let first = source_look(src, codec, tag);

    let (fresh, fresh_wall) = cut(src, codec, &format!("edges-{tag}-fresh.mp4"), true);
    let (kept, kept_wall) = cut(src, codec, &format!("edges-{tag}-kept.mp4"), false);
    report(
        &format!("{tag} with a fresh session per edge"),
        &fresh,
        fresh_wall,
    );
    report(&format!("{tag} with sessions kept"), &kept, kept_wall);

    for (e, label) in [(&kept, "kept"), (&fresh, "fresh")] {
        assert!(e.smart, "{tag} {label}: {:?}", e.reasons);
        assert_eq!(e.video.route, Route::Gpu, "{tag} {label}: {:?}", e.reasons);
        assert_eq!(e.video.codec, codec);
        assert!(e.copied > 0 && e.encoded > 0, "{tag} {label}");
        assert!(
            refs::frames_per_cut().contains(&e.frames),
            "{tag} {label}: {} frames",
            e.frames
        );
        assert!(e.sessions.edges as usize >= refs::PIECES, "{tag} {label}");
        keeps_the_look(src, e, codec, first, &format!("{tag} {label}"));
    }
    assert_eq!(kept.frames, fresh.frames);

    assert_eq!(kept.sessions.refreshed, 0, "{:?}", kept.reasons);
    let workers = kept.sessions.workers;
    assert!((1..=4).contains(&workers), "{:?}", kept.sessions);
    assert!(
        kept.sessions.opened <= 1 + 3 * workers,
        "{:?}",
        kept.sessions
    );
    assert!(
        kept.sessions.reused >= kept.sessions.edges - workers,
        "{:?}",
        kept.sessions
    );

    assert_eq!(fresh.sessions.reused, 0, "{:?}", fresh.sessions);
    assert!(fresh.sessions.refreshed > 0, "{:?}", fresh.sessions);
    assert!(
        fresh.sessions.opened > kept.sessions.opened,
        "{:?} against {:?}",
        fresh.sessions,
        kept.sessions
    );
    assert!(
        fresh.reasons.iter().any(|r| r.contains("couldn't restart")),
        "{:?}",
        fresh.reasons
    );
    assert!(
        !kept.reasons.iter().any(|r| r.contains("couldn't re")),
        "{:?}",
        kept.reasons
    );
}

fn tags_on_va(src: &Path, codec: Codec, tag: &str) {
    let first = source_look(src, codec, tag);
    let (e, wall) = cut(src, codec, &format!("edges-{tag}.mp4"), false);
    report(tag, &e, wall);
    assert!(e.smart, "{tag}: {:?}", e.reasons);
    assert_eq!(e.video.route, Route::Gpu, "{tag}: {:?}", e.reasons);
    assert!(e.copied > 0 && e.encoded > 0, "{tag}");
    assert_eq!(e.sessions.refreshed, 0, "{tag}: {:?}", e.reasons);
    keeps_the_look(src, &e, codec, first, tag);
}

fn forty_edges(src: &Path, choice: Choice, name: &str) -> (Exported, Duration) {
    let pieces: Vec<Piece> = (0..40)
        .map(|k| Piece {
            path: src.to_path_buf(),
            from: 0.12 + 1.2 * k as f64,
            to: 1.07 + 1.2 * k as f64,
        })
        .collect();
    let opts = ExportOptions {
        video: Codec::H264,
        prefs: Prefs {
            decode: choice.clone(),
            encode: choice,
            ..Prefs::default()
        },
        ..ExportOptions::default()
    };
    let out = dir().join(name);
    let start = Instant::now();
    let done = export(&out, &pieces, opts, |_| true).unwrap();
    (done, start.elapsed())
}

#[test]
#[ignore]
fn forty_1080p_h264_edges_on_the_card_and_on_the_cpu() {
    if !ready(Codec::H264) {
        return;
    }
    let mut clip = Clip::new(refs::BIG, (refs::FPS, 1), 490);
    clip.gop = refs::GOP;
    let src = clip
        .video_only()
        .make(refs::AREA, "edges-h264-1080p-long.mp4");
    for round in 0..2 {
        for (choice, label) in [(Choice::Gpu, "gpu"), (Choice::Cpu, "cpu")] {
            let (e, wall) = forty_edges(&src, choice, &format!("edges-forty-{label}.mp4"));
            report(
                &format!("round {round} {label} route {:?}", e.video.route),
                &e,
                wall,
            );
        }
    }
}

#[test]
fn a_1080p_h264_cut_on_va_api_opens_its_sessions_once_and_keeps_the_sources_tags() {
    if !ready(Codec::H264) {
        return;
    }
    smart_cut_on_va(&h264_1080p(), Codec::H264, "h264");
}

#[test]
fn an_hevc_cut_on_va_api_opens_its_sessions_once_and_keeps_the_sources_tags() {
    if !ready(Codec::Hevc) {
        return;
    }
    smart_cut_on_va(&fixture(refs::HEVC_TAGGED), Codec::Hevc, "hevc");
}

#[test]
fn an_h264_cut_of_an_untagged_source_with_no_aspect_leaves_its_edges_untagged() {
    if !ready(Codec::H264) {
        return;
    }
    tags_on_va(&fixture(refs::H264_UNTAGGED), Codec::H264, "h264-untagged");
}

#[test]
fn an_h264_cut_of_an_anamorphic_full_range_source_keeps_its_aspect_and_range() {
    if !ready(Codec::H264) {
        return;
    }
    tags_on_va(
        &fixture(refs::H264_ANAMORPHIC_FULL),
        Codec::H264,
        "h264-anamorphic-full",
    );
}

#[test]
fn an_hevc_cut_of_an_untagged_source_with_no_aspect_leaves_its_edges_untagged() {
    if !ready(Codec::Hevc) {
        return;
    }
    tags_on_va(&fixture(refs::HEVC_UNTAGGED), Codec::Hevc, "hevc-untagged");
}

#[test]
fn an_hevc_cut_of_an_anamorphic_full_range_source_keeps_its_aspect_and_range() {
    if !ready(Codec::Hevc) {
        return;
    }
    tags_on_va(
        &fixture(refs::HEVC_ANAMORPHIC_FULL),
        Codec::Hevc,
        "hevc-anamorphic-full",
    );
}

#[test]
fn the_edge_fixtures_carry_the_looks_they_were_recorded_with() {
    for f in &refs::FIXTURES {
        let codec = if f.hevc { Codec::Hevc } else { Codec::H264 };
        let Some((sar, color)) = source_look(&fixture(f.name), codec, f.name) else {
            panic!("{}: no look", f.name);
        };
        let want_sar = f.sar.map_or((0, 0), |(x, y)| (x as u16, y as u16));
        assert_eq!(sar, want_sar, "{}", f.name);
        assert_eq!(
            color.full_range,
            f.tags == refs::Tags::Bt709Full,
            "{}",
            f.name
        );
        assert_eq!(color.described(), f.tags != refs::Tags::None, "{}", f.name);
        let frames = lumas(&fixture(f.name));
        assert_eq!(frames.len() as u64, refs::FRAMES, "{}", f.name);
        let moving = frames.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(
            moving * 2 >= frames.len(),
            "{}: only {moving} of {} frames change, so a cut cannot be matched to its source",
            f.name,
            frames.len()
        );
        let first = match_source(&frames, &frames[1..2]);
        assert_eq!(first.exact, 1, "{}", f.name);
    }
}

#[test]
fn the_edge_source_is_the_one_recorded() {
    let r = Refs::open(refs::AREA);
    let bytes = refs::source_bytes();
    r.assert_digest(refs::SOURCE, &crate::testref::sha256(&bytes));
    let (w, h) = refs::SMALL;
    let frame = (w * h * 3 / 2) as usize;
    assert_eq!(bytes.len() as u64, frame as u64 * refs::FRAMES);
    let distinct = bytes
        .chunks_exact(frame)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    assert_eq!(distinct as u64, refs::FRAMES, "the source repeats a frame");
}

#[test]
fn the_small_h264_clip_is_tagged_bt709_tv_with_square_pixels_and_decodes_whole() {
    let src = h264_small();
    let look = source_look(&src, Codec::H264, "h264-small");
    assert_eq!(look, Some(((1, 1), Color::BT709)));
    assert_eq!(decodes_clean(&src), refs::FRAMES);
}

#[test]
fn a_missing_vui_reads_as_untagged_with_no_aspect() {
    assert_eq!(plain(None), Some(((0, 0), Color::UNKNOWN)));
    let tagged = Some(((8, 9), Color::BT709));
    assert_eq!(plain(tagged), tagged);
}

#[test]
fn a_cut_matches_its_source_frame_by_frame() {
    let src: Vec<Vec<u8>> = (0..8u8).map(|n| vec![n * 20; 64]).collect();
    let copied = vec![
        src[0].clone(),
        src[1].clone(),
        src[3].clone(),
        src[4].clone(),
    ];
    assert_eq!(
        match_source(&src, &copied),
        Matched {
            exact: 4,
            worst: f64::INFINITY
        }
    );

    let mut edge = src[5].clone();
    edge[0] ^= 1;
    let m = match_source(&src, &[src[2].clone(), edge]);
    assert_eq!(m.exact, 1);
    assert!(m.worst > 40.0 && m.worst.is_finite(), "{m:?}");

    let wrong = match_source(&src, &[vec![255; 64]]);
    assert_eq!(wrong.exact, 0);
    assert!(wrong.worst < refs::EDGE_PSNR, "{wrong:?}");

    let short = match_source(&src, &[vec![0; 32]]);
    assert_eq!(short.worst, 0.0);
}

#[test]
fn a_cut_that_runs_past_its_source_is_refused() {
    let src = vec![vec![1u8; 16], vec![2u8; 16]];
    let caught = std::panic::catch_unwind(|| {
        match_source(&src, &[src[0].clone(), src[1].clone(), src[1].clone()])
    });
    assert!(caught.is_err());
}

#[test]
fn a_cut_that_jumps_past_the_search_window_loses_its_match() {
    let src: Vec<Vec<u8>> = (0..12u8).map(|n| vec![n * 20; 16]).collect();
    let far = src[refs::SEARCH + 1].clone();
    let m = match_source(&src, &[far]);
    assert_eq!(m.exact, 0, "{m:?}");
}

#[test]
fn the_recorded_commands_tag_each_fixture_as_named() {
    for f in &refs::FIXTURES {
        let a = refs::args(f);
        let has = |opt: &str, v: &str| a.windows(2).any(|w| w[0] == opt && w[1] == v);
        assert!(a.contains(&"{src}".to_string()), "{}", f.name);
        assert!(a.contains(&"{out}".to_string()), "{}", f.name);
        assert_eq!(f.tool(), if f.hevc { "x265" } else { "x264" });
        assert_eq!(has("--muxer", "mp4"), !f.hevc, "{}", f.name);
        assert_eq!(f.out().ends_with(".mp4"), !f.hevc, "{}", f.name);
        assert!(f.stream().ends_with(if f.hevc { ".265" } else { ".264" }));
        assert!(has("--keyint", &refs::GOP.to_string()), "{}", f.name);
        assert!(has("--bframes", "0"), "{}", f.name);
        match f.sar {
            Some((x, y)) => assert!(has("--sar", &format!("{x}:{y}")), "{}", f.name),
            None => assert!(!a.iter().any(|s| s == "--sar"), "{}", f.name),
        }
        let tagged = f.tags != refs::Tags::None;
        assert_eq!(has("--colorprim", "bt709"), tagged, "{}", f.name);
        assert_eq!(has("--colormatrix", "bt709"), tagged, "{}", f.name);
        let full = has("--range", "pc") || has("--range", "full");
        assert_eq!(full, f.tags == refs::Tags::Bt709Full, "{}", f.name);
        assert_eq!(a.iter().any(|s| s == "--range"), tagged, "{}", f.name);
    }
}

#[test]
fn pieces_fit_inside_the_source_and_do_not_overlap() {
    let spans: Vec<(f64, f64)> = (0..refs::PIECES).map(refs::piece_span).collect();
    let end = refs::FRAMES as f64 / f64::from(refs::FPS);
    for w in spans.windows(2) {
        assert!(w[0].1 < w[1].0, "{w:?}");
    }
    assert!(spans.iter().all(|(a, b)| 0.0 <= *a && a < b && *b < end));
    let gop = f64::from(refs::GOP) / f64::from(refs::FPS);
    assert!(spans.iter().all(|(a, b)| b - a > gop * 1.5), "{spans:?}");
    assert_eq!(*refs::frames_per_cut().start(), 9 * refs::PIECES as u64);
    assert_eq!(*refs::frames_per_cut().end(), 10 * refs::PIECES as u64);
}

#[test]
fn length_prefixed_nals_split_and_stop_at_a_short_tail() {
    let data = [0, 0, 0, 2, 0x67, 1, 0, 0, 0, 1, 0x68, 0, 0, 0, 9, 1];
    let got = nals(&data, 4);
    assert_eq!(got, vec![&[0x67, 1][..], &[0x68][..]]);
    assert!(is_sps(Codec::H264, got[0]));
    assert!(!is_sps(Codec::H264, got[1]));
    assert!(is_sps(Codec::Hevc, &[33 << 1, 1]));
    assert!(nals(&data, 0).is_empty());
    assert_eq!(sps_look(Codec::Av1, &[0x67, 0, 0]), None);
    assert_eq!(sps_look(Codec::H264, &[]), None);
    let broken = std::panic::catch_unwind(|| sps_look(Codec::H264, &[0x67]));
    assert!(broken.is_err(), "a corrupt SPS read as untagged");
    let broken = std::panic::catch_unwind(|| sps_look(Codec::Hevc, &[33 << 1, 1]));
    assert!(broken.is_err(), "a corrupt HEVC SPS read as untagged");
}

#[test]
fn an_export_with_no_pieces_is_refused() {
    let r = export(
        &dir().join("edges-empty.mp4"),
        &[],
        ExportOptions::default(),
        |_| true,
    );
    assert!(matches!(r, Err(Error::Invalid(_))));
}

fn entry_aspects(path: &Path) -> Vec<Option<(u32, u32)>> {
    let d = Demux::open(path).unwrap();
    let r = d.mp4().expect("an mp4");
    let track = d.video().unwrap();
    r.tracks[track]
        .entries
        .iter()
        .map(|e| e.video.and_then(|v| v.pixel_aspect))
        .collect()
}

fn cpu_h264_from(name: &str) -> (Look, Exported) {
    let src = fixture(name);
    let want = source_look(&src, Codec::Hevc, name);
    let opts = ExportOptions {
        video: Codec::H264,
        qp: None,
        prefs: Prefs {
            decode: Choice::Cpu,
            encode: Choice::Cpu,
            ..Prefs::default()
        },
        ..ExportOptions::default()
    };
    let pieces = [Piece {
        path: src,
        from: 0.0,
        to: refs::FRAMES as f64 / f64::from(refs::FPS),
    }];
    let done = export(
        &dir().join(format!("cpu-h264-{name}")),
        &pieces,
        opts,
        |_| true,
    )
    .unwrap();
    (want, done)
}

#[test]
fn a_cpu_h264_encode_of_a_4_3_sar_hevc_source_writes_that_sar_and_the_colour_tags() {
    let (want, e) = cpu_h264_from(refs::HEVC_TAGGED);
    assert_eq!(want, Some(((4, 3), Color::BT709)));
    assert_eq!(e.video.route, Route::Cpu, "{:?}", e.reasons);
    assert_eq!(e.video.codec, Codec::H264);
    assert!(
        !e.smart && e.encoded > 0 && e.copied == 0,
        "{:?}",
        e.reasons
    );
    let got = frame_looks(&e.path, Codec::H264);
    assert_eq!(got.len() as u64, e.frames);
    assert!(got.iter().all(|l| *l == want), "{got:?}");
    assert_eq!(entry_aspects(&e.path), vec![Some((4, 3))]);
}

#[test]
fn a_cpu_h264_encode_of_a_square_pixel_hevc_source_stays_1_1_with_the_colour_tags() {
    let (want, e) = cpu_h264_from(refs::HEVC_SQUARE);
    assert_eq!(want, Some(((1, 1), Color::BT709)));
    assert_eq!(e.video.route, Route::Cpu, "{:?}", e.reasons);
    assert_eq!(e.video.codec, Codec::H264);
    let got = frame_looks(&e.path, Codec::H264);
    assert_eq!(got.len() as u64, e.frames);
    assert!(got.iter().all(|l| *l == want), "{got:?}");
    assert_eq!(entry_aspects(&e.path), vec![None]);
}
