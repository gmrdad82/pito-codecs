use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};

use pito_codecs::filter::{
    ColorSpec, Image, ImageMut, Kernel, Light, Matrix, ProgressBar, Range, Rotation, Scaler,
    Transfer, bar_fraction, convert_color, rgba_to_yuv, rotate,
};
use pito_codecs::gpu::{self, Backend, HwEncoder};
use pito_codecs::media::{
    self, AudioBuffer, Bitstream, Codec, Frame, Packet, PixelFormat, Plane, Prefs, Rate, Rgba,
    TimeBase,
};
use pito_codecs::{aac, gif, h264, mkv, mp4, opus, png, vp9, webp};
use rayon::prelude::*;

use super::Fail;
use super::plan::{Container, SAMPLE_RATE};
use super::profile::{Encoder, Preset};
use super::progress::Progress;
use super::quality;
use super::source::{Kind, Media};

#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped before it finished")
    }
}

impl std::error::Error for Stopped {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audio {
    Copy { codec: String },
    Aac { kbps: u32 },
    Opus { kbps: u32 },
}

pub struct Job<'a> {
    pub media: &'a Media,
    pub container: Container,
    pub encoder: &'a Encoder,
    pub size: (u32, u32),
    pub fps: (u32, u32),
    pub frames: Option<u64>,
    pub audio: Option<Audio>,
    pub partial: &'a Path,
    pub tune: Option<&'a str>,
    pub level: Option<media::LevelPlan>,
    pub audio_path: Option<&'a Path>,
    pub profile: &'a str,
    pub alpha: bool,
    pub bar: Option<ProgressBar>,
    pub window: Option<(i64, i64)>,
    pub stop: &'a AtomicBool,
    pub progress: &'a Progress,
}

pub struct Done {
    pub device: String,
    pub notes: Vec<String>,
}

enum Pic {
    Gpu(gpu::GpuFrame),
    Yuv(Frame),
    Rgba(Rgba),
    YuvAlpha(Frame, Plane),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Want {
    Yuv,
    Rgba,
    YuvAlpha,
}

fn stopped(stop: &AtomicBool) -> Result<(), Fail> {
    if stop.load(Ordering::Relaxed) {
        Err(Box::new(Stopped))
    } else {
        Ok(())
    }
}

fn spec_of(color: gpu::Color) -> ColorSpec {
    let matrix = match color.matrix {
        5 | 6 => Matrix::Bt601,
        9 | 10 => Matrix::Bt2020,
        _ => Matrix::Bt709,
    };
    let range = if color.full_range {
        Range::Full
    } else {
        Range::Limited
    };
    ColorSpec::new(matrix, range)
}

fn rotation_of(degrees: u16) -> Option<Rotation> {
    match degrees % 360 {
        90 => Some(Rotation::R90),
        180 => Some(Rotation::R180),
        270 => Some(Rotation::R270),
        _ => None,
    }
}

struct YuvFix {
    rotation: Option<Rotation>,
    size: (u32, u32),
    scaler: Option<Scaler>,
    from: ColorSpec,
    rgba: bool,
}

fn linear(
    src: (u32, u32),
    dst: (u32, u32),
    from: ColorSpec,
    format: PixelFormat,
    transfer: Transfer,
) -> Result<Scaler, Fail> {
    Ok(
        Scaler::new(src.0, src.1, dst.0, dst.1, format, Kernel::Lanczos)?
            .light(Light::Linear)
            .transfer(transfer)
            .color(from, ColorSpec::BT709)
            .output(PixelFormat::Yuv420p8),
    )
}

impl YuvFix {
    fn apply(&mut self, frame: Frame) -> Result<Pic, Fail> {
        let mut frame = match self.rotation {
            Some(r) => {
                let mut out = Frame::new(frame.format, 0, 0, frame.pts, frame.time_base);
                rotate(&frame, r, &mut out)?;
                out
            }
            None => frame,
        };
        if (frame.width, frame.height) != self.size || self.rgba {
            if self.scaler.is_none() {
                self.scaler = Some(linear(
                    (frame.width, frame.height),
                    self.size,
                    self.from,
                    frame.format,
                    Transfer::Bt1886,
                )?);
            }
            if let Some(s) = &self.scaler {
                if self.rgba {
                    let mut rgba = Rgba::new(self.size.0, self.size.1);
                    s.convert(Image::Yuv(&frame), ImageMut::Rgba(&mut rgba))?;
                    return Ok(Pic::Rgba(rgba));
                }
                let mut out = Frame::new(
                    PixelFormat::Yuv420p8,
                    self.size.0,
                    self.size.1,
                    frame.pts,
                    frame.time_base,
                );
                s.convert(Image::Yuv(&frame), ImageMut::Yuv(&mut out))?;
                return Ok(Pic::Yuv(out));
            }
        }
        if self.from != ColorSpec::BT709 || frame.format != PixelFormat::Yuv420p8 {
            let mut out = Frame::new(
                PixelFormat::Yuv420p8,
                frame.width,
                frame.height,
                frame.pts,
                frame.time_base,
            );
            convert_color(
                &frame,
                self.from,
                ColorSpec::BT709,
                PixelFormat::Yuv420p8,
                &mut out,
            )?;
            frame = out;
        }
        Ok(Pic::Yuv(frame))
    }
}

pub struct ToRgba(YuvFix);

impl ToRgba {
    pub fn new(media: &Media, size: (u32, u32)) -> ToRgba {
        ToRgba(YuvFix {
            rotation: rotation_of(media.rotation),
            size,
            scaler: None,
            from: spec_of(media.color),
            rgba: true,
        })
    }

    pub fn apply(&mut self, frame: Frame) -> Result<Rgba, Fail> {
        match self.0.apply(frame)? {
            Pic::Rgba(img) => Ok(img),
            _ => Err("a frame did not turn into RGBA".into()),
        }
    }
}

pub struct AlphaToRgba {
    fix: RgbaFix,
    rotation: u16,
    color: media::Color,
}

impl AlphaToRgba {
    pub fn new(
        coded: (u32, u32),
        color: media::Color,
        rotation: u16,
        size: (u32, u32),
    ) -> Result<AlphaToRgba, Fail> {
        AlphaToRgba::with(coded, color, rotation, size, Want::Rgba)
    }

    fn with(
        (width, height): (u32, u32),
        color: media::Color,
        rotation: u16,
        size: (u32, u32),
        want: Want,
    ) -> Result<AlphaToRgba, Fail> {
        let shown = if rotation % 180 == 90 {
            (height, width)
        } else {
            (width, height)
        };
        Ok(AlphaToRgba {
            fix: RgbaFix::new(shown, size, want, Transfer::Bt1886)?,
            rotation,
            color,
        })
    }

    fn pic(&self, f: &Frame, a: Option<&Plane>) -> Result<Pic, Fail> {
        let img = media::to_rgba_alpha(f, a, 0, self.color);
        let img = if self.rotation.is_multiple_of(360) {
            img
        } else {
            media::rotate(&img, self.rotation)
        };
        self.fix.apply(img)
    }

    pub fn apply(&self, f: &Frame, a: Option<&Plane>) -> Result<Rgba, Fail> {
        match self.pic(f, a)? {
            Pic::Rgba(img) => Ok(img),
            _ => Err("a frame did not turn into RGBA".into()),
        }
    }
}

fn premultiply(img: &mut Rgba) {
    for px in img.data.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a < 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
            px[3] = 255;
        }
    }
}

