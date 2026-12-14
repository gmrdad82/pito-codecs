use std::error::Error;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{ArgGroup, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use pito_codecs::gpu::{self, Backend, HwDecoder, HwEncoder};
use pito_codecs::media::{
    self, Caps, Choice, Codec, Fallback, Packet, Prefs, Route, TimeBase, VideoFrame as Picture,
    pick_decode, pick_encode, probe,
};
use pito_codecs::mp4::{
    AvcConfig, CodecConfig, HevcConfig, Reader, SampleEntry, Track, TrackConfig, Writer,
};
use pito_codecs::{h264, hevc};

type Fail = Box<dyn Error + Send + Sync>;

#[path = "pcod/audiocopy.rs"]
mod audiocopy;
#[path = "pcod/bar.rs"]
mod bar;
#[path = "pcod/compare.rs"]
mod compare;
#[path = "pcod/filmstrip.rs"]
mod filmstrip;
#[path = "pcod/frames.rs"]
mod frames;
#[path = "pcod/json.rs"]
mod json;
#[path = "pcod/manifest.rs"]
mod manifest;
#[path = "pcod/picture.rs"]
mod picture;
#[path = "pcod/probe_json.rs"]
mod probe_json;
#[path = "pcod/progress.rs"]
mod progress;
#[path = "pcod/quality.rs"]
mod quality;
#[path = "pcod/sha256.rs"]
mod sha256;
#[path = "pcod/stills.rs"]
mod stills;

#[path = "pcod/args.rs"]
mod args;
#[path = "pcod/convert.rs"]
mod convert;
#[path = "pcod/declick.rs"]
mod declick;
#[path = "pcod/extract.rs"]
mod extract;
#[path = "pcod/pipeline.rs"]
mod pipeline;
#[path = "pcod/plan.rs"]
mod plan;
#[path = "pcod/profile.rs"]
mod profile;
#[path = "pcod/raw.rs"]
mod raw;
#[path = "pcod/signals.rs"]
mod signals;
#[path = "pcod/size.rs"]
mod size;
#[path = "pcod/skill.rs"]
mod skill;
#[path = "pcod/source.rs"]
mod source;
#[path = "pcod/spectrum.rs"]
mod spectrum;
#[path = "pcod/summary.rs"]
mod summary;
#[path = "pcod/synth.rs"]
mod synth;
#[path = "pcod/tracks.rs"]
mod tracks;

#[derive(Parser)]
#[command(
    name = "pcod",
    version,
    about = "Convert, probe, decode and encode with pito-codecs",
    args_conflicts_with_subcommands = true,
    override_usage = args::USAGE,
    after_help = args::help()
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(
        value_name = "INPUT",
        help = "A video file, a folder of PNG frames, or a PNG, JPEG or WebP still for a .webp or .png"
    )]
    input: Option<PathBuf>,
    #[arg(
        value_name = "OUTPUT",
        help = "The file to write: mp4, mov, mkv, webm, gif, webp, wav or opus for the audio alone, or s16 (or - for stdout) for raw PCM"
    )]
    output: Option<PathBuf>,
    #[command(flatten)]
    convert: args::ConvertArgs,
}

