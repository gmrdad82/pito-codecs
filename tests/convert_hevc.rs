use std::fs;
use std::path::{Path, PathBuf};

use pito_codecs::gpu::{self, HwEncoder};
use pito_codecs::media::{
    AudioBuffer, Canvas, Codec, ExportOptions, Frame, PixelFormat, Prefs, Rate, TimeBase,
    VideoFrame, export_frames, probe,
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
    fn a_converted_file_is_hevc_main_8_bit_at_the_asked_size_rate_and_one_qp() {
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
                "--codec",
                "hevc",
                "--qp",
                "18",
                "--size",
                "480",
                "--fps",
                "24",
                "--loudness",
                "youtube",
            ],
        ));
        hevc_at(&dir.join("out.mp4"), (480, 270), (24, 1), 18);
        ok(&pcod(
            &dir,
            &[
                "clip.mp4", "cut.mov", "--codec", "hevc", "--qp", "18", "--from", "0.5", "--to",
                "1.5",
            ],
        ));
        hevc_at(&dir.join("cut.mov"), (640, 360), (30, 1), 18);
    }

    #[test]
    fn qp_with_crf_and_codec_with_another_container_are_refused() {
        let dir = dir("refused");
        for (args, words) in [
            (
                &[
                    "in.mp4", "out.mp4", "--codec", "hevc", "--crf", "20", "--qp", "18",
                ][..],
                "--crf and --qp both set the quality",
            ),
            (
                &["in.mp4", "out.webm", "--codec", "hevc"][..],
                "--codec fits a .mp4 or .mov output",
            ),
            (
                &["in.mp4", "out.mp4", "--codec", "hevc", "--profile", "best"][..],
                "--codec hevc takes --qp or --crf",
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

fn picture(n: u64, size: (u32, u32), spent: Option<Frame>) -> Frame {
    let mut f = spent.unwrap_or_else(|| {
        Frame::new(
            PixelFormat::Yuv420p8,
            size.0,
            size.1,
            0,
            TimeBase::new(1, 30),
        )
    });
    let (w, h) = (f.width as usize, f.height as usize);
    let stride = f.planes[0].stride;
    for y in 0..h {
        for (x, px) in f.planes[0].data[y * stride..y * stride + w]
            .iter_mut()
            .enumerate()
        {
            *px = (16 + (x + y + n as usize * 3) % 200) as u8;
        }
    }
    for p in &mut f.planes[1..] {
        p.data.fill(128);
    }
    f
}

#[test]
fn export_frames_writes_hevc_main_8_bit_at_one_qp_on_every_frame() {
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
        ExportOptions {
            video: Codec::Hevc,
            qp: Some(18),
            ..ExportOptions::default()
        },
        |n, spent| Ok((n < count).then(|| VideoFrame::Cpu(picture(n, size, spent)))),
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