struct RgbaFix {
    size: (u32, u32),
    want: Want,
    scaler: Option<Scaler>,
}

impl RgbaFix {
    fn new(
        src: (u32, u32),
        size: (u32, u32),
        want: Want,
        transfer: Transfer,
    ) -> Result<RgbaFix, Fail> {
        let scaler = if src != size {
            Some(linear(
                src,
                size,
                ColorSpec::BT709,
                PixelFormat::Yuv420p8,
                transfer,
            )?)
        } else {
            None
        };
        Ok(RgbaFix { size, want, scaler })
    }

    fn apply(&self, mut img: Rgba) -> Result<Pic, Fail> {
        if self.want == Want::Yuv {
            premultiply(&mut img);
        }
        let (w, h) = self.size;
        let blank = || Frame::new(PixelFormat::Yuv420p8, w, h, 0, TimeBase::new(1, 1));
        match (&self.scaler, self.want) {
            (Some(s), Want::Rgba) => {
                let mut out = Rgba::new(w, h);
                s.convert(Image::Rgba(&img), ImageMut::Rgba(&mut out))?;
                Ok(Pic::Rgba(out))
            }
            (Some(s), Want::Yuv) => {
                let mut frame = blank();
                s.convert(Image::Rgba(&img), ImageMut::Yuv(&mut frame))?;
                Ok(Pic::Yuv(frame))
            }
            (Some(s), Want::YuvAlpha) => {
                let mut frame = blank();
                let mut plane = Plane {
                    data: Vec::new(),
                    stride: 0,
                    width: 0,
                    height: 0,
                };
                s.convert(Image::Rgba(&img), ImageMut::Yuva(&mut frame, &mut plane))?;
                Ok(Pic::YuvAlpha(frame, plane))
            }
            (None, Want::Rgba) => Ok(Pic::Rgba(img)),
            (None, Want::Yuv) => {
                let mut frame = blank();
                rgba_to_yuv(&img, ColorSpec::BT709, PixelFormat::Yuv420p8, &mut frame)?;
                Ok(Pic::Yuv(frame))
            }
            (None, Want::YuvAlpha) => {
                let mut frame = blank();
                rgba_to_yuv(&img, ColorSpec::BT709, PixelFormat::Yuv420p8, &mut frame)?;
                let plane = Plane {
                    data: img.data.chunks_exact(4).map(|px| px[3]).collect(),
                    stride: w as usize,
                    width: w as usize,
                    height: h as usize,
                };
                Ok(Pic::YuvAlpha(frame, plane))
            }
        }
    }
}

struct Retime {
    fps: (u32, u32),
    origin: Option<f64>,
    next: i64,
}

impl Retime {
    fn slot(&mut self, seconds: f64) -> i64 {
        let origin = *self.origin.get_or_insert(seconds);
        ((seconds - origin) * self.fps.0 as f64 / self.fps.1.max(1) as f64 + 1e-9).round() as i64
    }

    fn span(&mut self, at: i64, until: i64) -> std::ops::Range<i64> {
        let first = self.next.max(at);
        if until <= first {
            return first..first;
        }
        self.next = until;
        first..until
    }
}

fn send_span(
    tx: &SyncSender<Result<Pic, Fail>>,
    pic: Pic,
    span: std::ops::Range<i64>,
) -> Result<(), Fail> {
    let count = span.end - span.start;
    if let Pic::Gpu(_) = pic {
        if count > 0 {
            tx.send(Ok(pic))
                .map_err(|_| Fail::from("the encoder stopped"))?;
        }
        return Ok(());
    }
    for _ in 1..count {
        let copy = match &pic {
            Pic::Gpu(_) => continue,
            Pic::Yuv(f) => Pic::Yuv(f.clone()),
            Pic::Rgba(r) => Pic::Rgba(r.clone()),
            Pic::YuvAlpha(f, a) => Pic::YuvAlpha(f.clone(), a.clone()),
        };
        tx.send(Ok(copy))
            .map_err(|_| Fail::from("the encoder stopped"))?;
    }
    if count > 0 {
        tx.send(Ok(pic))
            .map_err(|_| Fail::from("the encoder stopped"))?;
    }
    Ok(())
}

fn lead_in(first: i64, fps: (u32, u32)) -> f64 {
    if first > 0 {
        (first as f64 - 0.5) * f64::from(fps.1) / f64::from(fps.0.max(1))
    } else {
        0.0
    }
}

fn produce_file(
    job: &Job,
    rgba: bool,
    tx: &SyncSender<Result<Pic, Fail>>,
) -> Result<Vec<String>, Fail> {
    let media = job.media;
    let (first, end) = job.window.unwrap_or((0, i64::MAX));
    let video = media::decode_video(
        &media.path,
        lead_in(first, media.fps),
        None,
        &Prefs::default(),
    )?;
    let notes = video.reasons.clone();
    let mut fix = YuvFix {
        rotation: rotation_of(media.rotation),
        size: job.size,
        scaler: None,
        from: spec_of(media.color),
        rgba,
    };
    let mut retime = Retime {
        fps: job.fps,
        origin: None,
        next: 0,
    };
    let mut held: Option<(Frame, i64)> = None;
    for frame in video {
        stopped(job.stop)?;
        let frame = frame?;
        if frame.pts < first {
            continue;
        }
        if frame.pts >= end {
            break;
        }
        let slot = retime.slot(frame.time_base.seconds(frame.pts));
        if let Some((f, at)) = held.take() {
            let span = retime.span(at, slot);
            if !span.is_empty() {
                send_span(tx, fix.apply(f)?, span)?;
            }
        }
        held = Some((frame, slot));
    }
    if let Some((f, at)) = held.take() {
        let step = f64::from(media.fps.1.max(1)) / f64::from(media.fps.0.max(1));
        let end = retime.slot(f.time_base.seconds(f.pts) + step);
        let until = if retime.next == 0 {
            end.max(at + 1)
        } else {
            end
        };
        let span = retime.span(at, until);
        if !span.is_empty() {
            send_span(tx, fix.apply(f)?, span)?;
        }
    }
    Ok(notes)
}

pub fn gpu_direct(media: &Media, encoder: &Encoder, fps: (u32, u32)) -> bool {
    let reduced = |(n, d): (u32, u32)| {
        let g = (1..=n.min(d))
            .rev()
            .find(|g| n % g == 0 && d % g == 0)
            .unwrap_or(1);
        (n / g.max(1), d / g.max(1))
    };
    matches!(encoder, Encoder::H264Gpu { .. } | Encoder::Hevc { .. })
        && media.kind == Kind::File
        && !media.alpha
        && media.rotation.is_multiple_of(360)
        && media.bit_depth == 8
        && !media.anamorphic()
        && spec_of(media.color) == ColorSpec::BT709
        && reduced(media.fps) == reduced(fps)
}

fn produce_gpu(job: &Job, tx: &SyncSender<Result<Pic, Fail>>) -> Result<Vec<String>, Fail> {
    let video = media::decode_video_gpu(&job.media.path, 0.0, Some(job.size), &Prefs::default())?;
    let notes = video.reasons.clone();
    for frame in video {
        stopped(job.stop)?;
        let pic = match frame? {
            media::VideoFrame::Gpu(g) => Pic::Gpu(g),
            media::VideoFrame::Cpu(f) => Pic::Yuv(f),
        };
        tx.send(Ok(pic))
            .map_err(|_| Fail::from("the encoder stopped"))?;
    }
    Ok(notes)
}

