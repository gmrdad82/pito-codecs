# Changelog

## v5.3.11 — 2026-12-14

### Changed

- A `.mp4` or `.mov` from `pcod convert`, `pcod encode` and `pcod frames` is H.265 by default: Main profile, 8-bit 4:2:0, SDR BT.709, tagged `hvc1`, at a constant QP of 18 on every frame. `--qp N` sets another QP (0 to 51), `--crf N` a quality scale instead, and `--codec h264` writes H.264, also at QP 18 unless `--qp` or `--crf` is given. Where no GPU HEVC encoder is found it writes H.264 at that QP and says why.
- The profiles (`fast`, `balanced`, `best`) are speed choices for H.264 (`--codec h264` and `.mkv`), each at QP 18 unless `--qp` or `--crf` is given. `--tune` goes with `--codec h264` or `.mkv`. Light web is `--crf 23`.
- `pcod encode` and `pcod frames` take `--qp`, 18 by default, and `--crf` instead of it.
- `ExportOptions::default()` is H.265 at QP 18; set `video: Codec::H264` and `qp: None` for H.264 at `crf`.

## v5.3.10 — 2026-12-14

### Added

- `pcod convert --codec hevc` writes H.265 into a `.mp4` or `.mov` on the GPU: Main profile, 8-bit 4:2:0, SDR BT.709, tagged `hvc1`, with every convert option. `--qp` (0 to 51, 20 by default) sets the same QP on every frame; `--crf` with `--qp` is refused. Where no GPU HEVC encoder is found it writes H.264 at that QP and says why.
- `ExportOptions` and `JoinOptions` take `qp`: an exact QP on I, P and B frames alike, on the GPU and the CPU.

## v5.3.9 — 2026-12-14

### Changed

- Every integration test builds into one test binary, and tests build in the dev profile with line numbers kept. `.config/tests.toml` lists the VA-API suites and the paths whose change needs no test run; `bin/gate --lint` runs only fmt and clippy.

## v5.3.8 — 2026-12-12

### Changed

- The PNG header reader refuses a bad header directly, with the same checks and messages.

## v5.3.7 — 2026-12-06

### Changed

- The fuzz workspace's lockfile names the current crate version.

## v5.3.6 — 2026-12-05

### Changed

- On AMD's radeonsi VA-API driver, VP9 decodes on the CPU when the route is left to pito-codecs, since it reads faster there; the pick says why. Asking for the GPU by name still decodes on the card, and other codecs and drivers keep the GPU first.

## v5.3.5 — 2026-12-02

### Changed

- The README measures the export with captions through Splicer's own export, with the load noted beside the numbers.
- `bin/smoke` expects a bare `pcod` to list its commands and exit 0.

## v5.3.4 — 2026-11-29

### Changed

- The 268,435,456-pixel limit on a video's picture now lives in the library, so every app that links pito-codecs gets it, not only `pcod`. `media::decode_video`, `media::decode_video_gpu`, `media::first_frame`, `media::frames_at`, `media::Stills`, export and join refuse an MP4 or MKV whose video track claims a larger picture before any frame is allocated, on the CPU and the GPU routes alike: `video: 32768x32768 is larger than 268435456 pixels`. `media::check_size` and `media::MAX_PIXELS` are public, and `pcod` reports the library's refusal.

## v5.3.3 — 2026-11-29

### Changed

- `gif::decode` now refuses an animation of too many pixels over all its frames before it decodes any of them, and the refusal names the frame count and size, as WebP's does: `GIF: 5 frames of 16384x16384 are more than 1073741824 pixels`. It is the new `gif::Error::Animation`.

## v5.3.2 — 2026-11-29

### Changed

A file whose header asks for an absurd amount of memory is now refused, or held to what the file really holds:

- WebP takes at most 268,435,456 pixels (16384x16384), the same limit as PNG, JPEG and GIF, checked from the header before any picture is allocated, still or animated: `WebP: 16777216x16777216 is larger than 268435456 pixels`.
- `webp::decode_animation` and `gif::decode`, which keep every frame in memory, refuse an animation of more than 1,073,741,824 pixels over all its frames. `webp::AnimDecoder` and `gif::Decoder` read one frame at a time and have no such limit.
- FLAC refuses a metadata block longer than what is left of the file, before allocating it.
- MP3 no longer sets memory aside for the frame count a VBR tag claims when the file is too short to hold it.
- WAV takes at most 64 channels, the same limit as raw PCM inside MP4 and MKV.
- `pcod` refuses to convert, join, compare or take a range of stills from a video whose picture, as its container states it or as it would be shown or written, is over 268,435,456 pixels: `video: 65535x65535 is larger than 268435456 pixels`.

### Fixed

- `mp3::vbr_tag` returns nothing for a frame header that is not valid, where one with the reserved sample rate made it panic.

### Added

- Fuzz targets for WebP, GIF, AV1, FLAC, MP3, AC-3 and ALAC, so every decoder has one.

## v5.3.1 — 2026-11-29

### Added

- `Video::exact_times()` and `GpuVideo::exact_times()` give each frame from `decode_video` and `decode_video_gpu` its exact presentation time: `pts` in the video track's own ticks, with the track's `time_base`, counted from the file's start like every time in the media front. A player of a variable-rate file (screen and phone recordings) can place each picture by its own time with no second pass over the container. Without the call, `pts` is still the picture's number at the average frame rate. `VideoFrame::time_base()` joins `VideoFrame::pts()`.

## v5.3.0 — 2026-11-22

### Added