#[derive(Subcommand)]
enum SkillAction {
    #[command(
        about = "Write the skill as files into each agent's skill folder, replacing an old link"
    )]
    Install,
    #[command(about = "Say whether the skill is installed and matches this version")]
    Status,
    #[command(about = "Remove the skill from each agent's skill folder")]
    Uninstall,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Convert a video or a folder of PNG frames (the default command)")]
    Convert {
        #[arg(value_name = "INPUT")]
        input: PathBuf,
        #[arg(value_name = "OUTPUT")]
        output: PathBuf,
        #[command(flatten)]
        convert: args::ConvertArgs,
    },
    #[command(about = "Join clips in order into one file")]
    Join {
        #[arg(value_name = "INPUTS", num_args = 2.., required = true)]
        inputs: Vec<PathBuf>,
        #[arg(value_name = "OUTPUT")]
        output: PathBuf,
        #[command(flatten)]
        convert: args::ConvertArgs,
    },
    #[command(about = "List the profiles and what each one does")]
    Profiles,
    #[command(
        about = "Install, check or remove pcod's agent skill in Claude Code, Codex, Pi and other agents"
    )]
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    #[command(about = "Show what is in a video, audio or image file (PNG, JPEG, WebP, GIF)")]
    Probe {
        file: PathBuf,
        #[arg(long, help = "Print what pcod reads as JSON")]
        json: bool,
    },
    #[command(
        about = "Measure an audio track's loudness (EBU R128, ITU-R BS.1770-4)",
        long_about = "Measure an audio track's loudness (EBU R128, ITU-R BS.1770-4)\n\nReads the track at its own rate and channels and reports the integrated loudness (gated), the loudness range, the true peak (4x oversampled below 88.2 kHz), the sample peak and the short-term (3 s) and momentary (400 ms) maxima. --json also gives max_volume, the sample peak in dBFS rounded to 0.1 dB and held between -91.0 (silence) and 0.0 as ffmpeg's volumedetect reports it, and the duration in seconds, the whole file's length as ffprobe's format duration gives it. Five- and six-channel tracks weigh the surrounds by 1.41 and leave out the LFE (the fourth channel). The file is a video or an audio file: MP4, MOV, M4A, MKV, MKA, WebM, WAV or MP3."
    )]
    Loudness {
        #[arg(help = "A video or audio file")]
        file: PathBuf,
        #[arg(long, default_value_t = 0, help = "The audio track, counted from 0")]
        track: usize,
        #[arg(long, help = "Print the measurements as JSON")]
        json: bool,
    },
    #[command(
        about = "Measure how far two videos or frame folders drift",
        long_about = "Measure how far two videos or frame folders drift\n\nEach side is a video (MP4, MOV, MKV or WebM) or a folder of PNG frames in name order (--fps gives a folder's rate), compared frame by frame in step on the CPU: the first frame of one against the first of the other. Both sides need one picture size (a mismatch is refused in one line naming both sizes); when the frame counts differ, the output says so and the shorter run is compared. It prints the frames compared, how many are identical, the PSNR over all frames (of their mean squared error over R, G and B; the worst frame's PSNR with its time; identical when nothing differs), the mean and the largest absolute difference per channel on 0-255, and the share of pixels where any channel differs by more than --tolerance (2 by default). --worst N lists the N worst differing frames with their times; --diff DIR writes diff-<frame>.png for each, the difference amplified 16 times and black where the frames are equal (it needs --worst). --from and --to window both sides. --json prints it all as one object. Audio is not compared. Exit 0 when compared, whatever the numbers, 1 refused, 2 a wrong command line."
    )]
    Compare {
        #[arg(help = "The first video or folder of PNG frames")]
        a: PathBuf,
        #[arg(help = "The second video or folder of PNG frames")]
        b: PathBuf,
        #[arg(long, value_parser = args::rate_of, help = "The rate of a folder of PNG frames (30 by default): an integer, a ratio such as 24000/1001, or a decimal")]
        fps: Option<(u32, u32)>,
        #[arg(long, value_parser = time_of, help = "Start both sides at this time (seconds, m:ss or h:mm:ss)")]
        from: Option<f64>,
        #[arg(long, value_parser = time_of, help = "End both sides before this time")]
        to: Option<f64>,
        #[arg(
            long,
            default_value_t = 2,
            help = "A pixel differs when a channel is off by more than this, 0 to 255"
        )]
        tolerance: u8,
        #[arg(
            long,
            default_value_t = 0,
            help = "List this many of the worst differing frames with their times"
        )]
        worst: usize,
        #[arg(
            long,
            requires = "worst",
            help = "A folder to write a diff PNG of each listed worst frame into, amplified and black where equal"
        )]
        diff: Option<PathBuf>,
        #[arg(long, help = "Print the comparison as JSON")]
        json: bool,
    },
    #[command(
        about = "Write a test video: colour bars, a frame counter, a moving box and tones",
        long_about = "Write a test video: colour bars, a frame counter, a moving box and tones\n\nThe top two thirds hold seven 75% colour bars with a box moving across them; the bottom third holds the frame number in white digits and, above them, as 24 bits (most significant first, white for 1), so every frame differs and is identified by its pixels. Each --audio entry is one stereo track: sine:<hz> plays a sine at -18 dBFS (an amplitude of 1/8), silence plays nothing. The extension picks the container and its codecs: mp4, mov and mkv carry H.264 and AAC, webm VP9 and Opus. The encode runs on the CPU at a fixed quality with fixed threads and a keyframe every 2 seconds (pcod's conversions use 10), so the same command on the same build and machine writes the same bytes and every part seeks fast. Each audio track ends with the video. --rate applies only when there is audio. An existing output is refused unless --force is given."
    )]
    Synth {
        #[arg(help = "The video to write: mp4, mov, mkv or webm")]
        output: PathBuf,
        #[arg(long, value_parser = synth::size_of, help = "The picture size, WxH, both even, from 128x96 to 8192x8192; H.264 (mp4, mov, mkv) up to level 6.2, 139264 macroblocks a frame (8192x4352) and 16711680 a second")]
        size: (u32, u32),
        #[arg(long, value_parser = args::rate_of, help = "Frame rate: an integer, a ratio such as 30000/1001, or a decimal, up to 240")]
        fps: (u32, u32),
        #[arg(long, value_parser = time_of, help = "The length: seconds, m:ss or h:mm:ss")]
        duration: f64,
        #[arg(
            long,
            value_delimiter = ',',
            help = "Audio tracks, comma separated: sine:<hz> or silence, one track each [default: none]"
        )]
        audio: Vec<String>,
        #[arg(
            long,
            default_value_t = 48_000,
            help = "The audio sample rate in Hz (AAC: one of its standard rates, 7350 to 96000; WebM: 48000 only)"
        )]
        rate: u32,
        #[arg(long, help = "Replace an existing output")]
        force: bool,
    },
    #[command(
        about = "Draw an audio track's spectrogram as a PNG",
        long_about = "Draw an audio track's spectrogram as a PNG\n\nThe track is mixed to one channel and read at its own rate. Each pixel column averages the power of the Hann windows inside it (2048 samples at 44.1 and 48 kHz, half overlapped); each pixel row is the loudest frequency bin in its band. Brightness is the level in dB against a full-scale sine, from 0 dB down to --floor-db, and the frequency axis is linear from 0 Hz to --max-hz. The legend gives the time axis, the frequency axis and the dB scale. The file is a video or an audio file: MP4, MOV, M4A, MKV, MKA, WebM, WAV, MP3 or Ogg Opus. An existing PNG is refused unless --force is given. Rows above the track's Nyquist frequency (half its sample rate) carry no data and are left in the background colour. --json prints the size, the length and the decode, draw and PNG times."
    )]
    Spectrum {
        #[arg(help = "A video or audio file")]
        file: PathBuf,
        #[arg(help = "The PNG to write")]
        output: PathBuf,
        #[arg(
            long,
            default_value_t = 12_000,
            value_parser = clap::value_parser!(u32).range(100..=96_000),
            help = "The top of the frequency axis in Hz"
        )]
        max_hz: u32,
        #[arg(
            long,
            default_value_t = 1200,
            value_parser = clap::value_parser!(u32).range(320..=16_384),
            help = "The PNG's width in pixels"
        )]
        width: u32,
        #[arg(
            long,
            default_value_t = 360,
            value_parser = clap::value_parser!(u32).range(160..=16_384),
            help = "The PNG's height in pixels"
        )]
        height: u32,
        #[arg(
            long,
            default_value_t = -90,
            allow_hyphen_values = true,
            value_parser = clap::value_parser!(i32).range(-200..=-6),
            help = "The bottom of the dB scale, -200 to -6"
        )]
        floor_db: i32,
        #[arg(long, default_value_t = 0, help = "The audio track, counted from 0")]
        track: usize,
        #[arg(long, help = "Replace an existing output")]
        force: bool,
        #[arg(long, help = "Print the size, length and timings as JSON")]
        json: bool,
    },
    #[command(about = "Decode the whole video track and report the speed")]
    Decode {
        file: PathBuf,
        #[arg(long, value_enum, default_value = "gpu")]
        route: Where,
        #[arg(long)]
        threads: Option<usize>,
    },
    #[command(about = "Decode, encode and mux an MP4, copying the audio")]
    Encode {
        input: PathBuf,
        output: PathBuf,
        #[arg(
            long,
            value_enum,
            default_value = "hevc",
            help = "The video codec: hevc (H.265, the default; H.264 without a GPU HEVC encoder) or h264"
        )]
        codec: Kind,
        #[arg(long, value_enum, default_value = "gpu")]
        route: Where,
        #[arg(
            long,
            conflicts_with = "crf",
            value_parser = clap::value_parser!(u8).range(0..=51),
            help = "The exact QP of every frame, 0 to 51 [default: 18]"
        )]
        qp: Option<u8>,
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(0..=51),
            help = "A constant rate factor, 0 to 51, instead of the exact QP"
        )]
        crf: Option<u8>,
        #[arg(long)]
        threads: Option<usize>,
    },
    #[command(
        about = "Encode a folder of PNG frames and an optional WAV into an MP4",
        long_about = "Encode a folder of PNG frames and an optional WAV into an MP4\n\nThe frames are the folder's .png files in name order (000000.png, 000001.png, ...), all of one even size. The video is 8-bit 4:2:0 BT.709, the audio AAC at 48 kHz stereo, and the file is written with its index first (faststart). The audio is cut or padded with silence to the length of the video; without --audio the MP4 carries a silent stereo track. --audio-copy FILE takes the first audio track of an MP4, MOV or MKV instead and muxes its AAC packets as they are, no decode or re-encode, so its loudness and true peak stay bit for bit; it is cut to the video's length, and a shorter track simply ends. It refuses --audio, --loudness and a codec .mp4 can't carry. An existing output is refused unless --force is given; pcod writes a hidden partial file beside the output and renames it into place at the end."
    )]
    Frames {
        #[arg(help = "The folder of PNG frames")]
        dir: PathBuf,
        #[arg(help = "The MP4 to write")]
        output: PathBuf,
        #[arg(long, value_parser = args::rate_of, help = "Frame rate: an integer, a ratio such as 24000/1001, or a decimal (23.976, 29.97, 47.952 and 59.94 are 24000/1001, 30000/1001, 48000/1001 and 60000/1001)")]
        fps: (u32, u32),
        #[arg(long, help = "A PCM WAV to encode as the audio track")]
        audio: Option<PathBuf>,
        #[arg(
            long,
            conflicts_with_all = ["audio", "loudness"],
            help = "Copy the first audio track of this MP4, MOV or MKV as it is, with no re-encode: its AAC packets and timing, cut to the video's length (a shorter track just ends); refuses --audio, --loudness and a codec .mp4 can't carry"
        )]
        audio_copy: Option<PathBuf>,
        #[arg(long = "progress", value_name = "SPEC", value_parser = bar::parse, help = "Draw a progress bar over the video: bar or contour, then ,key=value settings (see pcod --help)")]
        bar: Option<pito_codecs::filter::ProgressBar>,
        #[arg(
            long,
            allow_hyphen_values = true,
            requires = "audio",
            value_parser = args::loudness_of,
            help = "Level the audio to LUFS (-70 to -5) or youtube, measured on the encoded AAC"
        )]
        loudness: Option<plan::Loudness>,
        #[arg(
            long,
            allow_hyphen_values = true,
            requires = "loudness",
            help = "The true-peak ceiling the encoded AAC keeps, in dBTP [default: -1]"
        )]
        true_peak: Option<f64>,
        #[arg(
            long,
            requires = "loudness",
            help = "Keep the dynamics: gain to the target, then only a true-peak limiter at the ceiling (may land under the target)"
        )]
        linear: bool,
        #[arg(
            long,
            value_parser = clap::value_parser!(u32).range(32..=512),
            help = "The AAC bitrate in kbps, 32 to 512 [default: 192, or 320 with --loudness]"
        )]
        audio_bitrate: Option<u32>,
        #[arg(
            long,
            value_enum,
            default_value = "hevc",
            help = "The video codec: hevc (H.265, the default; H.264 without a GPU HEVC encoder) or h264"
        )]
        codec: Kind,
        #[arg(
            long,
            value_enum,
            default_value = "gpu",
            help = "Encode on the GPU, falling back to the CPU, or on the CPU only"
        )]
        route: Where,
        #[arg(
            long,
            conflicts_with = "crf",
            value_parser = clap::value_parser!(u8).range(0..=51),
            help = "The exact QP of every frame, 0 to 51, lower is better [default: 18]; 0 is near-lossless, not bit-exact (57 to 68 dB luma PSNR measured, by content and route): pcod's encoders have no lossless mode"
        )]
        qp: Option<u8>,
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(0..=51),
            help = "A constant rate factor, 0 to 51, instead of the exact QP"
        )]
        crf: Option<u8>,
        #[arg(long, help = "PNG decode threads [default: one per core, at most 16]")]
        threads: Option<usize>,
        #[arg(long, help = "Replace an existing output")]
        force: bool,
    },
    #[command(
        about = "Write stills of a video as PNGs and/or one contact sheet",
        long_about = "Write stills of a video as PNGs and/or one contact sheet\n\nThe stills are N evenly spaced over the video (--count, 12 by default, or rows x cols when both are given for a sheet) or at the given times (--at). Each is scaled to --height keeping its shape. --out writes still-001.png, still-002.png, ... into a folder; --sheet writes one PNG of rows x cols stills on black with --pad pixels between and around them. --json prints each still's time, size and path.\n\nWith --from and --to, every frame from the first at or after --from to the last before --to goes to --out as 000000.png, 000001.png, ... (the names pcod frames reads), at the source's rate, at --fps or one per --every interval (the nearest frame for each), scaled to --size or to --height keeping the shape. --fps or --every without --from and --to takes the whole video. A GIF holds each frame for its delay (a 0 delay counts as 10 cs) and gives the frame held at each tick of --fps or --every, at its own size unless --size or --height is given. One decode pass, each frame written as it decodes. A range of more than 100,000 frames is refused unless --force, which also replaces the numbered frames --out already holds; a folder with any other PNG is refused for PNG frames. --json prints the count, rate, size, folder and each written file with its time.\n\n--format writes the --out images as png (the default), jpeg or webp, with --quality from 1 to 100 for jpeg and webp (85 by default); the sheet stays PNG.\n\n--crop W:H:X:Y writes only that rectangle of each frame, in the pixels the frame is shown at (after rotation and non-square pixels: the video's own shown size, what --size <its width> writes), with no scaling; a rectangle outside the frame or with a zero side is refused. --hold repeats the last written frame for that long at the --fps rate (at least one frame), numbered on; in --json, count is every file written, held frames included, expected the frames the range asked for and held the frames --hold added. A folder of PNG frames in name order is a source too: --fps gives their rate, --from and --to a window of it, and its frames keep their own size.",
        group(ArgGroup::new("written").args(["out", "sheet"]).required(true).multiple(true)),
        group(ArgGroup::new("range").args(["from", "to", "fps", "every"]).multiple(true))
    )]
    Stills {
        #[arg(
            help = "The video: MP4, MOV, MKV or WebM, a GIF with --fps, --every or --from, or a folder of PNG frames in name order with --fps for their rate"
        )]
        file: PathBuf,
        #[arg(
            long,
            short = 'n',
            conflicts_with = "at",
            help = "How many evenly spaced stills [default: 12]"
        )]
        count: Option<usize>,
        #[arg(
            long,
            value_parser = time_of,
            conflicts_with_all = ["count", "at", "sheet", "seek"],
            help = "Every frame from this time on (seconds, m:ss or h:mm:ss), into --out as 000000.png, 000001.png, ..."
        )]
        from: Option<f64>,
        #[arg(
            long,
            value_parser = time_of,
            conflicts_with_all = ["count", "at", "sheet", "seek"],
            help = "With --from: stop before this time [default: the end]"
        )]
        to: Option<f64>,
        #[arg(
            long,
            value_parser = args::rate_of,
            conflicts_with_all = ["count", "at", "sheet", "seek"],
            help = "The rate to take frames at, the nearest frame for each (for a GIF, the frame held at each tick), over --from and --to or the whole video [default: the source's]"
        )]
        fps: Option<(u32, u32)>,
        #[arg(
            long,
            value_parser = args::every_of,
            allow_hyphen_values = true,
            conflicts_with_all = ["fps", "count", "at", "sheet", "seek"],
            help = "One frame per interval (2s, 500ms, 1.5 or 0:01), the nearest frame for each, over --from and --to or the whole video"
        )]
        every: Option<f64>,
        #[arg(
            long,
            value_parser = args::size_of,
            requires = "range",
            conflicts_with = "height",
            help = "With --from, --to, --fps or --every: a width, WxH within 1% of the aspect, or 720p, 1080p, 1440p, 2160p"
        )]
        size: Option<size::Size>,
        #[arg(
            long,
            requires = "range",
            help = "With --from, --to, --fps or --every: write more than 100,000 frames, and replace the numbered frames --out holds"
        )]
        force: bool,
        #[arg(
            long,
            value_delimiter = ',',
            value_parser = time_of,
            help = "Times to take, comma separated: seconds, m:ss or h:mm:ss"
        )]
        at: Vec<f64>,
        #[arg(
            long,
            help = "Height of each still in pixels [default: 360; a GIF's frames keep its own size]"
        )]
        height: Option<u32>,
        #[arg(
            long,
            value_parser = stills::crop_of,
            requires = "range",
            conflicts_with_all = ["size", "height"],
            help = "With --from, --to, --fps or --every: write only this rectangle of each frame, W:H:X:Y in the pixels the full frame is shown at"
        )]
        crop: Option<stills::Crop>,
        #[arg(
            long,
            value_parser = args::every_of,
            requires = "fps",
            help = "With --fps: repeat the last written frame for this long at that rate (2s, 500ms, 1.5 or 0:01), numbered on"
        )]
        hold: Option<f64>,
        #[arg(long, help = "A folder to write one image per still into")]
        out: Option<PathBuf>,
        #[arg(
            long,
            value_enum,
            default_value = "png",
            requires = "out",
            help = "The format of the --out images"
        )]
        format: FormatKind,
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(1..=100),
            requires = "out",
            help = "Quality of jpeg and webp images, 1 to 100 [default: 85]"
        )]
        quality: Option<u8>,
        #[arg(long, help = "A PNG to write the contact sheet to")]
        sheet: Option<PathBuf>,
        #[arg(long, help = "Rows of the contact sheet [default: to fit]")]
        rows: Option<usize>,
        #[arg(long, help = "Columns of the contact sheet [default: about square]")]
        cols: Option<usize>,
        #[arg(
            long,
            default_value_t = 8,
            help = "Pixels between and around the sheet's stills"
        )]
        pad: u32,
        #[arg(
            long,
            value_enum,
            default_value = "exact",
            help = "The exact frame at each time, or the keyframe at or before it (faster)"
        )]
        seek: SeekKind,
        #[arg(
            long,
            value_enum,
            default_value = "gpu",
            help = "Decode on the GPU, falling back to the CPU, or on the CPU only"
        )]
        route: Where,
        #[arg(long, help = "Print each still's time, size and path as JSON")]
        json: bool,
    },
    #[command(
        about = "Write a filmstrip of a video: tiles on a cadence in one image",
        long_about = "Write a filmstrip of a video: tiles on a cadence in one image\n\nA tile is taken every --every (2s, 500ms, 1.5 or 0:01) from the start of the window, or --count tiles are spaced evenly over it (10 by default); --from and --to narrow the window. Each tile is scaled down to --height keeping its shape (never up: a shorter video keeps its own size), all from one pass over the video, at the keyframe at or before each time by default, which can sit before --from and is the time its label shows (--seek exact for the exact frame). The tiles sit in one row, or wrap into a grid with --wrap tiles per row or at --max-width pixels, with --gap pixels of --background between and around them; --timecodes writes each tile's time under it. The output's extension picks PNG, JPEG or WebP. A filmstrip over 268 megapixels is refused, and an existing output unless --force is given. --json prints the size, the tile size and each tile's time.",
        group(ArgGroup::new("cadence").args(["every", "count"]))
    )]
    Filmstrip {
        #[arg(help = "The video: MP4, MOV, MKV or WebM")]
        file: PathBuf,
        #[arg(help = "The image to write: .png, .jpg or .webp")]
        output: PathBuf,
        #[arg(long, value_parser = args::every_of, allow_hyphen_values = true, help = "A tile every this long: 2s, 500ms, 1.5 or 0:01")]
        every: Option<f64>,
        #[arg(long, short = 'n', help = "How many evenly spaced tiles [default: 10]")]
        count: Option<usize>,
        #[arg(
            long,
            default_value_t = 90,
            help = "Height of each tile in pixels, at most the video's own"
        )]
        height: u32,
        #[arg(long, value_parser = time_of, help = "Start the window here (seconds, m:ss or h:mm:ss)")]
        from: Option<f64>,
        #[arg(long, value_parser = time_of, help = "End the window here [default: the end]")]
        to: Option<f64>,
        #[arg(
            long,
            value_enum,
            default_value = "keyframe",
            help = "The keyframe at or before each time (fast), or the exact frame"
        )]
        seek: SeekKind,
        #[arg(
            long,
            conflicts_with = "max_width",
            help = "Tiles per row [default: one row]"
        )]
        wrap: Option<usize>,
        #[arg(
            long,
            value_name = "PX",
            help = "Wrap into rows no wider than this; narrower than one tile is refused"
        )]
        max_width: Option<u32>,
        #[arg(
            long,
            value_name = "PX",
            default_value_t = 4,
            help = "Pixels between and around the tiles"
        )]
        gap: u32,
        #[arg(long, value_parser = filmstrip::color_of, default_value = "#000000", help = "The colour of the gaps, #rrggbb")]
        background: [u8; 3],
        #[arg(long, help = "Write each tile's time under it")]
        timecodes: bool,
        #[arg(
            long,
            value_enum,
            default_value = "gpu",
            help = "Decode on the GPU, falling back to the CPU, or on the CPU only"
        )]
        route: Where,
        #[arg(long, help = "Replace an existing output")]
        force: bool,
        #[arg(
            long,
            help = "Print the size, the tile size and each tile's time as JSON"
        )]
        json: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FormatKind {
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SeekKind {
    Exact,
    Keyframe,
}

pub fn time_of(text: &str) -> Result<f64, String> {
    let bad = || format!("'{text}' is not a time such as 90, 1:30 or 1:02:03.5");
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() > 3 {
        return Err(bad());
    }
    let mut total = 0.0f64;
    for (i, part) in parts.iter().enumerate() {
        let v: f64 = part.parse().map_err(|_| bad())?;
        let last = i + 1 == parts.len();
        if !v.is_finite() || v < 0.0 || (!last && v.fract() != 0.0) || (i > 0 && v >= 60.0) {
            return Err(bad());
        }
        total = total * 60.0 + v;
    }
    Ok(total)
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Where {
    Cpu,
    Gpu,
}

impl Where {
    fn prefs(self) -> Prefs {
        let choice = match self {
            Where::Cpu => Choice::Cpu,
            Where::Gpu => Choice::Gpu,
        };
        Prefs {
            decode: choice.clone(),
            encode: choice,
            ..Prefs::default()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Kind {
    H264,
    Hevc,
}

impl Kind {
    fn codec(self) -> Codec {
        match self {
            Kind::H264 => Codec::H264,
            Kind::Hevc => Codec::Hevc,
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os().len() == 1 {
        return convert::print(summary::text().trim_end());
    }
    let matches = Cli::command().arg_required_else_help(false).get_matches();
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(e) => e.exit(),
    };
    panic::set_hook(Box::new(|_| {}));
    let command = match cli.command {
        None => {
            return convert::run(args::bare(cli.input, cli.output, cli.convert));
        }
        Some(Command::Convert {
            input,
            output,
            convert,
        }) => {
            return convert::run(args::options(
                Some("convert"),
                input,
                Vec::new(),
                output,
                convert,
            ));
        }
        Some(Command::Join {
            mut inputs,
            output,
            convert,
        }) => {
            let first = inputs.remove(0);
            return convert::run(args::options(Some("join"), first, inputs, output, convert));
        }
        Some(Command::Profiles) => return convert::print(&convert::profiles()),
        Some(Command::Skill { action }) => {
            let action = match action {
                SkillAction::Install => skill::Action::Install,
                SkillAction::Status => skill::Action::Status,
                SkillAction::Uninstall => skill::Action::Uninstall,
            };
            return match skill::run(&action) {
                Ok(text) => convert::print(text.trim_end()),
                Err(e) => convert::refuse(&e),
            };
        }
        Some(Command::Synth {
            output,
            size,
            fps,
            duration,
            audio,
            rate,
            force,
        }) => {
            return synth::exit(&synth::Job {
                output,
                size,
                fps,
                seconds: duration,
                audio,
                rate,
                force,
            });
        }
        Some(Command::Probe { file, json: true }) => {
            return match probe_json::probe_json(&file) {
                Ok(text) => convert::print(&text),
                Err(e) => convert::refuse(&e.to_string()),
            };
        }
        Some(c) => c,
    };
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| run(command)));
    let text = match outcome {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => e.to_string(),
        Err(payload) => {
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown cause".into());
            format!("internal error: {what}")
        }
    };
    let line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    let line = if line.is_empty() {
        "failed with no message".to_string()
    } else {
        line
    };
    let _ = writeln!(io::stderr(), "pcod: {line}");
    ExitCode::FAILURE
}

fn run(command: Command) -> Result<(), Fail> {
    let mut out = io::stdout().lock();
    let result = match command {
        Command::Probe { file, .. } => show(&mut out, &file),
        Command::Loudness { file, track, json } => loudness(&mut out, &file, track, json),
        Command::Spectrum {
            file,
            output,
            max_hz,
            width,
            height,
            floor_db,
            track,
            force,
            json,
        } => spectrum::run(
            &mut out,
            &spectrum::Job {
                file,
                output,
                track,
                options: pito_codecs::filter::spectrum::Options {
                    width,
                    height,
                    max_hz: f64::from(max_hz),
                    floor_db: f64::from(floor_db),
                },
                overwrite: force,
                json,
            },
        ),
        Command::Compare {
            a,
            b,
            fps,
            from,
            to,
            tolerance,
            worst,
            diff,
            json,
        } => compare::run(
            &mut out,
            &compare::Job {
                a,
                b,
                fps,
                from,
                to,
                tolerance,
                worst,
                diff,
                prefs: Where::Cpu.prefs(),
                json,
            },
        ),
        Command::Convert { .. }
        | Command::Synth { .. }
        | Command::Join { .. }
        | Command::Skill { .. }
        | Command::Profiles => Ok(()),
        Command::Decode {
            file,
            route,
            threads,
        } => decode(&mut out, &file, route, threads),
        Command::Encode {
            input,
            output,
            codec,
            route,
            qp,
            crf,
            threads,
        } => encode(
            &mut out,
            &input,
            &output,
            codec,
            route,
            rate_of(qp, crf),
            threads,
        ),
        Command::Frames {
            dir,
            output,
            fps,
            audio,
            audio_copy,
            bar,
            loudness,
            true_peak,
            linear,
            audio_bitrate,
            codec,
            route,
            qp,
            crf,
            threads,
            force,
        } => frames::run(
            &mut out,
            &frames::Job {
                dir,
                output,
                fps,
                audio,
                audio_copy,
                bar,
                audio_kbps: audio_bitrate.unwrap_or(if loudness.is_some() {
                    plan::AAC_KBPS
                } else {
                    frames::AAC_KBPS
                }),
                loudness: args::loudness_with(loudness, true_peak, linear),
                codec: codec.codec(),
                prefs: route.prefs(),
                rate: rate_of(qp, crf),
                threads: threads_of(threads),
                overwrite: force,
            },
        ),
        Command::Stills {
            file,
            count,
            from,
            to,
            fps,
            every,
            size,
            force,
            at,
            height,
            crop,
            hold,
            out: dir,
            format,
            quality,
            sheet,
            rows,
            cols,
            pad,
            seek,
            route,
            json,
        } => stills::run(
            &mut out,
            &stills::Job {
                file,
                count,
                at,
                height: height.unwrap_or(stills::DEFAULT_HEIGHT),
                out: dir,
                sheet,
                rows,
                cols,
                pad,
                seek: match seek {
                    SeekKind::Exact => media::Seek::Exact,
                    SeekKind::Keyframe => media::Seek::Keyframe,
                },
                prefs: route.prefs(),
                json,
                format: match format {
                    FormatKind::Png => stills::Format::Png,
                    FormatKind::Jpeg => stills::Format::Jpeg,
                    FormatKind::Webp => stills::Format::Webp,
                },
                quality,
                range: (from.is_some() || to.is_some() || fps.is_some() || every.is_some()).then(
                    || stills::Range {
                        from: from.unwrap_or(0.0),
                        to,
                        fps,
                        every,
                        sized: size.is_some() || height.is_some(),
                        size,
                        force,
                        crop,
                        hold,
                    },
                ),
            },
        ),
        Command::Filmstrip {
            file,
            output,
            every,
            count,
            height,
            from,
            to,
            seek,
            wrap,
            max_width,
            gap,
            background,
            timecodes,
            route,
            force,
            json,
        } => filmstrip::run(
            &mut out,
            &filmstrip::Job {
                file,
                output,
                cadence: match every {
                    Some(step) => filmstrip::Cadence::Every(step),
                    None => filmstrip::Cadence::Count(count.unwrap_or(10)),
                },
                height,
                from,
                to,
                seek: match seek {
                    SeekKind::Exact => media::Seek::Exact,
                    SeekKind::Keyframe => media::Seek::Keyframe,
                },
                prefs: route.prefs(),
                look: filmstrip::Look {
                    wrap,
                    max_width,
                    gap,
                    background,
                    timecodes,
                },
                force,
                json,
            },
        ),
    };
    result?;
    out.flush()?;
    Ok(())
}

fn loudness(out: &mut impl Write, file: &Path, track: usize, json: bool) -> Result<(), Fail> {
    let prefs = Prefs::default();
    let p = probe(file, &prefs).map_err(|e| about(file, e))?;
    let t = p.audio.get(track).ok_or_else(|| {
        about(
            file,
            match p.audio.len() {
                0 => "the file has no audio".to_string(),
                n => format!("there is no audio track {track}; the file has {n}"),
            },
        )
    })?;
    let m = media::meter_loudness(file, track, &prefs, |_| true).map_err(|e| about(file, e))?;
    if json {
        let doc = json::Json::Obj(vec![
            ("file", file.display().to_string().into()),
            ("track", track.into()),
            ("codec", t.codec.as_str().into()),
            ("channels", t.channels.into()),
            ("sample_rate", t.rate.into()),
            ("seconds", p.duration.into()),
            ("duration", p.duration.into()),
            ("integrated", m.integrated.into()),
            ("range", m.range.into()),
            ("true_peak", m.true_peak.into()),
            ("sample_peak", m.sample_peak.into()),
            ("max_volume", max_volume(m.sample_peak).into()),
            ("short_term_max", m.short_term_max.into()),
            ("momentary_max", m.momentary_max.into()),
        ]);
        writeln!(out, "{}", doc.text())?;
        return Ok(());
    }
    let n = |v: f64| {
        if v.is_finite() {
            format!("{v:7.2}")
        } else {
            "   -inf".to_string()
        }
    };
    writeln!(
        out,
        "audio           track {track}, {} {} ch {} Hz, {:.2} s",
        t.codec, t.channels, t.rate, p.duration
    )?;
    writeln!(out, "integrated      {} LUFS", n(m.integrated))?;
    writeln!(out, "range           {} LU", n(m.range))?;
    writeln!(out, "true peak       {} dBTP", n(m.true_peak))?;
    writeln!(out, "sample peak     {} dBFS", n(m.sample_peak))?;
    writeln!(out, "short-term max  {} LUFS", n(m.short_term_max))?;
    writeln!(out, "momentary max   {} LUFS", n(m.momentary_max))?;
    Ok(())
}

fn max_volume(sample_peak: f64) -> f64 {
    if sample_peak.is_nan() {
        return -91.0;
    }
    ((sample_peak.min(0.0) * 10.0).round() / 10.0).max(-91.0) + 0.0
}

fn about(file: &Path, e: impl std::fmt::Display) -> Fail {
    let shown = file.display().to_string();
    let text = e.to_string();
    if text.contains(&shown) {
        text.into()
    } else {
        format!("{shown}: {text}").into()
    }
}

fn show(out: &mut impl Write, file: &Path) -> Result<(), Fail> {
    if let Some(facts) = picture::probe(file).map_err(|e| about(file, e))? {
        for line in picture::lines(&facts) {
            writeln!(out, "{line}")?;
        }
        return Ok(());
    }
    let p = probe(file, &Prefs::default()).map_err(|e| about(file, e))?;
    let (w, h) = p.shown_size();
    let pcm = media::wav::Reader::open(file).ok().map(|r| r.layout);
    writeln!(out, "container  {}", container(file, pcm.is_some()))?;
    writeln!(out, "duration   {:.1} s", p.duration)?;
    if p.start > 0.0 {
        writeln!(out, "start      {:.3} s", p.start)?;
    }
    if w > 0 && h > 0 {
        writeln!(
            out,
            "video      {} {} {w}x{h} {:.2} fps",
            p.video_codec_name,
            p.profile,
            p.fps()
        )?;
        let variant = p.video_variant();
        if !variant.is_empty() {
            writeln!(out, "variant    {variant}")?;
        }
    }
    if p.alpha {
        writeln!(out, "alpha      yes")?;
    }
    for a in &p.audio {
        let bits = match pcm {
            Some(l) if l.float() => format!(" {}-bit float", l.bits),
            Some(l) => format!(" {}-bit", l.bits),
            None => String::new(),
        };
        let codec = if a.native() {
            a.codec.clone()
        } else {
            a.variant()
        };
        writeln!(
            out,
            "audio      {} {} ch {} Hz{bits}",
            codec, a.channels, a.rate
        )?;
    }
    Ok(())
}

fn container(file: &Path, wav: bool) -> &'static str {
    let mut bytes = Vec::with_capacity(12);
    let _ = std::fs::File::open(file)
        .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 12), &mut bytes));
    let head = bytes.get(..4).unwrap_or(&[]);
    let flac_name = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("flac"));
    if wav {
        "WAV"
    } else if head == [0x1a, 0x45, 0xdf, 0xa3] {
        "Matroska"
    } else if head == *b"OggS" {
        "Ogg"
    } else if head == *b"fLaC" || (head.starts_with(b"ID3") && flac_name) {
        "FLAC"
    } else if head.starts_with(b"ID3")
        || (head.len() == 4 && head[0] == 0xff && head[1] & 0xe0 == 0xe0)
    {
        "MP3"
    } else if bytes.get(4..12) == Some(&b"ftypqt  "[..]) {
        "QuickTime"
    } else {
        "MP4"
    }
}

