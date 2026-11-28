#![cfg(all(
    feature = "media",
    feature = "h264",
    feature = "hevc",
    feature = "aac",
    feature = "mp4",
    feature = "gpu",
    feature = "filter",
    feature = "mkv",
    feature = "vp9"
))]

#[allow(dead_code)]
#[path = "../src/testref.rs"]
mod testref;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use pito_codecs::media::{
    Bitstream, Choice, Frame, Packet, PixelFormat, Prefs, Rate, TimeBase, VideoFrame, decode_video,
    decode_video_gpu, probe,
};
use pito_codecs::{h264, mkv, mp4};

const SIZE: (u32, u32) = (160, 96);
const PICTURES: usize = 48;
const STEPS_MS: [i64; 8] = [33, 1, 2, 250, 17, 1, 400, 40];

struct Clip {
    path: PathBuf,
    time_base: TimeBase,
    times: Vec<i64>,
}

fn times(per_ms: i64, jitter: i64) -> Vec<i64> {
    let mut at = 0;
    (0..PICTURES)
        .map(|n| {
            let now = at;
            at += STEPS_MS[n % STEPS_MS.len()] * per_ms + n as i64 % 7 * jitter;
            now
        })
        .collect()
}

fn luma_of(n: usize) -> u8 {
    30 + 4 * n as u8
}

fn encoded() -> (Vec<u8>, Vec<Packet>) {
    let mut e = h264::Encoder::new(h264::EncoderConfig {
        width: SIZE.0,
        height: SIZE.1,
        fps: (30, 1),
        rate: Rate::Qp(12),
        gop: 12,
        b_frames: 2,
        threads: 1,
        bitstream: Bitstream::LengthPrefixed,
        ..Default::default()
    })
    .unwrap();
    let mut packets = Vec::new();
    for n in 0..PICTURES {
        let mut f = Frame::new(
            PixelFormat::Yuv420p8,
            SIZE.0,
            SIZE.1,
            n as i64,
            TimeBase::new(1, 30),
        );
        f.planes[0].data.fill(luma_of(n));
        for p in &mut f.planes[1..] {
            p.data.fill(128);
        }
        packets.extend(e.encode(&f).unwrap());
    }
    packets.extend(e.flush().unwrap());
    assert_eq!(packets.len(), PICTURES);
    assert!(
        packets.windows(2).any(|w| w[1].pts < w[0].pts),
        "the clip has no reordered pictures"
    );
    (e.avcc(), packets)
}

fn save(name: &str, bytes: &[u8]) -> PathBuf {
    let path = testref::scratch("video-times").join(name);
    testref::write_atomic(&path, bytes).unwrap();
    path
}

fn mp4_clip() -> &'static Clip {
    static CLIP: OnceLock<Clip> = OnceLock::new();
    CLIP.get_or_init(|| {
        const SCALE: u32 = 90_000;
        let times = times(90, 1);
        let (avcc, packets) = encoded();
        let mut w = mp4::Writer::new(Cursor::new(Vec::new()), mp4::Options::default()).unwrap();
        let config = mp4::AvcConfig::parse(&avcc).unwrap();
        let entry = mp4::SampleEntry::h264(config, SIZE.0 as u16, SIZE.1 as u16);
        let t = w.add_track(mp4::TrackConfig::new(entry, SCALE)).unwrap();
        let delay = 2 * 500 * 90;
        for (k, p) in packets.iter().enumerate() {
            let n = p.pts as usize;
            let next = times.get(k + 1).copied().unwrap_or(times[k] + 3000);
            w.push_sample(
                t,
                &p.data,
                times[n],
                times[k] - delay,
                (next - times[k]) as u32,
                p.keyframe,
            )
            .unwrap();
        }
        let bytes = w.finish_faststart().unwrap().into_inner();
        let path = save("variable.mp4", &bytes);
        let back = mp4::Reader::open(&path).unwrap();
        let track = &back.tracks[0];
        let mut held: Vec<i64> = track
            .samples
            .iter()
            .map(|s| s.pts + track.edit_offset)
            .collect();
        held.sort_unstable();
        assert_eq!(held, times, "the MP4 does not hold the times written");
        Clip {
            path,
            time_base: TimeBase::new(1, SCALE),
            times,
        }
    })
}

fn mkv_bytes(avcc: &[u8], packets: &[Packet], times: &[i64], first: i64) -> Vec<u8> {
    let mut w = mkv::Writer::new(Cursor::new(Vec::new()), mkv::Options::default());
    let cfg = mkv::TrackConfig::h264(avcc.to_vec(), SIZE.0, SIZE.1, TimeBase::new(1, 1000));
    let t = w.add_track(cfg).unwrap();
    for p in packets {
        w.push_sample(t, &p.data, first + times[p.pts as usize], None, p.keyframe)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn make_mkv(name: &str, first: i64) -> Clip {
    let times = times(1, 0);
    let (avcc, packets) = encoded();
    let path = save(name, &mkv_bytes(&avcc, &packets, &times, first));
    let back = mkv::Reader::open(&path).unwrap();
    let mut held: Vec<i64> = back.tracks[0].samples.iter().map(|s| s.pts).collect();
    held.sort_unstable();
    let written: Vec<i64> = times.iter().map(|t| first + t).collect();
    assert_eq!(held, written, "the MKV does not hold the times written");
    Clip {
        path,
        time_base: back.tracks[0].time_base,
        times,
    }
}

fn mkv_clip() -> &'static Clip {
    static CLIP: OnceLock<Clip> = OnceLock::new();
    CLIP.get_or_init(|| make_mkv("variable.mkv", 0))
}

fn late_mkv_clip() -> &'static Clip {
    static CLIP: OnceLock<Clip> = OnceLock::new();
    CLIP.get_or_init(|| make_mkv("variable-late.mkv", 5000))
}