- `pcod <in> <out> --declick [light|medium|strong]` softens mouth clicks, tongue smacks and lip pops in speech, in pure Rust with no ffmpeg: it finds spikes of 1 to 6 ms that stand well above the track's own high-passed level around them (medium by default; light asks for 20 dB over the surroundings, medium 14, strong 9), turns down only a lone transient (a plosive, a fricative, a pitch pulse or a word's onset has loud neighbours and is left as it was, a click just before an onset is repaired and the onset kept) and repairs each by interpolating across it: the waveform's own period where the voice is periodic, a linear-prediction fill with matched level elsewhere. Every sample outside a repair is unchanged and a clean track comes out sample for sample. It works on a video's audio (the video copied untouched, as `--loudness` does), a WAV or an Opus, picks the audio stream with `--track`, chains with `--loudness` (de-click first, then level) and prints how many clicks it repaired, in `--json` too; `--declick-list` adds each click's time and level. `pito_codecs::filter::declick` is the same filter for apps.
- `pcod compare <a> <b>` measures how far two videos or folders of PNG frames drift, with no ffmpeg psnr or ssim filter and no script: frame by frame in step on the CPU, it prints the frames compared and how many are identical, the PSNR over all frames (of the mean squared error; the worst frame's PSNR with its time; `identical` when nothing differs), the mean and largest absolute difference per channel on 0 to 255, and the share of pixels off by more than `--tolerance` (2). `--worst N` lists the worst frames with their times, `--diff DIR` writes an amplified PNG of where each differs (black where equal), `--from`/`--to` window both sides, `--fps` gives a folder's rate and `--json` prints it all as one object. A size mismatch is refused in one line naming both sizes; unequal frame counts are said and the shorter run compared. Exit 0 when compared, 1 refused, 2 a wrong command line; audio is not compared.
- `pcod --progress SPEC` draws a progress bar over a video while it encodes, on `pcod convert` and `pcod frames`: `bar` is a line along one edge (`position=top|bottom|left|right`, left and right filling bottom to top) and `contour` runs around the frame's edge and fills the whole loop (`start=tl|tr|br|bl`, `direction=cw|ccw`), with `thickness` in pixels or as a share of the short side (0.6% of the height by default), one colour or 2 to 4 for a gradient along the filled part (`blue-purple-pink` is a preset), and a track colour and opacity for the unfilled part (a dark track at 60%). The fill is linear with the frame's time, empty at the first frame and full at the last, and counted over a `--from`/`--to` window. The GPU draws it on the GPU route, the CPU elsewhere; the audio is untouched.
- `pito_codecs::filter::ProgressBar` is the same filter for apps: `strokes`, `layer` (a full-frame RGBA for `HwEncoder::encode_gpu_over`) and `draw` (on a YUV `Frame`).

## v5.2.0 — 2026-11-21

### Added

- `pcod frames --audio-copy FILE` muxes the first audio track of an MP4, MOV or MKV into the new MP4 as it is, with no re-encode, so a short drawn over a finished film keeps the film's loudness and true peak bit for bit; cut to the video's length, a shorter track just ends. It refuses `--audio`, `--loudness` and a codec an MP4 can't carry.
- `GpuFrame::warm_dmabuf_pool(separate_layers)` exports every surface of a frame's decode pool once and closes the descriptors, from any thread, so an app can pay a driver's first-export cost on its decode thread and not on its drawing thread. Cause of the 9 ms on a pool's second surface: not in pito-codecs. Headless, `vaSyncSurface` returns in 0.1 to 0.8 ms and `vaExportSurfaceHandle` takes 4 to 33 µs for every surface of a pool at 352x240 and 1280x720, so the 9 ms is driver-side work that only shows beside the app's own Vulkan device, which this repo cannot reproduce; the warm call moves it off the drawing thread.

## v5.1.3 — 2026-11-20

### Added

- `pcod skill install`, `pcod skill status` and `pcod skill uninstall` put the pcod skill where Claude Code and other agents read it, say whether it is installed and matches this pcod, and remove it; the install scripts call them.

### Changed

- The pcod skill matches the command line again: every command, flag, default and refusal in it was checked against pcod's help and run, and a test fails when the skill and pcod drift apart.

## v5.1.2 — 2026-11-19

### Changed

- `pcod` with no arguments prints a summary instead of clap's error: `pcod <version>: <what it does>`, then one line per command with its arguments in one column and what it does in the next, and exits 0, as the other PITO MD command lines do. `pcod --help` and `pcod <command> --help` keep the full help, and `pcod <input> <output>` converts as before.

## v5.1.1 — 2026-11-18

### Changed

- PNG no longer lags the `png` crate: on a 3840x2160 RGBA picture at 8 bits (mostly flat) `Fast` writes at 3,600 MP/s against 156 before (`png` 0.18.1: 570) and `Balanced` at 163 against 22 (`png`: 38) in a file 34% smaller than before and 1.7% smaller than `png`'s default, and files read back at 0.72 to 1.38 times the `png` crate's speed against 0.53 to 0.94 before (the 0.72 is a noisy file `png` wrote, where reading is all inflate); at 16 bits `Fast` goes from 69 to 2,236 MP/s, `Balanced` from 11 to 157 in a file 1.1% smaller than `png`'s, and reads run at 0.9 to 1.26 times `png`'s speed. The work is cut into pieces compressed on every core, with the same bytes at any thread count, and rows are unfiltered as they are inflated; on one thread `Balanced` still writes at half the `png` crate's speed. Measured at a 1-minute load of 27 to 43 with the runs interleaved; `cargo run --release --example png_speed` and `bench --only png` repeat it.

- Every release carries `pcod-<tag>-macos-arm64.tar.gz` for Apple Silicon, built, signed with a Developer ID and notarized on a Mac, with the Linux archive's contents; v5.1.0 has it. The README and the install guide give its install lines and no longer call the macOS build untested, and the GPU guide says what VideoToolbox ran on an Apple M1 Max.

## v5.1.0 — 2026-11-18

### Added

- pito-codecs can replace the `png`, `image`, `zune-jpeg`, `hound`, `lewton` and `ebur128` crates as library calls, each behind its own feature with no outside crate: `png`, `jpeg`, `wav`, `vorbis`, `loudness` and `image`. The guide "Replacing png, image, zune-jpeg, hound, lewton and ebur128" lists every call beside its replacement, with the tests behind each and what stays impossible.
- PNG at 16 bits: `png::Decoder::decode_picture(bytes, Transform)` returns a `Picture` in the file's own colour type and depth (`Transform::Expand`, `Normalize8` or `Identity`, as the `png` crate's transformations), `decode_slice` fills a buffer you own, `png::output` sizes it, and `png::metadata` reads `sRGB`, `gAMA`, `cHRM`, `pHYs`, the palette, `tRNS` and `tEXt`, `zTXt` and `iTXt`. `png::encode_picture(&Picture, &Options)` writes grey, grey-alpha, RGB and RGBA at 8 or 16 bits with those chunks and a `Fast`, `Balanced` or `High` compression level. All three transforms equal the `png` 0.18 reader's output bit for bit on 44 files.
- `vorbis::Stream` reads Ogg Vorbis over any `Read + Seek` or over bytes, giving the rate, the channels and blocks of interleaved `f32` samples, trimmed by the granule positions, with `rewind()` to start again from the top and `total_frames()` up front.
- `media::wav::Writer` writes WAV streamed in 8, 16, 24 and 32-bit integers and 32-bit float, from `f32` or integer samples, to any `Write + Seek` or a file; `wav::encode` writes a whole `AudioBuffer`. `wav::Reader` reads over any `Read + Seek` and gives integer samples with `read_ints`.
- `loudness::LoudnessMeter` takes interleaved `f32` slices with `add`, and with `.windows()?` reads the momentary, short-term and any 1 to 3000 ms loudness at any frame, and the sample and true peak of each channel. `LoudnessMeter::ebur128(rate, channels)` reads exactly as the `ebur128` crate does: its 48-coefficient true-peak interpolator (the peaks are bit for bit its), the loudness range from short-term blocks every second, four channels weighed left, right, surround, surround, and the momentary, short-term, window, integrated and range readings and the relative threshold within 1e-6 LU. `LoudnessMeter::new` keeps the reading pcod uses.
- `image::{open, decode, dimensions, sniff, encode, save}` open and write PNG and JPEG by their bytes, and `media::Rgba` has `from_raw`, `pixel`, `put`, `crop` and `replace`.
- `jpeg::decode_into` decodes into a buffer you own.
- Fuzz targets for the PNG, JPEG, Vorbis stream, WAV and loudness entry points.

### Changed

