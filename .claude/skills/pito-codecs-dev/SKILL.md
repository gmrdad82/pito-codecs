---
name: pito-codecs-dev
description: "Develop pito-codecs itself: its Rust codecs, containers, filters and GPU routes, the pcod command line's source, bin/gate and its quick check, the tests, references, fuzz targets, bench, docs and releases. Triggers: pito-codecs, pito_codecs, bin/gate, bin/smoke, bin/cov, bin/docs-bundle, gate --fast, nextest, tests/refs, record_refs, TOOLS.toml, no_ffmpeg, tests/skill.rs, src/gpu, vaapi, nvenc, videotoolbox, media_foundation, src/media, src/bin/pcod, fuzz/, the bench example, NOTICE, CHANGELOG, a codec feature in Cargo.toml, the local install, .dev/bin/install, a dispatch/ branch here. Excludes using pcod to convert, cut, probe or take stills (that is the pcod skill, shipped from skills/pcod)."
---

# pito-codecs-dev

## Checks: light while working, everything at release

This supersedes every other line in this skill about tests, gates or goldens.

- Write in big chunks: a whole module or a whole shader at a time. Between chunks, only format and check that it compiles; never run tests or renders after each edit or tool call: Rust builds are slow and a test per step wastes them.
- At the end, run the tests of what changed and the tests that prove each ask was delivered, fix what failed in one batch, and run the quick check once before merging.
- The quick, full and rerun checks are the shared test runner AGENTS.md names, reading `.config/tests.toml` (the GPU suites, the quiet paths); `bin/gate` is the plain public check with nextest.
- The full suite, GPU suites, goldens and media re-renders run once, in the release steps, never while working or at merge.
- Stills, clips and looks render from an optimized build, never a debug one.
- **Tests once, rerun only what failed:** a merge or a release runs the full suite once. Fix what fails, rerun only the failed tests (plus the tests of the files the fix touched) until they pass, then ship. Never run the whole suite again for the same merge or release. A failure that is only in the tests (it passes alone, a flaky timing check, a busy machine) never holds a build, merge, release or deploy: ship, and fix the test right after. Only a real product break (it does not build, a test fails alone too) holds a release, and then only the failed step reruns.

pito-codecs is one Cargo package (MIT, edition 2024, Rust 1.97 or newer): pure-Rust video, audio and image codecs, containers, filters and GPU routes, a media front for apps, and `pcod`, its command line. Speed is the goal and bit-exact decode is the floor. This skill is for the sessions that change the repo; using pcod is `skills/pcod`.

AGENTS.md and CLAUDE.md hold the rules; they are git-ignored, so a fresh worktree lacks them: read them from the repository's main checkout first. Open work is cards on the shared Open Source board (space pito, project "Open Source"), each titled `[pito-codecs] what it is`, no labels: read them with `p99 cards --space pito --project "Open Source" --json` and keep only titles starting `[pito-codecs]`; file one with `p99 card new --space pito --project "Open Source" --title "[pito-codecs] …" --agent`. This page adds the how-to and does not repeat them.

## Layout