fn clips() -> [&'static Clip; 3] {
    [mp4_clip(), mkv_clip(), late_mkv_clip()]
}

fn cpu() -> Prefs {
    Prefs {
        decode: Choice::Cpu,
        ..Prefs::default()
    }
}

fn number(f: &Frame) -> usize {
    let p = &f.planes[0];
    let sum: usize = p.data.iter().map(|&v| usize::from(v)).sum();
    let mean = sum as f64 / p.data.len() as f64;
    ((mean - 30.0) / 4.0).round() as usize
}

type Timed = (usize, i64, TimeBase);

fn timed(f: Frame) -> Timed {
    (number(&f), f.pts, f.time_base)
}

fn exact(path: &Path, from: f64, height: Option<u32>) -> Vec<Timed> {
    let video = decode_video(path, from, height, &cpu())
        .unwrap()
        .exact_times();
    let time_base = video.time_base;
    video
        .map(|f| timed(f.unwrap()))
        .inspect(|f| assert_eq!(f.2, time_base))
        .collect()
}

fn through_gpu_call(path: &Path, from: f64, size: Option<(u32, u32)>, ask: bool) -> Vec<Timed> {
    let mut video = decode_video_gpu(path, from, size, &cpu()).unwrap();
    if ask {
        video = video.exact_times();
    }
    let time_base = video.time_base;
    video
        .map(|f| {
            let f = f.unwrap();
            assert_eq!(f.time_base(), time_base);
            let pts = f.pts();
            let VideoFrame::Cpu(c) = f else {
                panic!("the CPU route gave a GPU frame");
            };
            assert_eq!(c.pts, pts);
            timed(c)
        })
        .collect()
}

fn want(clip: &Clip, first: usize) -> Vec<Timed> {
    (first..PICTURES)
        .map(|n| (n, clip.times[n], clip.time_base))
        .collect()
}

fn rounded(clip: &Clip, fps: (u32, u32)) -> Vec<i64> {
    clip.times
        .iter()
        .map(|&t| (clip.time_base.seconds(t) * f64::from(fps.0) / f64::from(fps.1)).round() as i64)
        .collect()
}

#[test]
fn every_picture_of_a_variable_rate_clip_has_the_containers_own_time() {
    for clip in clips() {
        let name = clip.path.display();
        assert_eq!(exact(&clip.path, 0.0, None), want(clip, 0), "{name}");
        assert_eq!(exact(&clip.path, 0.0, Some(48)), want(clip, 0), "{name}");
        assert_eq!(
            through_gpu_call(&clip.path, 0.0, None, true),
            want(clip, 0),
            "{name}"
        );
        assert_eq!(
            through_gpu_call(&clip.path, 0.0, Some((80, 48)), true),
            want(clip, 0),
            "{name}"
        );
        assert!(clip.times.windows(2).all(|w| w[1] > w[0]));
    }
}

#[test]
fn exact_times_stay_exact_after_a_seek() {
    for clip in clips() {
        for n in [1, 2, 3, 11, 12, 13, 25, 30, 41, PICTURES - 1] {
            let at = clip.time_base.seconds(clip.times[n]);
            let held = clip
                .times
                .get(n + 1)
                .map_or(at + 0.2, |&t| at + (clip.time_base.seconds(t) - at) * 0.4);
            for from in [at, held] {
                let name = format!("{} from {from}", clip.path.display());
                assert_eq!(exact(&clip.path, from, None), want(clip, n), "{name}");
                assert_eq!(
                    through_gpu_call(&clip.path, from, None, true),
                    want(clip, n),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn without_asking_the_times_are_still_rounded_to_the_average_rate() {
    for clip in clips() {
        let name = clip.path.display();
        let fps = probe(&clip.path, &cpu()).unwrap().fps;
        let numbers = rounded(clip, fps);
        assert!(
            numbers.windows(2).any(|w| w[0] == w[1]),
            "{name}: no two pictures fall within one step of {fps:?}"
        );
        let time_base = TimeBase::new(fps.1, fps.0);
        let expected: Vec<Timed> = (0..PICTURES).map(|n| (n, numbers[n], time_base)).collect();
        let video = decode_video(&clip.path, 0.0, None, &cpu()).unwrap();
        assert_eq!(video.time_base, time_base, "{name}");
        let plain: Vec<Timed> = video.map(|f| timed(f.unwrap())).collect();
        assert_eq!(plain, expected, "{name}");
        assert_eq!(
            through_gpu_call(&clip.path, 0.0, None, false),
            expected,
            "{name}"
        );
    }
}