- The JPEG decoder's inverse transform and colour conversion run AVX2 on x86-64, and a 1080p 4:2:0 frame decodes to RGBA in 6.2 ms, 17.95 ms before, against zune-jpeg's 6.3 ms on the same frame. Output is unchanged.
- The loudness meter lives in `loudness`; `filter::LoudnessMeter` is the same type, and `filter` turns on its parallel channel filter.
- The loudness meter computes the integrated loudness and the range from every gated block rather than a 0.01 LU histogram (up to 0.02 LU apart), and its momentary and short-term windows are 4 and 30 blocks of `(rate + 5) / 10` frames, as `ebur128`'s are; the true peak and the range of `LoudnessMeter::new` are as before, so `pcod loudness` and levelling read what they read.
- On a palette whose `tRNS` chunk is longer than its palette, the native decoders apply the first entries and output RGBA as the `png` crate does; `png::decode` still ignores such a chunk.

## v5.0.1 — 2026-11-13

### Fixed

- pito-codecs builds with `h264` and without `hevc` or `gpu`, such as `h264`, `aac` and `mp4` alone. Since v4.0.0 the H.264 encoder took its aspect ratio table from the HEVC parser, which those features leave out.

## v5.0.0 — 2026-11-13

### Fixed

- Opening a Matroska file and taking its first frame no longer reads the Cues, or a second SeekHead at the end of the file, and the first frame's reads stop at the end of the first cluster. The Cues are read the first time a seek or a still away from the start needs them, once per open file, and seeks and stills land where they did. A still at the start, exact or not, no longer reads them. `probe` keeps the exact end of the video, so durations are unchanged, but now reads only the last clusters before the Cues that hold the final 17 frames, the most a decoder can reorder, instead of the whole last group of pictures. It checks those clusters against the Info duration by the end of every track in them, so a film whose sound runs on more than a second past its picture no longer falls back to the Cues. On eight BluRay MKVs read over SMB, probe plus first frame read 57-98% fewer bytes past the first cluster (9.2 MB down to 192 KB on one), and probes, first frames, seeks and stills matched v4.0.1 byte for byte. On 66 MKVs over SMB, the probe read 195 MB past the first cluster in v4.0.1 and 57 MB now, read the Cues only for one whose Info duration runs 18.6 s past every track, and returned what v4.0.1 returned on all 66. A file whose SeekHead lists no Cues, or whose Cues are damaged, seeks as before; with damaged Cues the first frame is now the file's first frame, where v4.0.1 showed the frame the damaged index pointed at.
- A still or a frame decode at the start of a Matroska file checks only the head, not the whole probe, before it decodes.

### Changed

- **Breaking:** `mkv::Reader::cues` is a method, `cues()`, that reads the Cues on first call; it was a public field. Damage in the Cues no longer shows in `Reader::warnings`.

## v4.0.1 — 2026-11-08

### Fixed

- `pcod skill install|status|uninstall` writes pcod's agent skill, which ships inside the program, as real files into Claude Code's, Codex's, Pi's and other agents' skill folders, and replaces a link from the old install script; `skills/install-skill.sh` and `skills/install-skill.ps1` in the archives call it.

## v4.0.0 — 2026-11-08

### Added

- `pito_codecs::threads::set_below_normal(true)` makes every worker and encoder thread pito-codecs starts run at below-normal priority on Windows (`SetThreadPriority`); on Linux a new thread keeps its creator's nice offset. Off by default. Callers that run pito-codecs work on their own rayon pool call `threads::enter()` from its `start_handler`.
- `media_speed <file> xport` takes `QUEUE=1`: a second GPU encoder times a 352x240 frame every 16.7 ms during the export and reports how long other work waits behind it.

### Fixed

- A VA-API encode keeps one frame in flight instead of four, so other work on the card waits less behind an export. On a 90 s 4K60 HEVC overlay export on an RX 9060 XT, a small encode beside it waits 8.3 ms (p50, 10.2 ms p99) instead of 23.2 ms (24.2 ms p99), and the export takes 27.25 s instead of 26.92 s. That run was on a busy machine, and most of the gap is the probe's own extra encodes.
- A CPU H.264 export keeps the source's sample aspect ratio. It wrote 1:1, so a 1440x1080 HEVC source with a 4:3 sample aspect ratio came out displayed 4:3 instead of 16:9. The ratio is now in the SPS VUI and, when not square, in the container's `pasp` box.

### Changed

- **Breaking:** `h264::EncoderConfig` has a `sar: (u16, u16)` field, `(1, 1)` by default; a struct literal needs it or `..Default::default()`.

## v3.2.1 — 2026-11-05

Documentation only. No code changed, so the speed numbers and hardware results are v3.2.0's.

### Fixed

- The docs site's front page carries the README's speed numbers, AV1 decode, Vorbis and everything `pcod` does; it had stood still since before v3.2.0.
- The GPU routes in the README and the guide no longer say a Mac runs the suite before every release, or that decodes are compared with ffmpeg: VideoToolbox is type-checked and has not run on a Mac for this release. The GPU guide lists the AV1 decode routes.
- The README's note on checks says the tests run against recorded references, not ffmpeg.

## v3.2.0 — 2026-11-04

### Added

- `export_dmabufs` and `HwEncoder::encode_dmabuf` (Linux) take a frame as a dmabuf, with no readback: NV12 or 8-bit RGB (`DRM_FORMAT_ARGB8888`, `XRGB8888`, `ABGR8888`, `XBGR8888`) in any modifier the card imports, converted to NV12 on the GPU by VA-API's video processor and encoded in place. A `DmaImage` carries the fourcc, modifier, and each plane's fd, offset and pitch, and says how the caller's rendering is known to be finished (`DmaReady::Finished` or a sync file). A `DmaFrame` may carry a `readback`: when the import fails, the buffer is on another GPU, an overlay needs the CPU or the encoder is not VA-API, that frame and the rest read back through it and `Exported::reasons` says why. Existing callers of `export_frames` and `HwEncoder` compile unchanged.

### Fixed

- `Probe` reads an E-AC-3 track's first frame and reports what decode refuses as not native, naming why: enhanced coupling, a reduced sample rate (16 to 24 kHz) and a reserved bitstream id. A later frame that turns on enhanced coupling is still refused by decode. A track with no readable first frame stays native.
- The README's test note says what the tests do: they check against recorded references and never run ffmpeg. The README and the install guide point macOS at a source build, as Releases carry no macOS archive since v3.1.0.

## v3.1.0 — 2026-11-01

### Added

- `AudioStream::padded()` reports the silence a stream pads, lead and tail, as a `Padding` of frames at the stream's rate (with `lead_seconds()` and `tail_seconds()`): the lead where a track starts after the file does, the tail where a track's timeline runs past what its packets decode to. It counts the packets' frames itself (AAC, PCM, Opus, MP3, AC-3 and E-AC-3), once per stream.
- `Prefs::pad_audio` (on by default): off, `audio_stream` decodes exactly the packets' frames, with no silence at either end, so a caller can refuse or trim a padded track itself. `audio_mix_stream` keeps its tracks aligned and trims the mix's own ends.

### Fixed

- A track whose timeline declares far more than its packets hold (hours of lead or tail) no longer pads it in one allocation: the silence comes out a block at a time.

## v3.0.0 — 2026-10-26

### Changed

