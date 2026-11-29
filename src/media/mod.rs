#[cfg(any(feature = "h264", feature = "gpu"))]
pub(crate) mod color;
#[cfg(any(feature = "aac", feature = "filter"))]
pub(crate) mod fft;
mod nal;
mod types;
pub mod wav;
#[cfg(test)]
mod wav_tests;

pub use nal::length_prefixed_to_annexb;
pub use types::*;

#[cfg(any(feature = "webp", feature = "gif"))]
pub(crate) const MAX_ANIMATION_PIXELS: u64 = 1 << 30;

#[cfg(any(feature = "webp", feature = "gif"))]
pub(crate) fn check_animation(format: &str, width: u32, height: u32, frames: usize) -> Result<()> {
    let pixels = (u64::from(width) * u64::from(height)).saturating_mul(frames as u64);
    if pixels > MAX_ANIMATION_PIXELS {
        return Err(Error::Unsupported(format!(
            "{format}: {frames} frames of {width}x{height} are more than {MAX_ANIMATION_PIXELS} pixels"
        )));
    }
    Ok(())
}

pub const MAX_PIXELS: u64 = 1 << 28;

pub fn check_size(width: u32, height: u32) -> Result<()> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Error::Unsupported(format!(
            "video: {width}x{height} is larger than {MAX_PIXELS} pixels"
        )));
    }
    Ok(())
}

pub fn threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(16)
}

#[cfg(any(
    feature = "hevc",
    feature = "vp9",
    feature = "gif",
    feature = "webp",
    feature = "opus",
    feature = "ac3"
))]
pub(crate) mod isa;

#[cfg(any(feature = "hevc", feature = "vp9"))]
pub(crate) fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(16)
}

#[cfg(any(
    feature = "audio",
    all(
        feature = "h264",
        feature = "hevc",
        feature = "aac",
        feature = "mp4",
        feature = "gpu",
        feature = "filter",
        feature = "mkv",
        feature = "vp9"
    )
))]
#[cfg_attr(
    not(all(
        feature = "h264",
        feature = "hevc",
        feature = "gpu",
        feature = "filter",
        feature = "vp9"
    )),
    allow(dead_code)
)]
mod front;

#[cfg(any(
    feature = "audio",
    all(
        feature = "h264",
        feature = "hevc",
        feature = "aac",
        feature = "mp4",
        feature = "gpu",
        feature = "filter",
        feature = "mkv",
        feature = "vp9"
    )
))]
pub use front::*;
