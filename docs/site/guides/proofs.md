---
title: "What is proved"
description: "One rule about the PNG, JPEG and MP4 header readers, proved with Kani for every input up to a bound."
sidebar:
  order: 11
---

For any input up to the proof's bound, the PNG and JPEG header readers and the MP4 box reader either refuse with an error or return sizes within the library's caps (268,435,456 pixels, the box and sample caps); they never panic, never overflow, and never request a buffer from a size the file claims before the cap check.

One call reports more than the cap, by design: `jpeg::decode::info` describes a file, so for a frame over 268,435,456 pixels it returns the claimed width and height with `decodable: false`. `image::dimensions` returns that width and height without the flag. Decoding such a file is refused, and the proof checks that an over-cap frame is never accepted for decoding and never marked decodable.

## What it does not cover

- **Decoding.** Pixels, PNG chunks after `IHDR`, inflate, JPEG tables and scans, and what a decoder allocates after a header is accepted.
- **Every other format**, and PNG's `metadata` and `output`.
- **The JPEG marker walk as one loop.** One marker step, one segment step, the frame header's size check and the EXIF orientation read are each proved; the loop that joins them, the list of components and the copy into `Info` are not. The solver cannot hold them within its memory.
- **MP4 beyond boxes and caps.** How tracks and samples are put together, sample entries and codec settings. The cap decisions are proved; that each buffer request takes its number from them is read in the code, because Kani does not watch the allocator.
- **Error message text.** The proofs replace string formatting with an empty string.
- **Longer inputs**, past each bound below.
- **Running time and total memory.**

## Bounds

| Proof | Every input up to |
| --- | --- |
| PNG header | 34 bytes; the reader looks at no more than the first 33 |
| JPEG frame header | 20 bytes (up to four components), strict and describing |
| JPEG marker and segment step | a 24-byte file, from any position |
| JPEG EXIF orientation | a 32-byte `APP1` body |
| MP4 box header | 32 bytes, the longest header |
| MP4 box walk | one step over up to 32 bytes; a step reads only what is left, so it holds box after box |
| MP4 top-level box | any file length and position, any 32 header bytes |
| MP4 sample read | any file length, offset and size |
| MP4 table counts | any count, in a box of up to 64 bytes |
| MP4 sample table | any counts and budget, with up to 4 listed sample sizes |
| MP4 PCM chunks and fragment runs | any counts, flags and budget |

The caps: 268,435,456 pixels a picture, 67,108,864 samples or PCM chunks a track, 1 GiB a header box.

## Run the proofs

[Kani](https://model-checking.github.io/kani/) is a development tool only; nothing of it is linked into the library or pcod, and the harnesses compile only under `cfg(kani)`. In the source checkout, on Linux:

```sh
cargo install --locked kani-verifier
cargo kani setup
bin/verify
```

`bin/verify` prints the rule, the files it covers and the commit it last proved, runs every proof with an 8 GiB memory limit, and takes a few minutes. Fuzzing still runs: it reaches the long inputs and the code the proofs leave out.