- pito-codecs never runs ffmpeg or ffprobe: not in the library, not in pcod, not in the tests, the bench or the build. The route that handed work to a user's own ffmpeg is gone, which is why this is a major release.
- Tests check against references recorded once from the reference tools themselves (x264, x265, libvpx, aom, SVT-AV1, rav1e, dav1d, FLAC, LAME, libopus, libvorbis, faac/faad, a52dec, libjpeg-turbo, libwebp and ImageMagick), pinned by version and checked by sha256.
- The README speed charts compare against one recorded ffmpeg run, named with its version and date.

### Fixed

- Smart-cut output from x264 and HEVC sources with more than one sample entry decodes correctly, with each entry's own parameter sets.
- MP4 decoding stops at the end of the edit list, so a trimmed remux no longer shows extra frames.
- A seek that falls exactly between two frames picks the earlier one, the same everywhere.
- QuickTime 24-bit and float PCM read every frame, whatever the sample table's layout.
- MKV duration is right for video with B-frames.
- A PNG whose transparency table is longer than its palette is read as libpng reads it.
- Opus decoding from the middle of a stream starts from a longer pre-roll, so its first samples match a whole decode.
- An MP4 with a single video sample gets a duration, so it can be joined.
- VP9 encodes are bit-identical on x86 and ARM: the AVX2 path no longer skipped the last tile of edge-clipped blocks.
- On the Mac, VideoToolbox bitrate and VBR encodes land on their average (constant bitrate at the average), instead of 60% under it.
- On Linux AMD GPUs (VA-API), bitrate and VBR encodes land on their average instead of up to twice over it.
## v2.1.0 — 2026-10-23

### Added

- `pcod filmstrip <video> <out.png|jpg|webp>` lays frames taken on a cadence (`--every 10s`) or a count (`--count 60`) into one strip, wrapped into a grid when long, with `--timecodes`, `--gap` and `--background`; 21 to 67 times faster than ffmpeg's thumbnail tiling on 10-minute 1080p and 4K files.
- `pcod stills` takes frames on a cadence over a whole video or a window (`--every 2s`, `--every 500ms`, or `--fps`) as PNG, JPEG or WebP with `--quality`, with `--crop W:H:X:Y` and `--hold <seconds>`, from a video or a folder of PNG frames.
- Still images: `pcod probe` reads PNG, JPEG, WebP and GIF; `pcod <in.png|jpg|webp> <out.webp>` writes a still WebP with `--quality`, `--lossless` and `--size`; `pcod <in.png> <out.png> --crop` crops one still.
- A GIF is an input like a video: probe it, convert it to H.264 (`--fps` resamples it, each frame held for its delay) or take its frames with `pcod stills`.
- JPEG encode (ported from the jpeg-encoder crate, with an AVX2 path) and JPEG decode (baseline and progressive, ported from zune-jpeg), applying the EXIF orientation.
- Vorbis audio decodes (ported from lewton) in Ogg, Matroska, WebM and MP4, within 1e-6 of ffmpeg per sample.
- `pcod synth` makes deterministic test media: a moving pattern with a frame counter and one audio track per `--audio` entry.
- `pcod <video> <out.s16|-> --track N --from T [--mono] [--rate R]` writes one audio track as raw 16-bit PCM to a file or stdout, and the library has the same call.
- `pcod <in.mp4> <out.mp4> --no-audio` copies the video without its audio; `--add-audio <bed.wav> --title Voice,Music` adds a titled second AAC track.
- A-law and mu-law audio decode; `pcod loudness --json` reports the sample peak and the duration; `pcod frames` takes `--force`.

### Changed

- The CPU H.264 encoder writes the source's colour description in the stream.
- A 5.1 source mixed to mono now matches ffmpeg's `-ac 1`, 7.7 dB lower than before.

### Fixed

- Vorbis, Opus, AC-3 and MP3 in Matroska and WebM start and end on ffmpeg's exact samples (Opus in MKV no longer decodes longer than ffmpeg's).
- A filmstrip tile whose stream size disagrees with its container is scaled down whole, never cropped.

## v2.0.0 — 2026-10-23

### Added

- VP9 streams whose container carries no colour take the colour space and range from their keyframe header, on the CPU and GPU routes.
- FLAC and ALAC decode, bit-exact, in bare .flac, MP4/M4A and Matroska, through the media front and pcod (FLAC at 1.6 to 1.9 times the speed of `flac -d`).
- `pcod <in> <out> --from S --to E` cuts MP4, MOV, MKV and WebM by smart cut (whole GOPs copied, only the edges re-encoded, frame-exact), and takes a window for GIF, WebP and PNG-folder outputs too; a WebM with alpha keeps its alpha.
- `pcod stills <video> --from S --to E [--fps N] --out <dir>` writes every frame of a range (or the nearest frame per slot) as numbered PNGs in one decode pass.
- `pcod` writes Ogg Opus (`.opus`, `.ogg`) from 16 kbps up and reads it back; `pito_codecs::opus::enc::OggWriter` streams it from the crate.
- `pcod spectrum <in> <out.png>` draws a spectrogram with frequency, time and dB scales.
- Bare WAV and MP3 files decode through `audio_pcm`, `audio_pcm_range` and `audio_mix`.

### Changed

- The README says plainly that the NVIDIA paths (NVENC) are built and unit-tested but untested on NVIDIA hardware here, and how the CPU H.264 and VP9 encoders measure against x264 and libvpx; contributions are welcome.
- `pcod --loudness` without `--linear` converges on its target, and says in one line when the true-peak ceiling keeps it from getting there.
- **Breaking:** the ffmpeg route is gone. Every file is read by pito-codecs' own code, and what it can't read is refused by name when it opens ("MPEG-TS files are not supported", "10-bit 4:2:2 H.264 video is not supported", "Vorbis audio is not supported"). The route's preferences and enum variants are removed, `AudioTrack` gained `bits`, and a `Probe` can no longer be built as a literal outside the crate.
- `pcod probe --json` names a video variant it can't decode.
- Join and export copy a stream they never need to decode, such as 10-bit 4:2:2 H.264, instead of refusing it, and an export with an audio track nothing decodes is refused before any work.

### Fixed

- Short Matroska and WebM files probe at their exact frame rate, so `pcod join` copies parts made at the same rate instead of re-encoding them.
- `--from/--to`: GIF and WebP windows no longer round-trip through an MP4, a stream that ends before its probed length no longer repeats its last frame, stills ranges of an alpha WebM keep the alpha, and the `--json` manifest names what really encoded a cut's edges.
- GPU smart cuts carry the source's sample aspect ratio and colour tags into re-encoded HEVC and H.264 edges.
- VP9 encode no longer fails on widths that aren't a multiple of 64 (1080x1920 portrait, 1080x1080 and the like); geometry errors are reported in one line instead of a caught assertion.
- H.264 encode rate control gives the same output on every run, keeps the QP at 51 or below, and clamps bitrates to their caps.
- PNG decode checks chunk CRCs; a failed VP9 alpha packet no longer holds back or corrupts the colour frames; the AV1 decoder no longer overflows on a truncated sequence header.
- FLAC in MP4 at 96 kHz probes at 96 kHz, FLAC and ALAC in Matroska end without trailing silence, and ALAC from ffmpeg decodes.
- An exact still of an alpha WebM shows the frame on screen at that time.