fn threads_of(wanted: Option<usize>) -> usize {
    wanted.filter(|n| *n > 0).unwrap_or_else(media::threads)
}

enum Decoder {
    H264 {
        dec: Box<h264::Decoder>,
        length: usize,
        params: Vec<u8>,
        buf: Vec<u8>,
    },
    Hevc(Box<hevc::Decoder>),
    Gpu(Box<HwDecoder>),
}

impl Decoder {
    fn cpu(track: &Track, threads: usize) -> Result<Self, Fail> {
        let time_base = TimeBase::new(1, track.timescale.max(1));
        match track.config() {
            Some(CodecConfig::Avc(c)) => {
                let mut dec = h264::Decoder::with_threads(threads);
                dec.set_time_base(time_base);
                let params = c.parameter_sets_annexb();
                Ok(Decoder::H264 {
                    dec: Box::new(dec),
                    length: c.length_size.clamp(1, 4) as usize,
                    params,
                    buf: Vec::new(),
                })
            }
            Some(CodecConfig::Hevc(_)) => {
                let mut dec = hevc::Decoder::with_threads(threads);
                let hvcc = track.extradata().ok_or("the HEVC track has no hvcC")?;
                dec.configure_hvcc(&hvcc)?;
                dec.set_time_base(time_base);
                Ok(Decoder::Hevc(Box::new(dec)))
            }
            _ => Err("the video track is neither H.264 nor HEVC".into()),
        }
    }

