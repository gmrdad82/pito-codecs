use std::fs;
use std::path::{Path, PathBuf};

use pito_codecs::gpu::{self, HwEncoder};
use pito_codecs::media::{
    AudioBuffer, Canvas, Codec, ExportOptions, Prefs, Rate, VideoFrame, export_frames, probe,
};
use pito_codecs::mp4::Reader;

fn dir(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tmp/convert-hevc")
        .join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn gpu_hevc() -> bool {
    let config = gpu::EncoderConfig {
        width: 640,
        height: 360,
        fps: (30, 1),
        profile: gpu::Profile::Main,
        rate: Rate::Qp(18),
        ..Default::default()
    };
    match HwEncoder::new(Codec::Hevc, &config) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("skipped: no GPU HEVC encoder ({e})");
            false
        }
    }
}

fn hevc_at(path: &Path, size: (u32, u32), fps: (u32, u32), qp: i32) {
    let p = probe(path, &Prefs::default()).unwrap();
    assert_eq!(p.video_codec, Some(Codec::Hevc), "{}", path.display());
    assert_eq!(p.profile, "Main");
    assert_eq!(p.bit_depth, 8);
    assert_eq!((p.width, p.height), size);
    assert_eq!(p.fps, fps);
    let r = Reader::open(path).unwrap();
    let track = &r.tracks[r.video().unwrap()];
    assert_eq!(&track.entry().unwrap().format, b"hvc1");
    let hvcc = track.extradata().unwrap();
    assert!(!track.samples.is_empty());
    for n in 0..track.samples.len() {
        let qps =
            pito_codecs::hevc::slice_qps(&hvcc, &r.read(r.video().unwrap(), n).unwrap()).unwrap();
        assert!(!qps.is_empty(), "frame {n} has no slice");
        assert!(qps.iter().all(|q| *q == qp), "frame {n}: {qps:?}");
    }
}

#[cfg(feature = "cli")]
mod cli {
    use super::*;
    use std::process::{Command, Output};

    fn pcod(dir: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_pcod"))
            .args(args)
            .current_dir(dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    }

    fn ok(out: &Output) {
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn clip(dir: &Path) {
        ok(&pcod(
            dir,
            &[
                "synth",
                "clip.mp4",
                "--size",
                "640x360",
                "--fps",
                "30",
                "--duration",
                "2",
                "--audio",
                "sine:440",
            ],
        ));
    }

    #[test]
    fn a_convert_with_no_codec_is_hevc_main_8_bit_at_qp_18_on_every_frame() {
        if !gpu_hevc() {
            return;
        }
        let dir = dir("convert");
        clip(&dir);
        ok(&pcod(
            &dir,
            &[
                "convert",
                "clip.mp4",
                "out.mp4",
                "--size",
                "480",
                "--fps",
                "24",
                "--loudness",
                "youtube",
            ],
        ));
        hevc_at(&dir.join("out.mp4"), (480, 270), (24, 1), 18);
        ok(&pcod(&dir, &["clip.mp4", "plain.mov"]));
        hevc_at(&dir.join("plain.mov"), (640, 360), (30, 1), 18);
    }

    #[test]
    fn a_convert_with_qp_24_is_hevc_at_qp_24_on_every_frame() {
        if !gpu_hevc() {
            return;
        }
        let dir = dir("qp");
        clip(&dir);
        ok(&pcod(
            &dir,
            &[
                "clip.mp4", "cut.mov", "--qp", "24", "--from", "0.5", "--to", "1.5",
            ],
        ));
        hevc_at(&dir.join("cut.mov"), (640, 360), (30, 1), 24);
        ok(&pcod(
            &dir,
            &["clip.mp4", "fast.mp4", "--profile", "fast", "--qp", "24"],
        ));
        hevc_at(&dir.join("fast.mp4"), (640, 360), (30, 1), 24);
    }

    #[test]
    fn a_convert_with_codec_h264_is_h264() {
        let dir = dir("h264");
        clip(&dir);
        ok(&pcod(&dir, &["clip.mp4", "out.mp4", "--codec", "h264"]));
        let p = probe(&dir.join("out.mp4"), &Prefs::default()).unwrap();
        assert_eq!(p.video_codec, Some(Codec::H264));
    }

    #[test]
    fn pcod_encode_writes_hevc_at_qp_18_by_default() {
        if !gpu_hevc() {
            return;
        }
        let dir = dir("encode");
        clip(&dir);
        ok(&pcod(&dir, &["encode", "clip.mp4", "enc.mp4"]));
        hevc_at(&dir.join("enc.mp4"), (640, 360), (30, 1), 18);
    }

    #[test]
    fn qp_with_crf_and_codec_with_another_container_are_refused() {
        let dir = dir("refused");
        for (args, words) in [
            (
                &["in.mp4", "out.mp4", "--crf", "20", "--qp", "18"][..],
                "--crf and --qp both set the quality",
            ),
            (
                &["in.mp4", "out.webm", "--codec", "hevc"][..],
                "--codec fits a .mp4 or .mov output",
            ),
            (
                &[
                    "in.mp4",
                    "out.mp4",
                    "--codec",
                    "h264",
                    "--profile",
                    "fast",
                    "--crf",
                    "20",
                ][..],
                "--crf fits balanced or best on H.264",
            ),
        ] {
            let out = pcod(&dir, args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
            assert!(stderr.contains(words), "{args:?}: {stderr}");
            assert!(!dir.join("out.mp4").exists());
        }
    }
}

#[test]
fn export_options_default_writes_hevc_main_8_bit_at_qp_18_on_every_frame() {
    if !gpu_hevc() {
        return;
    }
    let size = (640, 360);
    let count = 45u64;
    let out = dir("frames").join("frames.mp4");
    let done = export_frames(
        &out,
        Canvas {
            width: size.0,
            height: size.1,
            fps: (30, 1),
            frames: Some(count),
        },
        ExportOptions::default(),
        |n, spent| Ok((n < count).then(|| VideoFrame::Cpu(super::media::picture(n, size, spent)))),
        |_, frames| {
            let mut buf = AudioBuffer::new(48_000, 2);
            buf.samples = vec![0.0; frames * 2];
            Ok(buf)
        },
        |_| true,
    )
    .unwrap();
    assert_eq!(done.frames, count);
    hevc_at(&out, size, (30, 1), 18);
}