## v1.16.3 — 2026-10-19

### Added

- WAV files in RF64 and BW64 (the 64-bit forms for files over 4 GB) are read like plain WAV.
- `pcod probe --json` reports a WAV's sample format as `audio_bits` and `audio_float`, and the text probe shows the bit depth.

### Fixed

- `pcod probe` on an audio-only file (a WAV, for one) no longer fails with "the video stream has no width and height": the video fields are null and the audio is filled in, and the text probe names the real container instead of always saying MP4.
- The README charts carry the measured values, so every label and ratio comes straight from the measurement.

### Changed

- `--fps` help and the pcod guide name 47.952 among the decimals read as exact NTSC rates (48000/1001).
- The repository carries no Python: the fuzz seed script is plain shell and the bench tooling is Rust.

## v1.16.2 — 2026-10-19

### Added

- `pcod --fps` takes a ratio such as `24000/1001` or a decimal, as `pcod frames` does, and both read `23.976`, `29.97` and `59.94` as the exact `24000/1001`, `30000/1001` and `60000/1001`, so a 23.976 film never drifts against its 48 kHz audio.

### Fixed

- Converted files no longer play their audio about 21 ms late (7 ms for Opus in WebM): MP4 copies keep the AAC priming trim, MKV sources' delay carries into MP4, and MKV and WebM outputs place the priming the way ffmpeg and browsers expect.
- MP4s written by pcod report their exact duration instead of one rounded to the millisecond.

## v1.16.1 — 2026-10-19

### Changed

- `pcod frames` encodes levelled audio (`--loudness`) at 320 kbps AAC by default, so dense mixes keep their loudness under the true-peak ceiling; 192 kbps stays the default without levelling.
- Levelling lands the encoded true peak within about 0.1 dB of the ceiling instead of stopping at the first trial under it, so loud masters keep more of their level.

## v1.16.0 — 2026-10-19

### Added

- `h264::Encoder::memory(width, height, threads)` estimates the CPU H.264 encoder's peak memory for a picture size.

### Changed

- The CPU H.264 encoder keeps at most 1 GiB of pictures in flight, so very large frames no longer take one frame per core: a 6344x3968 encode runs 6 frame threads, and 1080p and 4K encode as fast as before.
- `pcod frames` sizes its PNG decoders to 1 GiB (three at 6K), and refuses in one line, before encoding, when its memory estimate is over the process's address-space limit. 586 frames of 6K PNGs at CRF 14 on the CPU now peak at 3.75 GB instead of over 8 GB, flat in the frame count, at the same speed.
- Checks and releases run on the maintainer's machines; the repository runs no GitHub Actions.

### Fixed

- The GIF encoder no longer overflows an integer on a frame where nothing changed, in builds with overflow checks.

## v1.15.1 — 2026-10-19

### Fixed

- `--loudness` with `--true-peak` now holds the ceiling in the encoded AAC of a dense mix with sharp transients: the trial encode lowers the limiter up to eight times instead of twice (a film score came out at -0.68 dBTP for a -1 ceiling). pcod refuses to write an output whose encoded audio still peaks over the ceiling, and `pcod frames` prints the trial encode's loudness.

## v1.15.0 — 2026-10-18

### Added

- `pcod loudness <file>` measures an audio track per EBU R128 and ITU-R BS.1770-4: integrated loudness, loudness range, true peak, sample peak, and the short-term and momentary maxima, with `--json`. It reads the track at its own rate and channels and agrees with ffmpeg's ebur128 to 0.1.
- `--linear` keeps the dynamics when levelling: the gain to the target, then the true-peak limiter on the peaks alone, without raising the gain to make up what the limiter takes (the result can land under the target).
- `pcod frames` takes `--loudness`, `--true-peak`, `--linear` and `--audio-bitrate`. The ceiling holds for the AAC in the MP4, not just for the WAV: pcod encodes a trial, lowers the limiter until the decoded AAC stays under the ceiling, and prints the MP4's loudness.
- WAV, bare MP3 and audio-only M4A, MKA and WebM files are read as inputs, so `pcod in.wav out.wav --loudness -14` works.
- Library: `meter_loudness`, `level_pcm`, `level_with`, `plan_level_styled` and `LevelStyle`.

### Changed

- A re-encoded conversion with `--loudness` checks the true peak after a trial AAC or Opus encode, so the encoded audio stays under the ceiling.
- The README's install lines fetch the latest release.

## v1.14.3 — 2026-10-17

### Fixed

- VP9 stills and frames from an MP4 whose colour tags sit only in its vpcC box now use the file's colour matrix and range on the graphics card and the processor, so they no longer come out with shifted colours; tagged VP9 in MKV and WebM now follows its colour tags on the processor too.

## v1.14.2 — 2026-10-17

### Fixed

- AV1 stills decoded on the graphics card now use the colour matrix the stream declares, so they match the processor's stills exactly (a BT.601 file at 1080p was converted as BT.709 before). Keyframe stills on the card use the stream's colours for every codec.
- The first page of AV1 exact stills is fast again: it starts on one graphics-card decoder and the processor while the other card decoders open in the background (first page about 136 ms, was 181-203 ms); later pages keep the four-decoder speed.

## v1.14.1 — 2026-10-16

### Changed

- Exact stills of an AV1 video decode on the GPU in every worker, where only the first one did before: six pages of four exact stills from a 1080p AV1 file take 2.4 s instead of 3.2 s on an AMD card, with the same pictures.
- Exact stills and export pre-roll skip AV1 frames that no other frame references, as they already did for H.264 and HEVC.

## v1.14.0 — 2026-10-16

### Added

- An `audio` feature: `default-features = false, features = ["audio", "mp3", "opus"]` builds probing and audio decoding (`audio_pcm_range`, `audio_stream`) without any video decoder, GPU code or filters.
- `mp3::decode_file` decodes a bare .mp3 file gapless: ID3 and APE tags are skipped and the encoder delay and padding from its LAME or Xing header are trimmed, matching ffmpeg sample for sample. `mp3::vbr_tag` reads that header.

### Changed

- A decode set to the CPU, and every audio decode, no longer opens a GPU device to look for decoders.

## v1.13.0 — 2026-10-16

### Added

- `pcod <video> <out.wav>` writes a video's audio (AAC, Opus, MP3, AC-3, E-AC-3 or PCM) as a 16-bit PCM WAV: `--from` and `--to` cut a range (seconds or m:ss), `--mono` writes one channel, `--rate 44100|48000` resamples, and `--loudness` levels the range like the other outputs.
- The library can measure and level a range of a track at any rate and channel count (`AudioSpan`, `decode_audio_span`, `plan_level_span`).

## v1.12.1 — 2026-10-16

### Fixed

- MP4 files with B-frames no longer show one frame twice in players that read them at a constant rate: every sample keeps its own duration, and the edit list carries the start shift, as ffmpeg's own MP4 writer does.

## v1.12.0 — 2026-10-16

### Added