    fn gpu(track: &Track, codec: Codec) -> Result<HwDecoder, Fail> {
        let extradata = track.extradata().unwrap_or_default();
        Ok(HwDecoder::new(codec, &extradata)?
            .with_time_base(TimeBase::new(1, track.timescale.max(1))))
    }

    fn decode(&mut self, p: &Packet) -> Result<Vec<Picture>, Fail> {
        let frames = match self {
            Decoder::H264 {
                dec,
                length,
                params,
                buf,
            } => {
                buf.clear();
                if p.keyframe {
                    buf.extend_from_slice(params);
                }
                media::length_prefixed_to_annexb(buf, &p.data, *length);
                let packet = Packet {
                    data: std::mem::take(buf),
                    pts: p.pts,
                    dts: p.dts,
                    keyframe: p.keyframe,
                };
                let out = dec.decode(&packet);
                *buf = packet.data;
                out?
            }
            Decoder::Hevc(dec) => dec.decode(p)?,
            Decoder::Gpu(dec) => {
                return Ok(dec.decode_gpu(p)?.into_iter().map(Picture::Gpu).collect());
            }
        };
        Ok(frames.into_iter().map(Picture::Cpu).collect())
    }

    fn flush(&mut self) -> Result<Vec<Picture>, Fail> {
        let frames = match self {
            Decoder::H264 { dec, .. } => dec.flush()?,
            Decoder::Hevc(dec) => dec.flush()?,
            Decoder::Gpu(dec) => {
                return Ok(dec.flush_gpu()?.into_iter().map(Picture::Gpu).collect());
            }
        };
        Ok(frames.into_iter().map(Picture::Cpu).collect())
    }

