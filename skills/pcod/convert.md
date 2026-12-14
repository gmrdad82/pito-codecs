# Convert, cut, join

`pcod <input> <output>` (the same as `pcod convert <input> <output>`) reads a video, an animated GIF, a folder of PNG frames or a PNG, JPEG or WebP still, and writes what the output's extension names:

| Output | Writes |
| --- | --- |
| `mp4`, `mov` | H.265 at QP 18 (or H.264 with `--codec h264`) and AAC-LC 320k stereo 48 kHz; an AAC source is copied when nothing changes its audio |
| `mkv` | H.264 at QP 18 and AAC-LC 320k stereo 48 kHz |
| `webm` | VP9 and Opus 128k; alpha kept |
| `gif`, `webp` | animated, loops forever, no audio, 800 px wide at 12 fps or the source's where smaller |
| `wav`, `opus` (or `ogg`), `s16` (or `-`) | the audio alone, see [`audio.md`](audio.md) |
| still `webp`, `png` | one picture from a PNG, JPEG or WebP still, see [`stills.md`](stills.md) |

Video comes out limited-range BT.709, tagged so, with rotation and non-square pixels applied.

```sh
pcod clip.mp4 master.mp4
pcod clip.mp4 site.mp4 --crf 23
pcod clip.mp4 draft.mp4 --qp 24 --size 720p --fps 24
pcod clip.mp4 old-player.mp4 --codec h264
pcod clip.mp4 readme.gif --from 0 --to 3 --size 480 --fps 12
pcod clip.mp4 loop.webm --size 320
pcod loop.webm back.mp4
pcod readme.gif readme.mp4
```

## H.265 by default

- A `.mp4` or `.mov` is H.265 unless `--codec h264` is given: Main profile, 8-bit 4:2:0, SDR BT.709, tagged `hvc1`, so it plays in browsers and on YouTube.
- Quality is a constant QP of 18 on every frame, keyframes and the rest alike. `--qp N` (0 to 51) sets another. `--crf N` instead sets a constant QP one lower on keyframes and one higher on the rest. Giving both is a usage error.
- It encodes on the GPU (VA-API, NVENC, VideoToolbox). Where no GPU HEVC encoder is found (or the picture is too small for it) it writes H.264 on the GPU, then on the CPU, at the same QP, and a `note` says why.
- `--codec h264` writes H.264, also at QP 18 unless `--qp` or `--crf` is given. `--codec` with any other output is refused.
- A 4K export for YouTube: `pcod convert in.mp4 out.mp4 --size 2160p`.

## Profiles

`pcod profiles` prints them. `balanced` is the default. Profiles are speed choices for H.264 (`--codec h264` and `.mkv`); every one is QP 18 unless `--qp` or `--crf` is given.

- `fast`: H.264 on the GPU, on the CPU where no GPU encoder is found (a `note` says why). Knob: `--qp`; `--crf` with it is refused.
- `balanced`: H.264 on the CPU at its balanced preset. Knobs: `--qp`, or `--crf` on x264's scale.
- `best`: H.264 on the CPU at its quality preset. Knobs: `--qp` or `--crf`.
- With H.265 the profile only picks the CPU preset of the H.264 fallback.
- `.webm`: VP9, CRF 32 for `balanced` and 28 for `best`, on libvpx's scale.
- Light web: `--crf 23` (`.webm`: `--crf 40`). Screen recordings in H.264: `--codec h264 --tune animation`.
- `--tune` is an H.264 setting: film, animation, grain, stillimage, fastdecode or zerolatency, with `--codec h264` or `.mkv`; it is refused on H.265.
- `.gif` and `.webp` take a palette or lossy quality from the profile; `best` spends more effort.

## Size and rate

- `--size`: a width (the height follows), `WxH` within 1% of the source's shape, or `720p`, `1080p`, `1440p`, `2160p`. Nothing else: `360p` is a usage error, and a shape off by more than 1% is refused. pcod never stretches, and it does scale up.
- `--fps`: 1 to 240, an integer, a ratio (`24000/1001`) or a decimal (`29.97` and `23.976` read as the exact NTSC ratios).
- A folder of PNG frames needs `--fps`.

## Cutting

`--from` and `--to` take seconds, `m:ss` or `h:mm:ss`; `--to` defaults to the end. The window runs from the first frame at or after `--from` to the last before `--to`, audio cut in sync, output starting at 0.