- `pcod <input> <output>` converts a video, or a folder of PNG frames, by the output's extension: MP4, MOV and MKV get H.264 and AAC, WebM gets VP9 and Opus with alpha kept, GIF and WebP loop and keep alpha. It takes pconv's options (`--profile fast|balanced|best`, `--size`, `--fps`, `--crf`, `--qp`, `--tune`, `--loudness`, `--true-peak`, `--audio-bitrate`, `--force`, `--json`, `--no-progress`) with no ffmpeg anywhere, converts BT.601, full-range and untagged sources to tagged BT.709, applies rotation and pixel aspect, and resizes in linear light.
- `pcod join` joins clips by stream copy when they match and by a letterboxed re-encode when they don't, saying which and why.
- `--loudness LUFS|youtube` levels the audio in two EBU R128 passes and copies the video untouched; the loudness before and after is printed.
- `pcod probe --json`, `pcod profiles`, a `--json` manifest with each file's sha256, and a one-line progress bar on a terminal.
- Against pconv 1.0.1 on a 30 s 1080p clip: GIF 4.9 s against 17.4 s at the same size, WebP 6.3 s against 8.2 s, WebM 19.9 s against 22.2 s and 13% smaller, the GPU profile 2.3 s against 2.8 s. The CPU H.264 profiles take 1.3 to 1.4 times as long as x264 and make larger files at higher quality.

## v1.11.0 — 2026-10-16

### Added

- AV1 decode. AV1 in MP4, MKV and WebM probes, shows its first frame, takes stills and decodes on the graphics card through VA-API (8 and 10-bit, film grain), and on the processor everywhere else with a decoder ported from rav1d; every frame of the test streams matches dav1d bit for bit. A 1080p first frame takes 26 to 71 ms on the card and 38 to 46 ms on the processor, against 89 to 119 ms through ffmpeg with dav1d. VideoToolbox (Apple M3 and later) and Media Foundation decode AV1 too, built but untested on that hardware.
- VP9 with alpha in WebM, written and read the way libvpx does it, so transparent web video made here plays in browsers and ffmpeg, and transparent WebM from elsewhere opens with its alpha: `export_rgba` and `decode_alpha`.
- `media::join` joins clips in order: a stream copy when every clip matches the first, otherwise a re-encode to the first clip's size and rate that letterboxes other shapes and gives silent clips silence.
- `media::level` levels a file's audio to a loudness target (EBU R128, two passes, a true-peak limiter when gain alone would clip), copying the video untouched; `plan_level` and `Leveler` do the same inside an export.
- Linear-light Lanczos resize with premultiplied alpha (`filter::Light::Linear`), so downscaled pictures keep their brightness and transparent edges get no dark fringes.

### Changed

- GIFs store only the part of each frame that changed beyond a small noise tolerance and redraw the whole frame on a slow fade or pan; Sierra-2-4A dithering. Animated WebP stores lossy frames as changed sub-rectangles too, up to a fifth smaller.
- The AAC encoder shapes its noise with TNS only where it helps, so levelled audio no longer overshoots its true-peak ceiling.

## v1.10.0 — 2026-10-16

### Added

- `pcod stills` takes N evenly spaced stills of a video, or stills at given times, at a height, and writes them as PNGs and/or one contact sheet (rows by columns, with padding); `--json` lists each still's time, size and path. A 24-still sheet of a 10-minute 1080p file takes about 0.6 s, where ffmpeg's tile filter takes about 6 s.
- `png::encode` writes an RGB PNG, with a fast deflate ported from fdeflate.

## v1.9.0 — 2026-10-15

### Added

- `Stills::keep(n)` caps how many decoders a stills handle runs and keeps, and `Stills::trim()` drops the kept ones, so an app can trade a little speed for much less memory: keeping 4 decoders halves the peak memory of a 1080p file's stills, and 27 stills then take 22 ms instead of 11 ms.

## v1.8.0 — 2026-10-15

### Changed

- Smart cuts are faster when two cut points fall in one GOP, as they do when silences are cut out: both share one decode from the keyframe. On the GPU, 40 cuts of a 1080p H.264 file take 4.3 s instead of 6.2 s, and an edit of 46 pieces with the gaps between them removed 6.4 s instead of 9.6 s, every frame unchanged.

## v1.7.0 — 2026-10-15

### Added

- `Stills`: open a file once with `Stills::open(path, height, prefs)`, then ask for stills again and again with `frames(times, seek, each)`; it keeps its decoders between calls and hands each still over as soon as it is decoded. A 24-still filmstrip of a 1080p file takes 11 ms instead of 23 ms through separate calls (17 ms instead of 30 ms from MKV), with every still identical.

### Changed

- Exact stills skip the pictures before each target that nothing refers to and that can't be shown: 6 exact stills of a 1080p file take 310 ms instead of 520 ms.

### Fixed

- An MKV audio track stored minutes away from its video, as some remuxes leave it, now seeks by its own timestamps: reading 2 s of such a track an hour in takes 4 to 6 ms instead of up to 1.9 s.

## v1.6.1 — 2026-10-15

### Changed

- The README shows 1.6.0's faster seeks and smart cuts, re-measured run by run against 1.4.2 on a quieter machine: opening a file 10.5 s in takes 30 to 40 ms on the GPU instead of 44 to 52 ms, and 40 short cuts take 4.6 s instead of 5.9 s on the GPU for an H.264 source and 4.8 s instead of 6.9 s for HEVC (5.2 and 7.5 s on the CPU, from 5.7 and 8.7 s), every frame unchanged.

## v1.6.0 — 2026-10-15

### Changed

- Smart cuts and seeks no longer decode the pictures between the keyframe and the cut point that nothing else uses, on the GPU and the CPU: 40 cuts of a 1080p file with B-frames take 6.1 s instead of 7.7 s on the GPU (HEVC source 4.8 s instead of 6.9 s), with every frame unchanged.
- The GPU HEVC encoder no longer writes frame-rate timing into its stream headers, so no driver can misread it; the frame rate still reaches the driver and the container.

### Fixed

- An MP4 or Matroska file of very small audio frames, such as long stretches of silent AAC, now reads every frame instead of being cut short or refused.

## v1.5.0 — 2026-10-15

### Added

- `gpu::EncoderConfig` has `sar` and `color`, and there is a public `gpu::Color`: struct literals that don't end in `..Default::default()` need the two new fields.

### Changed

- The first frame on the card comes out as soon as it is decoded: 1440p first frame on the GPU 3.5 ms for H.264 and 3.2 ms for HEVC, 1080p GPU playback's first frame about twice as fast.
- A GPU export runs on its own VA-API display, so it no longer shares a driver lock with playback in the same app.
- A GPU smart cut builds one encoder and one decoder per worker for the whole export instead of new ones for every cut.
- Frames read back from the card are reused instead of allocated anew, and their copy runs on the shared thread pool.
- README speed numbers come from the 2026-10-15 run.

### Fixed

- Frames re-encoded on the card around a cut carry the source's aspect ratio and colour tags, so they match the copied frames.
- A stuck GPU job returns an error after 5 seconds instead of hanging the app.
- Malformed H.264 and HEVC parameter sets and slice headers are refused instead of overflowing.
- A crafted MKV or fragmented MP4 can no longer make the readers load the whole file or allocate many times its size.

## v1.4.2 — 2026-10-15

### Fixed