fn produce_alpha(
    job: &Job,
    want: Want,
    tx: &SyncSender<Result<Pic, Fail>>,
) -> Result<Vec<String>, Fail> {
    let media = job.media;
    let (first, end) = job.window.unwrap_or((0, i64::MAX));
    let mut video = media::decode_alpha(&media.path, lead_in(first, media.fps))?;
    let fix = AlphaToRgba::with(
        (video.width, video.height),
        video.color,
        media.rotation,
        job.size,
        want,
    )?;
    let mut retime = Retime {
        fps: job.fps,
        origin: None,
        next: 0,
    };
    let mut held: Option<(Frame, Option<Plane>, i64)> = None;
    while let Some((frame, alpha)) = video.next_frame()? {
        stopped(job.stop)?;
        if frame.pts < first {
            continue;
        }
        if frame.pts >= end {
            break;
        }
        let slot = retime.slot(frame.time_base.seconds(frame.pts));
        if let Some((f, a, at)) = held.take() {
            let span = retime.span(at, slot);
            if !span.is_empty() {
                send_span(tx, fix.pic(&f, a.as_ref())?, span)?;
            }
        }
        held = Some((frame, alpha, slot));
    }
    if let Some((f, a, at)) = held.take() {
        let step = f64::from(media.fps.1.max(1)) / f64::from(media.fps.0.max(1));
        let end = retime.slot(f.time_base.seconds(f.pts) + step);
        let until = if retime.next == 0 {
            end.max(at + 1)
        } else {
            end
        };
        let span = retime.span(at, until);
        if !span.is_empty() {
            send_span(tx, fix.pic(&f, a.as_ref())?, span)?;
        }
    }
    Ok(Vec::new())
}

fn produce_frames(
    job: &Job,
    files: &[PathBuf],
    want: Want,
    tx: &SyncSender<Result<Pic, Fail>>,
) -> Result<Vec<String>, Fail> {
    let media = job.media;
    let fix = RgbaFix::new((media.width, media.height), job.size, want, Transfer::Srgb)?;
    let mut retime = Retime {
        fps: job.fps,
        origin: None,
        next: 0,
    };
    let rate = media.fps_value().max(1e-9);
    let mut slots: Vec<i64> = (0..=files.len())
        .map(|i| retime.slot(i as f64 / rate))
        .collect();
    if let Some(last) = slots.last_mut() {
        *last = (*last).max(1);
    }
    let batch = rayon::current_num_threads().clamp(2, 32) * 2;
    let first = (media.width, media.height);
    for (start, chunk) in files.chunks(batch).enumerate().map(|(k, c)| (k * batch, c)) {
        stopped(job.stop)?;
        let made: Vec<Result<Option<Pic>, Fail>> = chunk
            .par_iter()
            .enumerate()
            .map(|(k, path)| {
                let i = start + k;
                let until = slots[i + 1];
                if until <= slots[i] {
                    return Ok(None);
                }
                let at = |e: &dyn std::fmt::Display| -> Fail {
                    format!("{}: {e}", path.display()).into()
                };
                let data = std::fs::read(path).map_err(|e| at(&e))?;
                let img = png::decode(&data).map_err(|e| at(&e))?;
                if (img.width, img.height) != first {
                    return Err(at(&format_args!(
                        "the frame is {}x{}, the first is {}x{}",
                        img.width, img.height, first.0, first.1
                    )));
                }
                fix.apply(img).map(Some)
            })
            .collect();
        for (k, pic) in made.into_iter().enumerate() {
            let i = start + k;
            let until = slots[i + 1];
            let span = retime.span(slots[i], until);
            if let Some(pic) = pic? {
                send_span(tx, pic, span)?;
            }
        }
    }
    Ok(Vec::new())
}

fn produce_gif(
    job: &Job,
    want: Want,
    tx: &SyncSender<Result<Pic, Fail>>,
) -> Result<Vec<String>, Fail> {
    let media = job.media;
    let fix = RgbaFix::new((media.width, media.height), job.size, want, Transfer::Srgb)?;
    media::gif_frames(&media.path, Some(job.fps), |f| -> Result<(), Fail> {
        stopped(job.stop)?;
        if f.ticks.is_empty() {
            return Ok(());
        }
        let span = i64::try_from(f.ticks.start).unwrap_or(i64::MAX)
            ..i64::try_from(f.ticks.end).unwrap_or(i64::MAX);
        send_span(tx, fix.apply(f.image.clone())?, span)
    })?;
    Ok(Vec::new())
}

enum VEnc {
    H264(Box<h264::Encoder>),
    Gpu(Box<HwEncoder>, Codec),
    Vp9(Box<vp9::Encoder>),
    Vp9Alpha(Box<vp9::AlphaEncoder>),
}

type Coded = Vec<(Packet, Option<Vec<u8>>)>;

fn plain(packets: Vec<Packet>) -> Coded {
    packets.into_iter().map(|p| (p, None)).collect()
}

fn paired(packets: Vec<(Packet, Vec<u8>)>) -> Coded {
    packets.into_iter().map(|(p, a)| (p, Some(a))).collect()
}

impl VEnc {
    fn encode(&mut self, frame: &Frame, alpha: Option<&Plane>) -> Result<Coded, Fail> {
        Ok(match (self, alpha) {
            (VEnc::H264(e), _) => plain(e.encode(frame)?),
            (VEnc::Gpu(e, _), _) => plain(e.encode(frame)?),
            (VEnc::Vp9(e), _) => plain(e.encode(frame)?),
            (VEnc::Vp9Alpha(e), Some(a)) => paired(e.encode(frame, a)?),
            (VEnc::Vp9Alpha(_), None) => {
                return Err("a frame without its alpha plane".into());
            }
        })
    }

    fn flush(&mut self) -> Result<Coded, Fail> {
        Ok(match self {
            VEnc::H264(e) => plain(e.flush()?),
            VEnc::Gpu(e, _) => plain(e.flush()?),
            VEnc::Vp9(e) => plain(e.flush()?),
            VEnc::Vp9Alpha(e) => paired(e.flush()?),
        })
    }

    fn extradata(&self) -> Option<Vec<u8>> {
        match self {
            VEnc::H264(e) => Some(e.avcc()),
            VEnc::Gpu(e, _) => e.extradata().map(<[u8]>::to_vec),
            VEnc::Vp9(_) | VEnc::Vp9Alpha(_) => Some(Vec::new()),
        }
    }

    fn codec(&self) -> Codec {
        match self {
            VEnc::H264(_) => Codec::H264,
            VEnc::Gpu(_, codec) => *codec,
            VEnc::Vp9(_) | VEnc::Vp9Alpha(_) => Codec::Vp9,
        }
    }
}

fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::VaApi => "VAAPI",
        Backend::Nvenc => "NVENC",
        Backend::VideoToolbox => "VideoToolbox",
        Backend::MediaFoundation => "Media Foundation",
    }
}

fn device_of(backend: Backend) -> String {
    let name = backend_name(backend);
    match gpu::driver(backend) {
        Ok(d) => {
            let short = d
                .split_once(" for ")
                .map(|(_, rest)| rest.split(" (").next().unwrap_or(rest))
                .unwrap_or(&d)
                .trim();
            format!("{name}: {short}")
        }
        Err(_) => name.to_string(),
    }
}

fn gop_of(fps: (u32, u32)) -> u32 {
    let per_second = fps.0.div_ceil(fps.1.max(1)).max(1);
    (per_second * 10).clamp(1, 250)
}