    fn recycle(&mut self, pic: Picture) {
        if let (Decoder::H264 { dec, .. }, Picture::Cpu(f)) = (self, pic) {
            dec.recycle(f);
        }
    }
}

fn driver_of(backend: Backend) -> String {
    let name = match backend {
        Backend::VaApi => "VA-API",
        Backend::Nvenc => "NVENC",
        Backend::VideoToolbox => "VideoToolbox",
        Backend::MediaFoundation => "Media Foundation",
    };
    match gpu::driver(backend) {
        Ok(d) => {
            let short = d
                .split_once('(')
                .and_then(|(_, rest)| rest.split(',').next())
                .unwrap_or(&d);
            format!("{name}, {short}")
        }
        Err(_) => name.to_string(),
    }
}

struct Opened {
    reader: Reader,
    track: usize,
    decoder: Decoder,
    label: String,
    notes: Vec<String>,
}

fn open(file: &Path, want: Where, threads: usize) -> Result<Opened, Fail> {
    let prefs = want.prefs();
    let reader = Reader::open(file).map_err(|e| about(file, e))?;
    let track = reader
        .video()
        .ok_or_else(|| about(file, "no video track"))?;
    let t = &reader.tracks[track];
    let codec = t
        .codec()
        .ok_or_else(|| about(file, "an unknown video codec"))?;
    let picked =
        pick_decode(codec, &prefs, &Caps::for_decode(&prefs)).map_err(|e| about(file, e))?;
    let mut notes = picked.reasons;
    if picked.route == Route::Gpu {
        match Decoder::gpu(t, codec) {
            Ok(dec) => {
                let label = format!("GPU ({})", driver_of(dec.backend()));
                return Ok(Opened {
                    reader,
                    track,
                    decoder: Decoder::Gpu(Box::new(dec)),
                    label,
                    notes,
                });
            }
            Err(e) => notes.push(format!("the GPU decoder failed ({e}); decoding on the CPU")),
        }
    }
    let decoder = Decoder::cpu(t, threads).map_err(|e| about(file, e))?;
    Ok(Opened {
        reader,
        track,
        decoder,
        label: format!("CPU ({threads} threads)"),
        notes,
    })
}