- H.264 encodes on AMD and other Mesa graphics cards no longer hang at 59.94 fps and similar rates (4K among the sizes hit): the stream's header leaves the frame rate to the container, which Mesa's header reader handles.

## v1.4.1 — 2026-10-15

### Changed

- Listing an MKV's keyframes reads its Cues instead of the whole file, with the same list: a 4.2 GB file on a network share answers in about half a second instead of 35 s. Files without complete Cues are still read in full.

## v1.4.0 — 2026-10-15

### Added

- The README shows the PITO MD wordmark at its Licence section.

### Changed

- An MKV or WebM file opens for video from its headers and Cues instead of reading every cluster: a 4.4 GB file on a network share shows its first frame in about 110 ms, reading 6.3 MB, and callers opening the same file at once share one read.
- Media times count from the file's start, and `Probe` carries that start, so a stream that starts late lines up with the others.

### Fixed

- VP9 sources export on the GPU through VA-API with or without an overlay; files whose frames keep several references used to fail with "no free VA-API surface for VP9".
- The `ac3` feature builds without `hevc`, `vp9`, `gif`, `webp` or `opus`.

## v1.3.0 — 2026-10-14

### Added

- AC-3 and E-AC-3 sound in MKV and MP4 decodes natively, ported from oxideav-ac3.
- MP3, MP2 and MP1 sound in MKV, MP4 and MOV decodes natively, ported from minimp3.
- VP9 sources export to VP9 in MP4 with smart cuts: the middles are copied and only the frames before each piece's first keyframe are encoded.
- `pcod frames` turns a folder of PNG frames and an optional WAV into an H.264 and AAC MP4 with faststart, tagged BT.709.
- PNG decode, ported from zune-png, and a WAV reader.
- On VA-API with Mesa, an export with an overlay stays on the GPU: decoded, overlaid by a video-processing blend and encoded without a copy to system memory.
- Every Release carries a docs bundle for the PITO MD docs site, with guides and a generated command reference.

### Changed

- The brand now reads PITO MD.
- A caption or watermark layer costs what its painted area costs: about 1 ms per change at 1080p instead of 12 ms or more, with the same output.
- Exports decode on the GPU whenever they encode on the GPU, smart-cut edges included.
- VA-API frame readback waits until a frame is no longer a reference, so it no longer holds up decoding.
- The README shows a section, a chart and a picture per feature.
- `Codec` gains `Mp3`, `Ac3` and `Eac3`, and `CodecConfig` gains `Vp9`, so code that matches them exhaustively needs new arms.

### Fixed

- `export_frames` stops after `Canvas.frames` frames instead of running until the frame callback ends.

## v1.2.1 — 2026-10-12

### Fixed

- An audio range or stream from an MKV PCM track starts on the right sample: a block whose millisecond timestamp rounds to the start could make the seek land after it and shift the range by up to one block.

## v1.2.0 — 2026-10-12

Exports from the app's own frames at any size, a public blend without copies, export progress that follows real work, GPU stills about 3x faster, and the audit's second hardening wave.

### Added

- `export_frames` writes caller-made frames at their own size and frame rate to MP4, with the same GPU-first H.264 routing as `export` and premixed AAC sample-exact against the video.
- `Blender` is public: kept across frames with the same `Arc<Rgba>` overlay, it blends without copying it.

### Changed

- Export progress counts copied frames as they're written and encoded frames as they're encoded, then the final file pass, so it rises steadily to 1.0.
- GPU keyframe stills read the decoded VA-API picture directly instead of through the streaming staging path: time to first frame on the GPU about 3x faster (10.5 to 3.6 ms at 1440p in a same-run comparison).
- HEVC pictures above level 6.2's luma size (8192x4352) are refused, and VA-API builds only the tile boundaries it sends.

### Fixed

- MKV resync never rescans bytes it has scanned, so a damaged file can't make a seek take quadratic time; warnings are capped.
- MP4 sample tables are bounded by their chunk table and the file's bytes across tracks.
- `packet` on the MP4 and MKV readers looks samples up without indexing; H.264 slice-group maps are capped by the picture size; EBML floats of an odd size are ignored.

## v1.1.1 — 2026-10-12

Hardening for files from anywhere: malformed headers are refused instead of crashing or allocating without bound, and every parser is fuzzed on CI.

### Added

- `media::Pcm`, the PCM sample converter the readers use.
- Fuzzing on GitHub CI for the MP4 and MKV readers, probe, the H.264, HEVC and VP9 decoders, AAC, Opus and PCM: a short run on every push and a longer one nightly.

### Fixed

- H.264 crop offsets are checked without wrapping, so a picture is never sliced outside its planes; the HEVC conformance window always stays inside the picture.
- An indexed MKV open keeps at most 2^26 samples per track and no more samples than half the file's bytes; laced frames need at least one byte each.
- Fragmented MP4 runs of empty samples are bounded.

## v1.1.0 — 2026-10-12

One home for each shared public type. Every old path still compiles, marked deprecated.

### Added

- `media::length_prefixed_to_annexb`, `media::threads` and `mp4::AvcConfig::parameter_sets_annexb`, which `pcod` now uses instead of its own copies.

### Changed

- `Rgba`, `Rate` and `Bitstream` each live once in `media`. `filter::Rgba`, `webp::Rgba`, `h264::Rate`, `gpu::Rate`, `h264::Bitstream` and `gpu::Bitstream` are deprecated aliases of them, so existing code keeps compiling and values are interchangeable.
- `media::Rate` and `media::Bitstream` derive `Hash`, and `media::Rgba` has `stride()`.

## v1.0.5 — 2026-10-12

Recordings of 100 GB and more: memory that doesn't grow with the file, fast probes with or without Cues, and exports that use about a quarter of the memory.

### Added

- `audio_mix_stream` streams the mix of every audio track, with the same rules as `audio_mix`.

### Changed

- `probe` of an MKV without Cues reads its head and tail: milliseconds instead of a pass over the whole file. `Probe.frames` is `None` there too; `frame_count` gives the count.
- `keyframes` and `frame_count` read block headers in one sequential pass with bounded memory, and seeks in a Cue-less MKV bisect its clusters.
- The full MKV index the media front builds holds video blocks only, about half the memory.
- Exports write each re-encoded edge as it finishes, and a track mix streams in one-second steps, so a long export's peak memory stays near 0.2 GB.
- Audio reads use large sequential windows, at disk speed.

### Fixed

- An exported MP4's mvhd, tkhd, mdhd and edit-list durations reach the last frame's end; they could be two frames short.
- Every feature builds on its own.

## v1.0.4 — 2026-10-12

Exports of MKV recordings smart-cut, every join is exact, and probing a large MKV reads only its head.

### Added

- `frame_count` gives a file's exact frame count on demand.
- `Exported.reasons` says why a piece or a whole export was re-encoded instead of copied.

### Changed

- MKV sources smart-cut into MP4: the stream between cuts is copied, and only the frames around each cut are re-encoded.
- `probe` of an MKV with Cues reads its head, Cues, first blocks and last cluster instead of every block: a few milliseconds whatever the file size. `Probe.frames` is `None` there; `frame_count` gives the exact count.
- VA-API H.264 and HEVC refuse pictures below 352x240, which then run on the CPU: smaller ones faulted AMD's video engine.