fn gpu_config(job: &Job, codec: Codec, rate: Rate) -> gpu::EncoderConfig {
    gpu::EncoderConfig {
        width: job.size.0,
        height: job.size.1,
        fps: job.fps,
        profile: if codec == Codec::Hevc {
            gpu::Profile::Main
        } else {
            gpu::Profile::High
        },
        rate,
        gop: gop_of(job.fps),
        b_frames: 0,
        bitstream: Bitstream::LengthPrefixed,
        sar: (1, 1),
        color: gpu::Color::BT709,
    }
}

fn cpu_h264(job: &Job, preset: h264::Preset, rate: Rate) -> Result<VEnc, Fail> {
    let e = h264::Encoder::new(h264::EncoderConfig {
        width: job.size.0,
        height: job.size.1,
        fps: job.fps,
        profile: h264::Profile::High,
        preset,
        rate,
        gop: gop_of(job.fps),
        b_frames: if matches!(rate, Rate::Qp(_)) { 0 } else { 2 },
        threads: 0,
        bitstream: Bitstream::LengthPrefixed,
        sar: (1, 1),
        color: gpu::Color::BT709,
    })?;
    Ok(VEnc::H264(Box::new(e)))
}

fn video_encoder(job: &Job, notes: &mut Vec<String>) -> Result<(VEnc, String), Fail> {
    let animation = job.tune == Some("animation");
    match job.encoder {
        Encoder::H264 { preset, rate } => {
            let name = match preset {
                Preset::Balanced => "balanced",
                Preset::Quality => "best",
            };
            let rate = match rate {
                Rate::Crf(crf) => quality::h264_rate(name, Some(f32::from(*crf)), animation),
                other => *other,
            };
            Ok((
                cpu_h264(job, quality::h264_preset(name), rate)?,
                "CPU".into(),
            ))
        }
        Encoder::Hevc { rate } => {
            let mut why = Vec::new();
            for codec in [Codec::Hevc, Codec::H264] {
                match HwEncoder::new(codec, &gpu_config(job, codec, *rate)) {
                    Ok(e) => {
                        if codec != Codec::Hevc {
                            notes.push(format!(
                                "no GPU HEVC encoder ({}); encoding H.264 on the GPU",
                                why.join("; ")
                            ));
                        }
                        let device = device_of(e.backend());
                        return Ok((VEnc::Gpu(Box::new(e), codec), device));
                    }
                    Err(e) => why.push(format!("{codec}: {e}")),
                }
            }
            notes.push(format!(
                "no GPU encoder ({}); encoding H.264 on the CPU",
                why.join("; ")
            ));
            Ok((
                cpu_h264(job, quality::h264_preset(job.profile), *rate)?,
                "CPU".into(),
            ))
        }
        Encoder::H264Gpu { qp } => {
            let config = gpu_config(job, Codec::H264, Rate::Qp((*qp).min(51)));
            match HwEncoder::new(Codec::H264, &config) {
                Ok(e) => {
                    let device = device_of(e.backend());
                    Ok((VEnc::Gpu(Box::new(e), Codec::H264), device))
                }
                Err(e) => {
                    notes.push(format!(
                        "no GPU H.264 encoder ({e}); encoding on the CPU at the balanced preset"
                    ));
                    Ok((
                        cpu_h264(job, h264::Preset::Balanced, Rate::Qp(*qp))?,
                        "CPU".into(),
                    ))
                }
            }
        }
        Encoder::Vp9 { crf } => {
            let rate = match quality::vp9_rate(job.profile, Some(f32::from(*crf))) {
                Rate::Crf(c) => vp9::Rate::Crf(c),
                Rate::Qp(q) => vp9::Rate::Q(q),
                Rate::Bitrate(k) | Rate::Vbr { kbps: k, .. } => vp9::Rate::Bitrate(k),
            };
            let config = vp9::EncoderConfig {
                width: job.size.0,
                height: job.size.1,
                fps: job.fps,
                rate,
                gop: gop_of(job.fps).max(120),
                threads: 0,
                aq: false,
            };
            if job.alpha {
                let mut e = vp9::AlphaEncoder::new(config)?;
                e.set_color(2, false)?;
                return Ok((VEnc::Vp9Alpha(Box::new(e)), "CPU".into()));
            }
            let mut e = vp9::Encoder::new(config)?;
            e.set_color(2, false)?;
            Ok((VEnc::Vp9(Box::new(e)), "CPU".into()))
        }
        _ => Err("this encoder writes no video track".into()),
    }
}

enum Sink {
    Mp4(Box<mp4::Writer>),
    Mkv(Box<mkv::Writer>),
}

struct Mux {
    sink: Sink,
    video: usize,
    audio: Option<usize>,
    step: i64,
    last_dts: Option<i64>,
    video_tb: TimeBase,
}

impl Mux {
    fn push_video(&mut self, p: &Packet, alpha: Option<&[u8]>) -> Result<(), Fail> {
        match &mut self.sink {
            Sink::Mp4(w) => {
                let mut dts = p.dts.saturating_mul(self.step);
                if let Some(l) = self.last_dts
                    && dts <= l
                {
                    dts = l.saturating_add(1);
                }
                self.last_dts = Some(dts);
                w.push(
                    self.video,
                    &Packet {
                        data: p.data.clone(),
                        pts: p.pts.saturating_mul(self.step),
                        dts,
                        keyframe: p.keyframe,
                    },
                )?;
            }
            Sink::Mkv(w) if alpha.is_some() => w.push_alpha(self.video, p, alpha)?,
            Sink::Mkv(w) => w.push(self.video, p)?,
        }
        Ok(())
    }

    fn push_audio(&mut self, p: &Packet) -> Result<(), Fail> {
        let Some(a) = self.audio else {
            return Ok(());
        };
        match &mut self.sink {
            Sink::Mp4(w) => w.push(a, p)?,
            Sink::Mkv(w) => w.push(a, p)?,
        }
        Ok(())
    }

    fn finish(self) -> Result<(), Fail> {
        match self.sink {
            Sink::Mp4(w) => {
                w.finish_faststart()?;
            }
            Sink::Mkv(w) => {
                w.finish()?;
            }
        }
        Ok(())
    }
}

enum AudioTrackConfig {
    Mp4(mp4::TrackConfig),
    Mkv(mkv::TrackConfig),
}

struct AudioPlan {
    config: AudioTrackConfig,
    ticks: f64,
    work: AudioWork,
    shift: i64,
}

enum AudioWork {
    CopyMp4(Box<mp4::Reader>, usize),
    CopyMkv(Box<mkv::Reader>, usize, Option<u32>),
    Aac(
        media::AudioStream,
        Box<aac::Encoder>,
        Option<Box<media::Leveler>>,
    ),
    Opus(
        media::AudioStream,
        Box<opus::enc::Encoder>,
        Option<Box<media::Leveler>>,
    ),
}

pub fn mkv_family(path: &Path) -> bool {
    std::fs::File::open(path)
        .and_then(|mut f| {
            let mut head = [0u8; 4];
            std::io::Read::read_exact(&mut f, &mut head)?;
            Ok(head == [0x1a, 0x45, 0xdf, 0xa3])
        })
        .unwrap_or(false)
}