fn pump(
    opened: &mut Opened,
    mut sink: impl FnMut(Picture) -> Result<Option<Picture>, Fail>,
) -> Result<(), Fail> {
    let count = opened.reader.tracks[opened.track].samples.len();
    let mut drain = |opened: &mut Opened, pics: Vec<Picture>| -> Result<(), Fail> {
        for pic in pics {
            if let Some(back) = sink(pic)? {
                opened.decoder.recycle(back);
            }
        }
        Ok(())
    };
    for i in 0..count {
        let packet = opened.reader.packet(opened.track, i)?;
        let pics = opened.decoder.decode(&packet)?;
        drain(opened, pics)?;
    }
    let pics = opened.decoder.flush()?;
    drain(opened, pics)
}

fn notes(out: &mut impl Write, notes: &[String]) -> Result<(), Fail> {
    if !notes.is_empty() {
        writeln!(out, "note    {}", notes.join("; "))?;
    }
    Ok(())
}

fn decode(
    out: &mut impl Write,
    file: &Path,
    want: Where,
    threads: Option<usize>,
) -> Result<(), Fail> {
    let mut opened = open(file, want, threads_of(threads))?;
    notes(out, &opened.notes)?;
    writeln!(out, "route   {}", opened.label)?;
    let start = Instant::now();
    let mut frames = 0u64;
    pump(&mut opened, |pic| {
        frames += 1;
        Ok(Some(pic))
    })?;
    let seconds = start.elapsed().as_secs_f64().max(1e-9);
    writeln!(
        out,
        "decoded {frames} frames in {seconds:.2} s: {:.0} fps",
        frames as f64 / seconds
    )?;
    Ok(())
}