```sh
pcod clip.mp4 moment.mp4 --from 0:01 --to 0:03
pcod clip.mp4 moment-small.mp4 --from 0:01 --to 0:03 --size 320
pcod clip.mp4 moment-anim.mp4 --from 0:01 --to 0:03 --codec h264 --tune animation
```

- With no video option the cut copies whole GOPs and re-encodes only the frames at its edges, in the source's codec, when the container carries it. pcod prints `cut 1.000 s to 3.000 s, 60 frames: 28 copied, 32 re-encoded at the edges`.
- A video option (`--profile`, `--codec`, `--size`, `--fps`, `--crf`, `--qp`, `--tune animation`) re-encodes the whole window, and so does a source or output pcod cannot match at the edges (an MP4 or MOV from VP9, say); the `cut` line and a `note` say so.
- Refused: `--to` not after `--from`, `--from` at or past the end, and any `--tune` but `animation` with a window.

## Tracks

```sh
pcod clip.mp4 silent.mkv --no-audio
pcod clip.mp4 bed.wav
pcod clip.mp4 voiced.mp4 --add-audio bed.wav --title Voice,Music
```

- `--no-audio` writes the video alone; with no video option it is copied as it is, index first.
- `--add-audio WAV` keeps the video and the first audio track as they are and adds the WAV as another AAC track (160 kbps, `--audio-bitrate` sets it), the file cut to the shorter of the two. `.mp4` and `.mov` only; `.webm` is refused. `--title` names each audio track in order.
- `--audio-bitrate` is 32 to 512 kbps.
- `--loudness`, `--true-peak` and `--linear` level the audio as it converts, and `--declick` softens mouth clicks in it first: see [`audio.md`](audio.md).

## Progress bar

```sh
pcod clip.mp4 bar.mp4 --progress bar
pcod clip.mp4 gradient.mp4 --progress bar,position=top,color=blue-purple-pink
pcod clip.mp4 contour.mp4 --progress contour,start=bl,direction=ccw,thickness=0.8%
```

`--progress SPEC` draws a progress bar over the video while it encodes, on any video output (`.mp4`, `.mov`, `.mkv`, `.webm`), on `convert` and on `frames` (see [`stills.md`](stills.md)). `SPEC` is a mode, then optional `,key=value` settings:

- `bar` is a line along one edge: `position=top` (the default) or `bottom` fills left to right, `left` or `right` fills bottom to top. `contour` runs around the frame's edge, all four sides, and fills the whole loop: `start=tl` (the default), `tr`, `br` or `bl`, and `direction=cw` (the default) or `ccw`.
- `thickness=6` or `6px` is pixels; `0.8%` is a share of the short side; the default is 0.6% of the height.
- `color=white` (the default), a `#rrggbb` or `#rgb`, or 2 to 4 joined with `+` for a gradient along the filled part; `blue-purple-pink` is a preset. Names: white, black, red, green, blue, yellow, cyan, magenta, orange, purple, pink, gray.
- `track=#101018` colours the unfilled part and `opacity=60%` (or `0.6`) is how opaque it is; the defaults are a dark track at 60%.

The fill is linear with the frame's time: empty at the first frame, full at the last, counted over a `--from`/`--to` window when there is one. The bar is crisp at any size. On the GPU route (`--profile fast` on an H.264 file) the GPU draws it; elsewhere the CPU does. The video is always re-encoded, so a bar with no other video option turns a stream copy into a re-encode; an AAC track is still copied byte for byte unless `--loudness` or `--audio-bitrate` changes it. `.gif`, `.webp`, a WebM with alpha, `join` and `--add-audio` refuse it (join or add the track first, then the bar), and so does any audio-only or still output.

## Join

```sh
pcod clip.mp4 part1.mp4 --from 0 --to 2
pcod clip.mp4 part2.mp4 --from 2 --to 4
pcod join part1.mp4 part2.mp4 film.mp4
```

`pcod join <clip> <clip>... <output>` takes two or more clips. When every clip matches the first (codec, size, rate, colour, audio) it is a stream copy; otherwise, or with any video option, it re-encodes to the first clip's size and rate, letterboxing other shapes. It prints which, and why. It takes the same options as convert.

## Scripting

`--json` prints one manifest: the source's sha256, `params` (profile, encoder, quality, size, fps, audio), `device`, `seconds`, each file's sha256 and bytes, and a `cut` object for a window.