fn audio_plan(job: &Job, audio: &Audio) -> Result<AudioPlan, Fail> {
    let media = job.media;
    let from = window_span(job.window, job.media.fps).map_or(0.0, |(from, _)| from);
    if job.window.is_some() && matches!(audio, Audio::Copy { .. }) {
        return Err("a window of the source re-encodes its audio".into());
    }
    let sound = media
        .audio
        .as_ref()
        .ok_or_else(|| Fail::from("the source has no audio"))?;
    let mp4_out = matches!(job.container, Container::Mp4 | Container::Mov);
    match audio {
        Audio::Copy { .. } if !mkv_family(&media.path) => {
            let reader = mp4::Reader::open(&media.path)?;
            let track = &reader.tracks[sound.stream];
            let ticks = f64::from(track.timescale.max(1));
            let first = if track.samples.is_empty() {
                0
            } else {
                reader.packet(sound.stream, 0)?.pts
            };
            let shift = (-first).max(0);
            let config = if mp4_out {
                let mut cfg = mp4::TrackConfig::from_track(track)?;
                cfg.edits = Vec::new();
                cfg.media_start = Some(shift);
                AudioTrackConfig::Mp4(cfg)
            } else {
                let mut cfg = mkv::TrackConfig::from_mp4(track)?;
                cfg.codec_delay = u64::try_from(shift).unwrap_or(0) * 1_000_000_000
                    / u64::from(track.timescale.max(1));
                AudioTrackConfig::Mkv(cfg)
            };
            Ok(AudioPlan {
                config,
                ticks,
                work: AudioWork::CopyMp4(Box::new(reader), sound.stream),
                shift: if mp4_out { shift } else { 0 },
            })
        }
        Audio::Copy { codec } => {
            let reader = mkv::Reader::open(&media.path)?;
            let track = &reader.tracks[sound.stream];
            if mp4_out {
                let asc = track
                    .extradata()
                    .ok_or_else(|| Fail::from("the AAC track has no AudioSpecificConfig"))?;
                if codec != "aac" {
                    return Err(format!("{codec} audio can't be copied into this container").into());
                }
                let rate = sound.rate.max(1);
                let entry = mp4::SampleEntry::aac(asc, u32::from(sound.channels.max(1)), rate, 0);
                let delay = i64::try_from(
                    (u128::from(track.codec_delay) * u128::from(rate) + 500_000_000)
                        / 1_000_000_000,
                )
                .unwrap_or(0);
                let mut cfg = mp4::TrackConfig::new(entry, rate);
                cfg.media_start = Some(delay);
                Ok(AudioPlan {
                    config: AudioTrackConfig::Mp4(cfg),
                    ticks: f64::from(rate),
                    work: AudioWork::CopyMkv(Box::new(reader), sound.stream, Some(rate)),
                    shift: delay,
                })
            } else {
                let tb = track.time_base;
                let cfg = mkv::TrackConfig::from_track(track);
                Ok(AudioPlan {
                    config: AudioTrackConfig::Mkv(cfg),
                    ticks: f64::from(tb.den) / f64::from(tb.num.max(1)),
                    work: AudioWork::CopyMkv(Box::new(reader), sound.stream, None),
                    shift: 0,
                })
            }
        }
        Audio::Aac { kbps } => {
            let (source, track) = match job.audio_path {
                Some(path) => (path, 0),
                None => (media.path.as_path(), sound.index),
            };
            let stream =
                media::audio_stream(source, track, from, SAMPLE_RATE, 2, &Prefs::default())?;
            let enc = aac::Encoder::new(aac::EncoderConfig {
                rate: SAMPLE_RATE,
                channels: 2,
                bitrate: kbps * 1000,
            })?;
            let priming = i64::from(enc.priming());
            let config = if mp4_out {
                let entry = mp4::SampleEntry::aac(enc.extradata(), 2, SAMPLE_RATE, kbps * 1000);
                let mut cfg = mp4::TrackConfig::new(entry, SAMPLE_RATE);
                cfg.media_start = Some(priming);
                AudioTrackConfig::Mp4(cfg)
            } else {
                let mut cfg = mkv::TrackConfig::aac(enc.extradata(), SAMPLE_RATE, 2);
                cfg.codec_delay = (priming.max(0) as u64) * 1_000_000_000 / u64::from(SAMPLE_RATE);
                AudioTrackConfig::Mkv(cfg)
            };
            Ok(AudioPlan {
                config,
                ticks: f64::from(SAMPLE_RATE),
                work: AudioWork::Aac(stream, Box::new(enc), leveler(job)?),
                shift: if mp4_out { 0 } else { -priming },
            })
        }
        Audio::Opus { kbps } => {
            let (source, track) = match job.audio_path {
                Some(path) => (path, 0),
                None => (media.path.as_path(), sound.index),
            };
            let stream =
                media::audio_stream(source, track, from, SAMPLE_RATE, 2, &Prefs::default())?;
            let enc = opus::enc::Encoder::new(opus::enc::EncoderConfig::new(2, kbps * 1000))?;
            let cfg = mkv::TrackConfig::opus(enc.codec_private());
            let shift = -i64::from(enc.pre_skip());
            Ok(AudioPlan {
                config: AudioTrackConfig::Mkv(cfg),
                ticks: f64::from(SAMPLE_RATE),
                work: AudioWork::Opus(stream, Box::new(enc), leveler(job)?),
                shift,
            })
        }
    }
}

pub fn window_span(window: Option<(i64, i64)>, fps: (u32, u32)) -> Option<(f64, f64)> {
    let (first, end) = window?;
    let step = f64::from(fps.1) / f64::from(fps.0.max(1));
    Some((first as f64 * step, end as f64 * step))
}

fn clip(buf: &mut AudioBuffer, left: &mut Option<u64>) {
    if let Some(left) = left {
        let frames = (buf.frames() as u64).min(*left);
        buf.samples
            .truncate(frames as usize * usize::from(buf.channels.max(1)));
        *left -= frames;
    }
}

fn leveler(job: &Job) -> Result<Option<Box<media::Leveler>>, Fail> {
    Ok(match &job.level {
        Some(plan) => Some(Box::new(plan.leveler(SAMPLE_RATE, 2)?)),
        None => None,
    })
}

fn run_audio(
    work: AudioWork,
    shift: i64,
    mut left: Option<u64>,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Result<Packet, Fail>>,
) -> Result<(), Fail> {
    let send = |mut p: Packet| {
        p.pts += shift;
        p.dts += shift;
        tx.send(Ok(p)).map_err(|_| Fail::from("the muxer stopped"))
    };
    match work {
        AudioWork::CopyMp4(reader, track) => {
            for i in 0..reader.tracks[track].samples.len() {
                stopped(stop)?;
                send(reader.packet(track, i)?)?;
            }
        }
        AudioWork::CopyMkv(reader, track, rate) => {
            let t = &reader.tracks[track];
            for i in 0..t.samples.len() {
                stopped(stop)?;
                let mut p = reader.packet(track, i)?;
                if let Some(rate) = rate {
                    let at = (t.seconds(p.pts) * f64::from(rate)).round() as i64;
                    p.pts = at;
                    p.dts = at;
                }
                send(p)?;
            }
        }
        AudioWork::Aac(stream, mut enc, mut level) => {
            for buf in stream {
                if left == Some(0) {
                    break;
                }
                stopped(stop)?;
                let mut buf: AudioBuffer = buf?;
                clip(&mut buf, &mut left);
                if let Some(l) = level.as_mut() {
                    l.process(&mut buf)?;
                }
                for p in enc.encode(&buf)? {
                    send(p)?;
                }
            }
            if let Some(l) = level.as_mut() {
                let mut tail = AudioBuffer::new(SAMPLE_RATE, 2);
                l.flush(&mut tail)?;
                for p in enc.encode(&tail)? {
                    send(p)?;
                }
            }
            for p in enc.flush() {
                send(p)?;
            }
        }
        AudioWork::Opus(stream, mut enc, mut level) => {
            for buf in stream {
                if left == Some(0) {
                    break;
                }
                stopped(stop)?;
                let mut buf: AudioBuffer = buf?;
                clip(&mut buf, &mut left);
                if let Some(l) = level.as_mut() {
                    l.process(&mut buf)?;
                }
                for p in enc.encode(&buf)? {
                    send(p)?;
                }
            }
            if let Some(l) = level.as_mut() {
                let mut tail = AudioBuffer::new(SAMPLE_RATE, 2);
                l.flush(&mut tail)?;
                for p in enc.encode(&tail)? {
                    send(p)?;
                }
            }
            for p in enc.flush()? {
                send(p)?;
            }
        }
    }
    Ok(())
}