- `src/<codec>/`: one folder per codec or container (h264, hevc, vp9, av1, aac, ac3, opus, vorbis, mp3, flac, alac, mp4, mkv, gif, webp, png, jpeg), each behind its own feature in `Cargo.toml`; `default` turns on all, `cli` builds pcod.
- `src/media/`: shared types; `src/media/front/` is the media front apps call (probe, demux, mux, video, audio, still, export, join, gif).
- `src/gpu/{vaapi,nvenc,media_foundation,videotoolbox}`: one backend per system, behind `cfg(target_os)`. `src/bin/pcod.rs` and `src/bin/pcod/` are the CLI.
- `tests/`: integration tests, one file per area, all built as one test binary, `main`: `Cargo.toml` sets `autotests = false` and `tests/main.rs` holds one `mod` per file, plus the shared harness `src/testref.rs` (as `crate::testref`) and `src/pcod/refs.rs` (as `crate::pcod_refs`), mounted once. A new test file gets its `mod` line there. Tests build in the dev profile: our code at opt-level 1, dependencies at 3. `.config/tests.toml` lists the suites' facts (the GPU suite, the one-process suites). `tests/refs/` holds reference outputs and their `manifest.toml` (sha256); `examples/record_refs.rs` records them with the tools pinned in `tests/refs/TOOLS.toml`. `tests/fixtures/` holds tracked media.
- `examples/`: `bench` (reads `bench/ffmpeg-reference.toml`), `media_speed`, `png_speed`, `jpeg_speed`, `readme_shots`, `record_refs`.
- `fuzz/`: its own workspace, one target per entry point; `fuzz/seeds` writes a target's corpus.
- `skills/pcod/`: the product skill and its install scripts. `docs/site/`: the guides each release's docs bundle carries; `docs/charts/` and `docs/images/` feed the README. `render/`: the recipes for the README's terminal clips.
- `README.md`, `CHANGELOG.md`, `NOTICE` (every ported source's notice), `INSPIRATION.md` (origins), `FILMCRAFT.from` (the pinned FilmCraft commit).

## How work goes

- `main` is the trunk. Each piece of work gets its own branch (a plan's pieces are `dispatch/<id>-<slug>`) in its own git worktree, never in the main checkout. Commit signed and staged by name, then merge into `main` locally with a merge commit named `Merge <branch>: <what it does>`. Every merge bumps the patch version in that merge: `version` in `Cargo.toml`, a `## vX.Y.Z — YYYY-MM-DD` section at the top of `CHANGELOG.md`, the README's `--tag vX.Y.Z` pins, the `pcod X.Y.Z:` line in `docs/site/guides/pcod.md` and the `tag = "vX.Y.Z"` in `docs/site/guides/replacing-outside-crates.md`, then `cargo nextest run --test main -E 'test(/^readme::/)'` (it also moves `Cargo.lock`), committed signed and staged by name, and the signed tag `git tag -s vX.Y.Z -m "pcod X.Y.Z"` on it. The merge does not push; a release does (Releases).
- Work another repo needs is not written from here: it goes to that repo as a plan.
- Quick-check and commit as you go.

## Critical rules

- **Quick check only while working.** Format, lint, and run the tests of what changed (the quick check AGENTS.md names; `bin/gate --fast` is its public stand-in). No full suite, GPU or heavy tests, re-recorded references or bench unless asked; a release runs the full suite and the GPU suite (Release steps).
- **No ffmpeg or ffprobe.** `tests/no_ffmpeg.rs` fails when a test, example or source spawns either, or when `bin/`, `render/`, `fuzz/` or `examples/record_refs*` names one. Only `bench --record-ffmpeg` runs ffmpeg, by hand. References come from the tools in `tests/refs/TOOLS.toml`.
- **Never panic, always one line.** Library code does not panic on bad input or a failing driver, and `Drop` never panics. Examples, benches and binaries return a `Result` through `examples/support/fail.rs` or pcod's own main: one line `<bin>: <what failed and why>`, exit 1.
- **VA-API refuses pictures below 352x240** (`large_enough` in `src/gpu/vaapi/mod.rs`): smaller ones faulted the GPU. GPU tests stay at 352x240 or larger, run headless with no window, and skip cleanly with no device. A route that fails falls back or reports.
- **A CLI change updates the skill.** `skills/pcod/*.md` change in the same commit as any pcod command, flag, default or refusal; `tests/skill.rs` fails on drift and lists the skill's files in `FILES`.
- **Ports credit their source.** Permissive sources only, noted in `NOTICE` and `INSPIRATION.md`; FFmpeg, x264, x265 and libde265 are read, never copied.
- **The repo is public.** No private repo, machine path, person or plan in a tracked file; scratch lives in `tmp/` (git-ignored); test media comes from the tests or tracked files with a clear licence.

## Command discovery

| Command | What it does |
| --- | --- |
| `bin/gate --fast` | the public quick check: `cargo fmt`, clippy with warnings denied (all features, feature subsets, Windows, macOS and Linux ARM when their std is installed), then the tests of what changed against `main` |
| `bin/gate --lint` | only the fmt and clippy runs |
| `bin/gate` | the same with every test, then `cargo build --release` |
| `cargo nextest run --test main --ignore-default-filter -E 'test(/^<test file>::/)'` | one integration test file's tests, e.g. `test(/^skill::/)`, in the dev profile; `--ignore-default-filter` keeps the GPU suites (`media`, `gpu_malformed`) reachable |
| `cargo build --release --locked --bin pcod` | build pcod into `target/release/pcod` |
| `pcod --help`, `pcod <command> --help` | the CLI's source of truth; bare `pcod` prints one line per command |
| `bin/smoke [pcod]` | end to end on a built pcod: synth, probe, decode on both routes, encode, one-line failures |
| `bin/cov [--json]` | coverage with cargo-llvm-cov and nextest, into `tmp/cov.txt` or `tmp/cov.json` |
| `bin/docs-bundle vX.Y.Z [out dir]` | the release docs: `docs/site`, a command reference from pcod's help, `cargo doc`, the changelog |
| `cargo run --release --example bench -- --help` | the bench: `--quick`, `--only ID`, `--chart-docs <results.json> docs/charts` |
| `cargo run --release --example record_refs -- <area>` | re-record one area's references; a wrong area names the valid ones |
| `cargo run --release --example media_speed -- <file> [mode]` | speed of one file; a wrong call prints its usage (as does `png_speed`) |
| `cargo fuzz list`, `fuzz/seeds <target>`, `cargo fuzz run <target>` | the fuzz targets, a target's seed corpus, a run |

Each tool's `--help` (or the usage it prints on a wrong call) is the source of truth.

## Releases

A release starts from the signed tag `v<Cargo.toml version>` a merge made, with its `CHANGELOG.md` section (`## vX.Y.Z — date`) and the README's `--tag vX.Y.Z` pins matching the version (`tests/readme.rs`), and makes no version commit or tag of its own: `bin/docs-bundle` and a GitHub Release carrying pcod for Linux x86-64, Windows x86-64 and macOS arm64 (signed and notarized on a Mac), the docs bundle and `SHA256SUMS`, then a post on the PITO MD Discord's #open-source (the release kit's `discord-post.sh --github`, its webhook through pkey as `discord-open-source`; `--dry-run` prints the message without posting, and a ledger stops a second post). The release scripts are not in this repo's git.

**How to cut one:** the Release steps below, in their order.

It needs a signed-in `gh`, the Rust `x86_64-pc-windows-gnu` target with its linker and `zip`, an Apple Silicon Mac that answers over ssh (`PITO_MAC_HOST`, else the script's own config) with the Rust in `rust-version` or newer and Apple's signing tools, and pkey for the `apple.*` keys and `discord-open-source`. With no macOS archive it uploads nothing. A second run builds and uploads only the assets the GitHub Release lacks; with all of them there it only retries the Discord post and does not install, so run the local install then. A failed post is one line and does not fail the release. The Mac's logs are `tmp/mac-build.log` and `tmp/mac-verify.log`. There is nothing to deploy.

**Local install.** A release step only: `.dev/bin/install`, run from the main checkout: it sits in that checkout's git-ignored `.dev` beside AGENTS.md, so a worktree lacks it (from a worktree, `"$(git rev-parse --git-common-dir)/../.dev/bin/install"`). It builds the main checkout's tree with `cargo build --release --locked --bin pcod`, so merge into `main` first; it replaces the binary behind `~/.local/bin/pcod` and runs `skills/install-skill.sh install` (that is `pcod skill install`) to write the user skill. pcod has no window app. The script has no `--help`: any argument but `--uninstall` runs the install. Never copy the binary by hand. Check with `pcod --version` and `pcod skill status`. Anyone without that script installs from the README's Install and first use, then runs `pcod skill install`.

## Release steps

Run from the main checkout, on `main`, each step in the foreground until it exits. A long step runs under `setsid --wait` with its output and exit code in `tmp/release/`, for example `mkdir -p tmp/release`, then `setsid --wait bin/gate >tmp/release/gate.log 2>&1; echo $? >tmp/release/gate.exit`. A step that fails is fixed and rerun within the release: the fix merges into `main` with its own patch bump and tag, and the steps run again from the first on that tag; a test or reference is never loosened, skipped or re-recorded to make it pass.

1. **Full test suite:** the full check AGENTS.md names, under `setsid --wait`: every test, the doc tests, then this machine's VA-API GPU suites (`gpu::`, `media`, `gpu_malformed`, from `.config/tests.toml`) last.
2. **The rest of the full check:** `.dev/bin/gate-full` under `setsid --wait`: `bin/gate --lint` (clippy with warnings denied on every feature subset and installed target), `cargo build --release`, `bin/smoke`, the README charts against `.dev/bench/baseline.json` and the fuzz smoke (cargo-fuzz on nightly, `FUZZ_SECONDS` per target, 60 by default). Put the rustup toolchain first on `PATH` so no clippy target is skipped.
3. **Start from the tag:** the version commit and the signed tag `vX.Y.Z` already exist from the merge; HEAD is at that tag.
4. **Push:** `git push origin main vX.Y.Z`.
5. **Release and upload:** `.dev/bin/release` under `setsid --wait`: the macOS archive built, signed and notarized on the Mac, Linux and Windows built here, `bin/docs-bundle`, `SHA256SUMS`, the GitHub Release with the `CHANGELOG.md` section as its notes, the Discord post (keys through pkey), then `.dev/bin/install`. A rerun uploads only the assets the Release lacks.
6. **Install here:** `.dev/bin/install`, when step 5's run did not reach it (a rerun that found every asset up only retries the post).
7. **Read the live result back:** `gh release view vX.Y.Z --json assets -q '.assets[].name'` lists `pcod-vX.Y.Z-linux-x86_64.tar.gz`, `pcod-vX.Y.Z-windows-x86_64.zip`, `pcod-vX.Y.Z-macos-arm64.tar.gz`, `docs-vX.Y.Z.tar.gz` and `SHA256SUMS`; `pcod --version` says `pcod X.Y.Z`; `pcod skill status` reports the skill current.

## Known pitfalls

- `bin/gate` uses the first `rustc` on `PATH`. A toolchain without the Windows, macOS or ARM std skips those clippy runs with a `skipping` line, so put the rustup toolchain first.
- A change under `src/`, `examples/`, `tests/fixtures/`, `tests/refs/`, `Cargo.toml`, `Cargo.lock` or `bin/gate` makes `--fast` run every test: iterate with the single-file nextest line, then run the gate once. Nothing testable changed says `none run`; `GATE_BASE=<rev>` changes the base.
- `bin/smoke` needs a built pcod and `tests/refs/pcod/smoke-hevc.mp4` matching its sha256 in `tests/refs/pcod/manifest.toml`.
- `record_refs` refuses an area when this machine's tool prints another version than `TOOLS.toml` pins. Never hand-edit a reference or a manifest.
- `docs/charts/*.json` come from `bench --chart-docs`; a contended machine reads 10 to 50% slow on CPU rows, so no regression claim or README number comes from one.
- A variant the code cannot read (10-bit H.264, 4:2:2, interlaced H.264) is refused by name, never decoded wrong or silently; the `pcod` tests hold the list.

## Decision framework

1. **A codec, container or filter in `src/`** → edit it with its tests beside it or in `tests/<area>.rs`, compare against `tests/refs`, iterate with the single-file nextest line, then the quick check.
2. **A new format or feature** → its own feature in `Cargo.toml` (in `default`, and in `cli` when pcod uses it), its tests and references, its `NOTICE` and `INSPIRATION.md` entries, a `CHANGELOG.md` line.
3. **A pcod command, flag or message** → `src/bin/pcod/`, then `skills/pcod/`, `docs/site/` and the README where they name it, then the `skill` and `pcod` tests (`--test main -E 'test(/^(skill|pcod)::/)'`).
4. **A GPU route** → `src/gpu/<backend>`, headless, the VA-API size guard kept, a fallback or a report on failure; the GPU suite runs only when asked, and at a release.
5. **README, docs or a `bin/` script** → `bin/gate --fast` runs `readme` for the README and `no_ffmpeg` for `bin/`; `docs/site` has no test of its own.
6. **A speed claim** → time it on a quiet machine against a baseline from the same run, then `bench`; never from a contended run.
7. **A release** → the Release steps, in their order. **A build that will be used** → the local install (Releases).