### Fixed

- The ffmpeg route's join gives every part its exact duration, so a long edit can't drift; copied MKV parts start on the right frame, tiny parts open, and the audio mix trims to exact sample counts.
- A track mix ends on the video's last sample instead of up to one AAC frame past it, and reads MKV audio without ffmpeg.

## v1.0.3 — 2026-10-12

Long MKV recordings open, play audio and give stills without reading the whole file.

### Added

- `audio_stream` streams a track's audio in sample-aligned blocks from any start time, with the same resample and downmix as `audio_pcm_range`, from MP4 and MKV (PCM, AAC, Opus) or through ffmpeg.
- `frames_at_seek` with `Seek::Exact` gives the frame at the asked time, decoding forward from its keyframe; `Seek::Keyframe` keeps the fast keyframe still.
- `export_with_audio` takes the app's own premixed audio, one buffer per piece, and writes it as AAC, sample-exact against the video.
- `first_frame`, `frames_at` and filmstrips read MKV and WebM, seeking through their Cues.

### Changed

- Audio and stills open an MKV from its head (SeekHead, Tracks, Cues) instead of indexing every block: about 0.1 ms instead of hundreds of milliseconds to seconds on long recordings.

### Fixed

- A range that runs past the end of a track returns only the samples the track has, so a buffer shorter than asked means the track ended; before, it was padded with silence.

## v1.0.2 — 2026-10-12

Native audio from every container we read, and a simpler crate: about 7,200 lines fewer, with every output byte-identical to v1.0.1.

### Added

- MKV, WebM, MP4 and MOV audio in PCM (s16, s24, s32, f32, f64), AAC and Opus decodes natively through `audio_pcm`, `audio_pcm_range` and `audio_mix`.
- `AudioTrack::native`, `Probe::video_native` and `Probe::unsupported` say which streams a file holds that pito-codecs doesn't decode, by codec name.
- A Formats table in the README, with the formats it doesn't read.

### Changed

- The GPU routes parse H.264 and HEVC with the CPU decoders' own parameter sets, slices and DPB, including their overflow checks.
- The H.264, VP9, Opus and AAC encoders use their decoders' spec tables and helpers instead of copies; one CABAC table set serves H.264 and HEVC.
- One AVX2 check, one reader cache, one smart-cut plan, one route picker and one remux planner across the crate.

### Fixed

- AAC and Opus in MKV line up with the source to the sample (MKV's millisecond block times had put them up to 24 frames off).

## v1.0.1 — 2026-10-12

H.264, HEVC and VP9 decode speed-ups and MKV and WebM playback, with one benchmark run on this code behind every chart and number in the README.

### Added

- MKV and WebM play through `decode_video` and `decode_video_gpu`, on VA-API or the CPU.

### Changed

- VP9 decode: 8-bit streams decode into 8-bit planes, and motion vector candidates read their neighbours in place.
- VP9 decode: AVX2 loop filter specialised by width and direction, with its decisions per cell pair shared by U and V.
- VP9 VA-API decode starts each shown frame's read-back copy early.
- H.264 decode: inter prediction compiled per ISA, with one row wait per block.
- H.264 decode: spatial direct reads colocated motion only when it matters.
- HEVC: 10-bit output rows are copied as bytes on little-endian targets.
- bench: `--only` takes a full row id.
- README: every Speed chart comes before the table, and the README, CHANGELOG and SECURITY.md say what the code does today.

### Fixed

- VP9: a failing tile or loop-filter worker becomes an error, never a panic.
- VP9 lints clean on arm64 targets.

## v1.0.0 — 2026-10-11

Every format in the README's Status decodes and encodes, on Linux, Windows and macOS. Opus speech encoding (SILK and hybrid) is experimental.

### Added

- `pcod` is a real binary (behind the `cli` feature), released for Linux x86-64, Windows x86-64 and macOS on Apple Silicon, with SHA256SUMS, LICENSE, README and NOTICE in each archive.
- The Opus SILK encoder, experimental: it decodes clean in libopus but doesn't sound as good as libopus.
- An "Against ffmpeg" summary in the README, with every win and loss from one benchmark run.
- GPU playback through the media front: `decode_video_gpu` keeps VA-API frames on the GPU, scaled there, exported as DRM PRIME, with CPU frames when the route falls back.
- Ranged audio and a track mix in the media front: `audio_pcm_range` and `audio_mix`.
- VA-API VP9 decode, bit-exact against ffmpeg.
- WebP lossy (VP8) encode, and WebP lossless, alpha and animation encode.
- The Opus encoder's CELT pitch prefilter, tf analysis and spread decision.
- Filters: BGRA and BGRX, interpolated chroma, chroma siting, NEON kernels.
- CI on Linux x64 and arm64, Windows and macOS, with VideoToolbox running on the macOS runner, and a check that a tag matches the crate's version.

### Changed

- H.264 decode: AVX2 deblocking, motion compensation and weighted and bi-prediction into the planes.
- HEVC decode: AVX2 dequantisation, batched luma deblocking, CTB rows published in two parts and row-aligned slices decoded in parallel.
- H.264 encode: mbtree lookahead, graded scene cuts and calibrated CRF.
- Errors name the file they failed on, and every example and pcod print one line and exit 1 instead of panicking.
- Damaged MP4, MKV, AAC, Opus, Ogg, GIF and WebP input returns an error instead of panicking.
- H.264 encode: one slice per frame on frame threads with row-published references.
- VA-API encode: rate control starts with a full one-second buffer, and per-frame quality matches ffmpeg's VA-API encoders.
- VA-API read-back decode copies into host memory ahead of time, faster than ffmpeg at 1080p and 1440p.
- VP9 decode: AVX2 motion compensation, loop filter and inverse transforms, faster entropy decoding.
- The README's routes are the GPU, then our CPU code, with their fallbacks; INSPIRATION.md says why; the charts are drawn per unit with paired bars and a centred ratio chart.

### Fixed

- VideoToolbox outputs pictures in display order with the right timestamps.
- The GPU playback test expects GPU surfaces only on VA-API.
- WebP VP8 token counts.

## v0.1.2 — 2026-10-11

### Fixed

- The crate's version is 0.1.2, matching its tag, so `pcod --version` reports it. Otherwise the same as v0.1.1.

## v0.1.1 — 2026-10-11

### Changed

- The command line is `pcod`, and the README GIF shows it.
- Opus encode: VBR by default, 5 s chunks encoded in parallel and byte-identical to streaming, an Ogg writer.
- H.264 decode: macroblock state in a four-row ring, one colocated row lookup per macroblock.
- The bench has a `--quick` mode.

### Fixed

- Tests write shared media under per-process names, so parallel test processes don't race.
- Media Foundation and VideoToolbox refuse VP9 and Opus instead of failing to build.

## v0.1.0 — 2026-10-11

### Added

- The first release: H.264 and H.265 decode and encode on the CPU and through VA-API (H.265 encode on the GPU only), VP9 decode and a first VP9 encoder, AAC-LC, Opus decode and CELT encode, MP4/MOV and MKV/WebM, GIF, WebP decode, filters and a media front for apps.