enum VideoTrack {
    Encoded(Codec, Vec<u8>),
    Mp4(mp4::TrackConfig, TimeBase),
    Mkv(mkv::TrackConfig, TimeBase),
}

fn open_mux(job: &Job, track: VideoTrack, audio: Option<AudioTrackConfig>) -> Result<Mux, Fail> {
    let (w, h) = job.size;
    let (fw, fh) = (
        u16::try_from(w).map_err(|_| Fail::from("the picture is too wide for MP4"))?,
        u16::try_from(h).map_err(|_| Fail::from("the picture is too tall for MP4"))?,
    );
    match job.container {
        Container::Mp4 | Container::Mov => {
            let brand = if job.container == Container::Mov {
                mp4::Brand::Mov
            } else {
                mp4::Brand::Mp4
            };
            let mut writer = mp4::Writer::create_with(
                job.partial,
                mp4::Options {
                    brand,
                    ..Default::default()
                },
            )?;
            writer.set_movie_timescale(SAMPLE_RATE);
            let (cfg, step, video_tb) = match track {
                VideoTrack::Encoded(codec, x) => {
                    let entry = if codec == Codec::Hevc {
                        mp4::SampleEntry::hevc(mp4::HevcConfig::parse(&x)?, fw, fh)
                    } else {
                        mp4::SampleEntry::h264(mp4::AvcConfig::parse(&x)?, fw, fh)
                    };
                    let timescale = job
                        .fps
                        .0
                        .checked_mul(64)
                        .ok_or_else(|| Fail::from("the frame rate is out of range"))?;
                    (
                        mp4::TrackConfig::new(entry, timescale),
                        i64::from(job.fps.1) * 64,
                        TimeBase::new(job.fps.1, job.fps.0),
                    )
                }
                VideoTrack::Mp4(cfg, tb) => (cfg, 1, tb),
                VideoTrack::Mkv(..) => {
                    return Err("a Matroska video track can't be copied into MP4".into());
                }
            };
            let video = writer.add_track(cfg)?;
            let audio = match audio {
                Some(AudioTrackConfig::Mp4(cfg)) => Some(writer.add_track(cfg)?),
                _ => None,
            };
            Ok(Mux {
                sink: Sink::Mp4(Box::new(writer)),
                video,
                audio,
                step,
                last_dts: None,
                video_tb,
            })
        }
        _ => {
            let options = if job.container == Container::Webm {
                mkv::Options::webm()
            } else {
                mkv::Options::default()
            };
            let mut writer = mkv::Writer::create_with(job.partial, options)?;
            let encoded_tb = TimeBase::new(job.fps.1, job.fps.0);
            let frame_ns = frame_ns(job.fps);
            let (cfg, tb) = match track {
                VideoTrack::Encoded(Codec::Vp9, _) => {
                    let mut cfg = mkv::TrackConfig::vp9(w, h, encoded_tb);
                    cfg.alpha = job.alpha;
                    cfg.default_duration = Some(frame_ns);
                    (cfg, encoded_tb)
                }
                VideoTrack::Encoded(codec, x) => {
                    let mut cfg = if codec == Codec::Hevc {
                        mkv::TrackConfig::hevc(x, w, h, encoded_tb)
                    } else {
                        mkv::TrackConfig::h264(x, w, h, encoded_tb)
                    };
                    cfg.default_duration = Some(frame_ns);
                    (cfg, encoded_tb)
                }
                VideoTrack::Mkv(cfg, tb) => (cfg, tb),
                VideoTrack::Mp4(..) => return Err("an MP4 track config for Matroska".into()),
            };
            let video = writer.add_track(cfg)?;
            let audio = match audio {
                Some(AudioTrackConfig::Mkv(cfg)) => Some(writer.add_track(cfg)?),
                _ => None,
            };
            Ok(Mux {
                sink: Sink::Mkv(Box::new(writer)),
                video,
                audio,
                step: 1,
                last_dts: None,
                video_tb: tb,
            })
        }
    }
}

struct Merge {
    rx: Option<Receiver<Result<Packet, Fail>>>,
    pending: Option<Packet>,
    ticks: f64,
}

impl Merge {
    fn upto(&mut self, mux: &mut Mux, seconds: Option<f64>) -> Result<(), Fail> {
        loop {
            if self.pending.is_none() {
                let Some(rx) = &self.rx else {
                    return Ok(());
                };
                match rx.recv() {
                    Ok(p) => self.pending = Some(p?),
                    Err(_) => {
                        self.rx = None;
                        return Ok(());
                    }
                }
            }
            let Some(p) = self.pending.take() else {
                return Ok(());
            };
            let at = p.pts as f64 / self.ticks;
            if seconds.is_some_and(|s| at > s) {
                self.pending = Some(p);
                return Ok(());
            }
            mux.push_audio(&p)?;
        }
    }
}

fn produce(
    job: &Job,
    want: Want,
    direct: bool,
    tx: SyncSender<Result<Pic, Fail>>,
) -> Result<Vec<String>, Fail> {
    let made = match &job.media.kind {
        Kind::File if direct => produce_gpu(job, &tx),
        Kind::File if job.media.alpha => produce_alpha(job, want, &tx),
        Kind::File => produce_file(job, want == Want::Rgba, &tx),
        Kind::Frames(files) => produce_frames(job, files, want, &tx),
        Kind::Gif => produce_gif(job, want, &tx),
    };
    if let Err(e) = &made {
        let _ = tx.send(Err(e.to_string().into()));
    }
    made
}

fn palette_pass(job: &Job, want: Want) -> Result<gif::Palette, Fail> {
    let (tx, rx) = mpsc::sync_channel::<Result<Pic, Fail>>(6);
    std::thread::scope(|s| {
        let producer = s.spawn(move || produce(job, want, false, tx));
        let mut histogram = gif::Histogram::new();
        let mut n = 0u64;
        let looked = (|| -> Result<(), Fail> {
            while let Some(pic) = next_pic(&rx, job.stop)? {
                if let Pic::Rgba(img) = pic {
                    histogram.add(&img);
                }
                n += 1;
                job.progress.frame(n);
            }
            Ok(())
        })();
        if looked.is_err() {
            job.stop.store(true, Ordering::Relaxed);
        }
        drop(rx);
        let produced = producer
            .join()
            .unwrap_or_else(|_| Err("the decoder failed".into()));
        looked?;
        produced?;
        Ok(histogram.palette(255))
    })
}