enum Encoder {
    Cpu(Box<h264::Encoder>),
    Gpu(Box<HwEncoder>),
}

impl Encoder {
    fn cpu(
        width: u32,
        height: u32,
        fps: (u32, u32),
        rate: media::Rate,
        threads: usize,
    ) -> Result<Self, Fail> {
        let e = h264::Encoder::new(h264::EncoderConfig {
            width,
            height,
            fps,
            profile: h264::Profile::High,
            preset: h264::Preset::Balanced,
            rate,
            gop: gop_of(fps),
            b_frames: if matches!(rate, media::Rate::Qp(_)) {
                0
            } else {
                2
            },
            threads,
            bitstream: media::Bitstream::LengthPrefixed,
            sar: (1, 1),
            color: gpu::Color::BT709,
        })?;
        Ok(Encoder::Cpu(Box::new(e)))
    }

    fn gpu(
        codec: Codec,
        width: u32,
        height: u32,
        fps: (u32, u32),
        rate: media::Rate,
    ) -> Result<Self, Fail> {
        let config = gpu::EncoderConfig {
            width,
            height,
            fps,
            profile: if codec == Codec::Hevc {
                gpu::Profile::Main
            } else {
                gpu::Profile::High
            },
            rate,
            gop: gop_of(fps),
            b_frames: 0,
            bitstream: media::Bitstream::LengthPrefixed,
            ..Default::default()
        };
        Ok(Encoder::Gpu(Box::new(HwEncoder::new(codec, &config)?)))
    }

    fn extradata(&self) -> Option<Vec<u8>> {
        match self {
            Encoder::Cpu(e) => Some(e.avcc()),
            Encoder::Gpu(e) => e.extradata().map(<[u8]>::to_vec),
        }
    }

    fn flush(&mut self) -> Result<Vec<Packet>, Fail> {
        Ok(match self {
            Encoder::Cpu(e) => e.flush()?,
            Encoder::Gpu(e) => e.flush()?,
        })
    }
}

fn rate_of(qp: Option<u8>, crf: Option<u8>) -> media::Rate {
    match (qp, crf) {
        (_, Some(crf)) => media::Rate::Crf(crf),
        (qp, None) => media::Rate::Qp(qp.unwrap_or(profile::QP)),
    }
}

fn gop_of(fps: (u32, u32)) -> u32 {
    (fps.0 / fps.1.max(1)).clamp(1, 120) * 2
}

