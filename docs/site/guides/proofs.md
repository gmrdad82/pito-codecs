---
title: "What is proved"
description: "One rule about the PNG header size check, proved with Kani for every input up to a bound."
sidebar:
  order: 11
---

For any input up to the proof's bound, the PNG header size check either refuses with an error or returns a non-zero width and height within the library's cap of 268,435,456 pixels; it never panics, never overflows, and never requests a buffer from a size the file claims before the cap check.

The bound is every input of 0 to 33 bytes, which is all the check reads: the PNG signature and the `IHDR` chunk. Every PNG reader in the library goes through it. The check itself allocates nothing, not even to refuse; the error message is built by its caller. That no buffer comes first is read in the code, since Kani does not watch the allocator.

## What it does not cover

- **The rest of the header.** Bit depth, compression, filter, interlace and the `IHDR` CRC are checked after the size, outside the proof.
- **Decoding.** The other PNG chunks, inflate, pixels, and what a decoder allocates after the size is accepted.
- **Every other format**, JPEG and MP4 included.
- **Longer inputs.** The check reads nothing past byte 29, but the proof stops at 33.
- **Error message text, running time and total memory.**

## Run the proof

[Kani](https://model-checking.github.io/kani/) is a development tool only; nothing of it is linked into the library or pcod, and the harness compiles only under `cfg(kani)`. In the source checkout, on Linux:

```sh
cargo install --locked kani-verifier
cargo kani setup
bin/verify
```

`bin/verify` prints the rule, the files it covers and the commit it last proved, then runs the proof with a 4 GiB memory limit. Fuzzing still runs: it reaches the long inputs and the code the proof leaves out.