pub fn run(job: &Job) -> Result<Done, Fail> {
    if job.bar.is_some() && job.frames.is_none() {
        return Err("--progress needs the video's length, which this source doesn't give".into());
    }
    if job.window.is_some() && job.media.kind != Kind::File {
        return Err("the decode pipeline windows only a video file".into());
    }
    if job.window.is_some() && matches!(job.encoder, Encoder::Copy { .. }) {
        return Err("a window of the source re-encodes its video".into());
    }
    let animated = job.container.animated();
    let direct = job.window.is_none() && gpu_direct(job.media, job.encoder, job.fps);
    let want = if animated {
        Want::Rgba
    } else if job.alpha {
        Want::YuvAlpha
    } else {
        Want::Yuv
    };
    let (tx, rx) = mpsc::sync_channel::<Result<Pic, Fail>>(6);
    let mut notes = Vec::new();
    let mut audio_plan = match &job.audio {
        Some(a) if !animated => Some(audio_plan(job, a)?),
        _ => None,
    };
    let (atx, arx) = mpsc::channel::<Result<Packet, Fail>>();
    let audio_ticks = audio_plan.as_ref().map_or(1.0, |a| a.ticks);
    let audio_config = audio_plan.as_mut().map(|a| {
        std::mem::replace(
            &mut a.config,
            AudioTrackConfig::Mkv(mkv::TrackConfig::opus(Vec::new())),
        )
    });
    let audio_work = audio_plan.map(|a| (a.work, a.shift));
    let left = window_span(job.window, job.media.fps)
        .map(|(from, to)| ((to - from).max(0.0) * f64::from(SAMPLE_RATE)).round() as u64);
    let gif = matches!(job.encoder, Encoder::Gif { .. });
    let steps = if gif { 3 } else { 2 };
    let palette = if gif {
        job.progress.step("palette", 1, steps, job.frames);
        Some(palette_pass(job, want)?)
    } else {
        None
    };
    job.progress.step("encode", steps - 1, steps, job.frames);
    std::thread::scope(|s| -> Result<Done, Fail> {
        let copy = matches!(job.encoder, Encoder::Copy { .. });
        let producer = s.spawn(move || {
            if copy {
                return Ok(Vec::new());
            }
            produce(job, want, direct, tx)
        });
        let has_audio = audio_work.is_some();
        let audio = s.spawn(move || -> Result<(), Fail> {
            match audio_work {
                Some((w, shift)) => {
                    let r = run_audio(w, shift, left, job.stop, &atx);
                    if let Err(e) = &r {
                        let _ = atx.send(Err(e.to_string().into()));
                    }
                    r
                }
                None => Ok(()),
            }
        });
        let merge = Merge {
            rx: has_audio.then_some(arx),
            pending: None,
            ticks: audio_ticks,
        };
        let consumed = if copy {
            consume_copy(job, audio_config, merge)
        } else if animated {
            consume_animation(job, &rx, palette)
        } else {
            consume_video(job, &rx, audio_config, merge, &mut notes)
        };
        if consumed.is_err() {
            job.stop.store(true, Ordering::Relaxed);
        }
        drop(rx);
        let produced = producer
            .join()
            .unwrap_or_else(|_| Err("the decoder failed".into()));
        let sounded = audio
            .join()
            .unwrap_or_else(|_| Err("the audio failed".into()));
        let (device, _) = consumed?;
        produced?;
        sounded?;
        Ok(Done { device, notes })
    })
}

fn consume_copy(
    job: &Job,
    audio: Option<AudioTrackConfig>,
    mut merge: Merge,
) -> Result<(String, u64), Fail> {
    let path = &job.media.path;
    let mp4_out = matches!(job.container, Container::Mp4 | Container::Mov);
    let mut n = 0u64;
    let mut pump = |mux: &mut Mux,
                    count: usize,
                    read: &dyn Fn(usize) -> Result<Packet, Fail>|
     -> Result<(), Fail> {
        for i in 0..count {
            stopped(job.stop)?;
            let p = read(i)?;
            let at = mux.video_tb.seconds(p.dts.max(0));
            merge.upto(mux, Some(at))?;
            mux.push_video(&p, None)?;
            n += 1;
            job.progress.frame(n);
        }
        merge.upto(mux, None)
    };
    if mkv_family(path) {
        let reader = mkv::Reader::open(path)?;
        let t = reader
            .video()
            .ok_or_else(|| Fail::from("the source has no video track"))?;
        let track = &reader.tracks[t];
        if mp4_out {
            return Err("a Matroska video track can't be copied into MP4".into());
        }
        let cfg = mkv::TrackConfig::from_track(track);
        let mut mux = open_mux(job, VideoTrack::Mkv(cfg, track.time_base), audio)?;
        pump(&mut mux, track.samples.len(), &|i| Ok(reader.packet(t, i)?))?;
        job.progress.step("mux", 2, 2, None);
        mux.finish()?;
    } else {
        let reader = mp4::Reader::open(path)?;
        let t = reader
            .video()
            .ok_or_else(|| Fail::from("the source has no video track"))?;
        let track = &reader.tracks[t];
        let tb = TimeBase::new(1, track.timescale.max(1));
        let video = if mp4_out {
            let mut cfg = mp4::TrackConfig::from_track(track)?;
            cfg.edits = Vec::new();
            VideoTrack::Mp4(cfg, tb)
        } else {
            VideoTrack::Mkv(mkv::TrackConfig::from_mp4(track)?, tb)
        };
        let mut mux = open_mux(job, video, audio)?;
        pump(&mut mux, track.samples.len(), &|i| Ok(reader.packet(t, i)?))?;
        job.progress.step("mux", 2, 2, None);
        mux.finish()?;
    }
    if n == 0 {
        return Err("the source gave no frames".into());
    }
    Ok(("CPU".into(), n))
}

fn next_pic(rx: &Receiver<Result<Pic, Fail>>, stop: &AtomicBool) -> Result<Option<Pic>, Fail> {
    stopped(stop)?;
    match rx.recv() {
        Ok(p) => p.map(Some),
        Err(_) => Ok(None),
    }
}