fn frame_index(pts: i64, first: i64, time_base: TimeBase, fps: (u32, u32)) -> i64 {
    let ticks = (pts as i128 - first as i128) * fps.0 as i128 * time_base.num as i128;
    let per = (fps.1.max(1) as i128 * time_base.den.max(1) as i128).max(1);
    ((ticks + per / 2).div_euclid(per)).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn encode(
    out: &mut impl Write,
    input: &Path,
    output: &Path,
    kind: Kind,
    want: Where,
    rate: media::Rate,
    threads: Option<usize>,
) -> Result<(), Fail> {
    let threads = threads_of(threads);
    let prefs = want.prefs();
    let info = probe(input, &prefs).map_err(|e| about(input, e))?;
    let fps = info.fps;
    if fps.0 == 0 || fps.1 == 0 {
        return Err(about(input, "the video track has no frame rate"));
    }
    let (width, height) = (info.width & !1, info.height & !1);
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err(about(
            input,
            format!(
                "the video is {}x{}, which can't be encoded",
                info.width, info.height
            ),
        ));
    }
    let mut picked = pick_encode(kind.codec(), &prefs, &Caps::detect(&prefs))?;
    let mut opened = open(input, want, threads)?;
    notes(out, &opened.notes)?;
    writeln!(out, "decode  {}", opened.label)?;
    let mut encoder = None;
    if picked.route == Route::Gpu {
        let mut tries = vec![picked.codec];
        if picked.codec == Codec::Hevc && prefs.hevc_encode_fallback.contains(&Fallback::H264Gpu) {
            tries.push(Codec::H264);
        }
        for codec in tries {
            match Encoder::gpu(codec, width, height, fps, rate) {
                Ok(e) => {
                    picked.codec = codec;
                    encoder = Some(e);
                    break;
                }
                Err(e) => picked
                    .reasons
                    .push(format!("the GPU {codec} encoder failed ({e})")),
            }
        }
    }
    let mut encoder = match encoder {
        Some(e) => e,
        None => {
            if picked.route == Route::Gpu {
                picked.reasons.push("encoding H.264 on the CPU".to_string());
            }
            picked.codec = Codec::H264;
            Encoder::cpu(width, height, fps, rate, threads)?
        }
    };
    notes(out, &picked.reasons)?;
    let codec = picked.codec;
    match &encoder {
        Encoder::Gpu(e) => writeln!(out, "encode  {codec} GPU ({})", driver_of(e.backend()))?,
        Encoder::Cpu(_) => writeln!(out, "encode  {codec} CPU ({threads} threads)")?,
    }

    let source_scale = opened.reader.tracks[opened.track].timescale.max(1);
    let source_base = TimeBase::new(1, source_scale);
    let frame_base = TimeBase::new(fps.1, fps.0);
    let step = fps.1 as i64 * 64;
    let timescale = fps
        .0
        .checked_mul(64)
        .ok_or("the frame rate is out of range")?;
    let rotation = opened.reader.tracks[opened.track].matrix;

    let start = Instant::now();
    let mut first: Option<i64> = None;
    let mut frames = 0u64;
    let mut in_ticks = false;
    let mut packets: Vec<Packet> = Vec::new();
    pump(&mut opened, |pic| {
        frames += 1;
        let (pts, base) = match &pic {
            Picture::Cpu(f) => (f.pts, f.time_base),
            Picture::Gpu(g) => (g.pts(), g.time_base()),
        };
        let origin = *first.get_or_insert(pts);
        let index = frame_index(pts, origin, base, fps);
        let back = match (&mut encoder, pic) {
            (Encoder::Gpu(e), Picture::Gpu(g)) if g.on_gpu() => {
                in_ticks = true;
                packets.extend(e.encode_gpu(&g)?);
                None
            }
            (enc, pic) => {
                let mut frame = match pic {
                    Picture::Cpu(f) => f,
                    Picture::Gpu(g) => g.download()?,
                };
                frame.pts = index;
                frame.time_base = frame_base;
                packets.extend(match enc {
                    Encoder::Cpu(e) => e.encode(&frame)?,
                    Encoder::Gpu(e) => e.encode(&frame)?,
                });
                Some(Picture::Cpu(frame))
            }
        };
        Ok(back)
    })?;
    packets.extend(encoder.flush()?);
    if in_ticks {
        let origin = first.unwrap_or(0);
        for p in &mut packets {
            p.pts = frame_index(p.pts, origin, source_base, fps);
            p.dts = frame_index(p.dts, origin, source_base, fps);
        }
    }
    let extradata = encoder
        .extradata()
        .ok_or("the encoder gave no parameter sets")?;
    let entry = match codec {
        Codec::Hevc => {
            SampleEntry::hevc(HevcConfig::parse(&extradata)?, width as u16, height as u16)
        }
        _ => SampleEntry::h264(AvcConfig::parse(&extradata)?, width as u16, height as u16),
    };

    let mut writer = Writer::create(output).map_err(|e| about(output, e))?;
    let mut cfg = TrackConfig::new(entry, timescale);
    cfg.matrix = rotation;
    let video = writer.add_track(cfg)?;
    let audio: Vec<(usize, usize)> = opened
        .reader
        .audio()
        .into_iter()
        .map(|source| {
            let cfg = TrackConfig::from_track(&opened.reader.tracks[source])?;
            Ok::<_, Fail>((source, writer.add_track(cfg)?))
        })
        .collect::<Result<_, _>>()?;
    let mut last: Option<i64> = None;
    for p in packets {
        let mut dts = p.dts.saturating_mul(step);
        if let Some(l) = last
            && dts <= l
        {
            dts = l.saturating_add(1);
        }
        last = Some(dts);
        writer.push(
            video,
            &Packet {
                pts: p.pts.saturating_mul(step),
                dts,
                ..p
            },
        )?;
    }
    for (source, target) in audio {
        for i in 0..opened.reader.tracks[source].samples.len() {
            writer.push(target, &opened.reader.packet(source, i)?)?;
        }
    }
    writer.finish_faststart()?;
    let seconds = start.elapsed().as_secs_f64().max(1e-9);
    writeln!(
        out,
        "encoded {frames} frames in {seconds:.2} s: {:.0} fps",
        frames as f64 / seconds
    )?;
    writeln!(
        out,
        "wrote   {} ({:.1} MB)",
        output.display(),
        std::fs::metadata(output)?.len() as f64 / 1e6
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Command, max_volume, run};

    #[test]
    fn max_volume_reads_as_volumedetect_does() {
        assert_eq!(max_volume(-6.02), -6.0);
        assert_eq!(max_volume(-18.06), -18.1);
        assert_eq!(max_volume(f64::NEG_INFINITY), -91.0);
        assert_eq!(max_volume(f64::NAN), -91.0);
        assert_eq!(max_volume(-120.0), -91.0);
        assert_eq!(max_volume(3.5), 0.0);
        assert_eq!(max_volume(f64::INFINITY), 0.0);
        assert!(max_volume(-0.01).is_sign_positive());
    }

    #[test]
    fn the_commands_main_runs_itself_are_no_ops_here() {
        let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tmp/never-written.mp4");
        assert!(run(Command::Profiles).is_ok());
        let synth = Command::Synth {
            output: output.clone(),
            size: (128, 96),
            fps: (30, 1),
            duration: 1.0,
            audio: Vec::new(),
            rate: 48_000,
            force: true,
        };
        assert!(run(synth).is_ok());
        assert!(!output.exists());
    }
}