fn consume_video(
    job: &Job,
    rx: &Receiver<Result<Pic, Fail>>,
    audio: Option<AudioTrackConfig>,
    mut merge: Merge,
    notes: &mut Vec<String>,
) -> Result<(String, u64), Fail> {
    let (mut enc, device) = video_encoder(job, notes)?;
    let mut audio = audio;
    let mut mux: Option<Mux> = None;
    let mut waiting: Coded = Vec::new();
    let mut n = 0u64;
    let time_base = TimeBase::new(job.fps.1, job.fps.0);
    let mut feed = |enc: &VEnc,
                    mux: &mut Option<Mux>,
                    packets: Coded,
                    merge: &mut Merge|
     -> Result<(), Fail> {
        waiting.extend(packets);
        if mux.is_none() {
            let Some(x) = enc.extradata() else {
                return Ok(());
            };
            *mux = Some(open_mux(
                job,
                VideoTrack::Encoded(enc.codec(), x),
                audio.take(),
            )?);
        }
        if let Some(m) = mux.as_mut() {
            for (p, a) in waiting.drain(..) {
                let at = m.video_tb.seconds(p.dts.max(0));
                merge.upto(m, Some(at))?;
                m.push_video(&p, a.as_deref())?;
            }
        }
        Ok(())
    };
    let total = job.frames.unwrap_or(0);
    let mut over = true;
    while let Some(pic) = next_pic(rx, job.stop)? {
        let pts = i64::try_from(n).unwrap_or(i64::MAX);
        let pic = match (pic, &mut enc) {
            (Pic::Gpu(mut g), VEnc::Gpu(e, _)) if g.on_gpu() && (over || job.bar.is_none()) => {
                g.retime(pts, time_base);
                let done = match &job.bar {
                    None => Some(e.encode_gpu(&g)?),
                    Some(bar) if e.composes() => {
                        let (w, h) = g.size();
                        let layer = std::sync::Arc::new(bar.layer(w, h, bar_fraction(n, total)));
                        match e.encode_gpu_over(&g, &layer) {
                            Ok(p) => Some(p),
                            Err(err) => {
                                notes.push(format!(
                                    "the GPU couldn't draw the progress bar ({err}); it is drawn on the CPU"
                                ));
                                None
                            }
                        }
                    }
                    Some(_) => None,
                };
                if let Some(packets) = done {
                    let packets = plain(packets);
                    feed(&enc, &mut mux, packets, &mut merge)?;
                    n += 1;
                    job.progress.frame(n);
                    continue;
                }
                over = false;
                Pic::Yuv(g.download()?)
            }
            (Pic::Gpu(g), _) => Pic::Yuv(g.download()?),
            (pic, _) => pic,
        };
        let (mut frame, alpha) = match pic {
            Pic::Gpu(_) => return Err("a GPU picture the encoder can't take".into()),
            Pic::Yuv(f) => (f, None),
            Pic::YuvAlpha(f, a) => (f, Some(a)),
            Pic::Rgba(_) => {
                return Err("a picture in the wrong form for the video encoder".into());
            }
        };
        frame.pts = pts;
        frame.time_base = time_base;
        if let Some(bar) = &job.bar {
            bar.draw(&mut frame, ColorSpec::BT709, n, total)?;
        }
        let packets = enc.encode(&frame, alpha.as_ref())?;
        feed(&enc, &mut mux, packets, &mut merge)?;
        n += 1;
        job.progress.frame(n);
    }
    stopped(job.stop)?;
    if n == 0 {
        return Err("the source gave no frames".into());
    }
    let packets = enc.flush()?;
    feed(&enc, &mut mux, packets, &mut merge)?;
    let mut mux = mux.ok_or_else(|| Fail::from("the encoder gave no parameter sets"))?;
    merge.upto(&mut mux, None)?;
    job.progress.step("mux", 2, 2, None);
    mux.finish()?;
    Ok((device, n))
}

fn consume_animation(
    job: &Job,
    rx: &Receiver<Result<Pic, Fail>>,
    palette: Option<gif::Palette>,
) -> Result<(String, u64), Fail> {
    let (w, h) = job.size;
    let fps = (f64::from(job.fps.0), f64::from(job.fps.1.max(1)));
    let at = |n: u64, unit: f64| (n as f64 * unit * fps.1 / fps.0).round() as u64;
    let mut n = 0u64;
    match job.encoder {
        Encoder::Gif { tolerance } => {
            let opts = gif::EncodeOptions {
                tolerance: *tolerance,
                ..gif::EncodeOptions::default()
            };
            let mut enc = match palette {
                Some(p) => gif::Encoder::with_palette(w, h, opts, p)?,
                None => gif::Encoder::new(w, h, opts)?,
            };
            while let Some(pic) = next_pic(rx, job.stop)? {
                let Pic::Rgba(img) = pic else {
                    return Err("a picture in the wrong form for the GIF encoder".into());
                };
                enc.push(img, gif::delay_cs(n, job.fps.0, job.fps.1))?;
                n += 1;
                job.progress.frame(n);
            }
            stopped(job.stop)?;
            if n == 0 {
                return Err("the source gave no frames".into());
            }
            job.progress.step("mux", 3, 3, None);
            write_all(job.partial, &enc.finish())?;
        }
        Encoder::Webp { quality, effort } => {
            let options = webp::Options {
                quality: f32::from(*quality),
                effort: *effort,
                ..webp::Options::default()
            };
            let mut enc = webp::AnimEncoder::new(w, h, options, 0)?;
            while let Some(pic) = next_pic(rx, job.stop)? {
                let Pic::Rgba(img) = pic else {
                    return Err("a picture in the wrong form for the WebP encoder".into());
                };
                let duration = (at(n + 1, 1000.0) - at(n, 1000.0)).max(1);
                enc.add(&img, u32::try_from(duration).unwrap_or(u32::MAX))?;
                n += 1;
                job.progress.frame(n);
            }
            stopped(job.stop)?;
            if n == 0 {
                return Err("the source gave no frames".into());
            }
            job.progress.step("mux", 2, 2, None);
            write_all(job.partial, &enc.finish()?)?;
        }
        _ => return Err("this encoder writes no animation".into()),
    }
    Ok(("CPU".into(), n))
}

fn write_all(path: &Path, data: &[u8]) -> Result<(), Fail> {
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn frame_ns((num, den): (u32, u32)) -> u64 {
    let num = u64::from(num.max(1));
    ((u64::from(den) * 1_000_000_000 + num / 2) / num).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_duration_rounds_to_the_nearest_nanosecond() {
        assert_eq!(frame_ns((30000, 1001)), 33_366_667);
        assert_eq!(frame_ns((24000, 1001)), 41_708_333);
        assert_eq!(frame_ns((60000, 1001)), 16_683_333);
        assert_eq!(frame_ns((24, 1)), 41_666_667);
        assert_eq!(frame_ns((25, 1)), 40_000_000);
        assert_eq!(frame_ns((0, 1)), 1_000_000_000);
        assert_eq!(frame_ns((1, 0)), 1);
    }

    #[test]
    fn a_tie_between_two_slots_goes_to_the_later_one_whatever_the_origin() {
        for origin in [0.0, 2.0, 7.0 / 3.0, 1234.5] {
            let mut retime = Retime {
                fps: (12, 1),
                origin: None,
                next: 0,
            };
            assert_eq!(retime.slot(origin), 0);
            for n in 1..48 {
                let at = origin + f64::from(n) / 24.0;
                assert_eq!(retime.slot(at), i64::from(n + 1) / 2, "{origin} + {n}/24");
            }
        }
    }

    #[test]
    fn a_window_maps_its_frames_to_seconds() {
        assert_eq!(window_span(None, (24, 1)), None);
        assert_eq!(window_span(Some((48, 84)), (24, 1)), Some((2.0, 3.5)));
        let (from, to) = window_span(Some((30, 60)), (30_000, 1001)).unwrap();
        assert!((from - 1.001).abs() < 1e-9 && (to - 2.002).abs() < 1e-9);
    }

    #[test]
    fn the_audio_of_a_window_stops_at_its_length() {
        let buffer = |frames: usize| AudioBuffer {
            samples: vec![0.5; frames * 2],
            rate: SAMPLE_RATE,
            channels: 2,
        };
        let mut left = Some(1500);
        let mut kept = 0;
        for _ in 0..3 {
            let mut buf = buffer(1024);
            clip(&mut buf, &mut left);
            assert_eq!(buf.samples.len(), buf.frames() * 2);
            kept += buf.frames();
        }
        assert_eq!(kept, 1500);
        assert_eq!(left, Some(0));
        let mut whole = None;
        let mut buf = buffer(1024);
        clip(&mut buf, &mut whole);
        assert_eq!(buf.frames(), 1024);
        assert_eq!(whole, None);
    }
}
