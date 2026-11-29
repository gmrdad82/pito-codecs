mod boxes;
mod caps;
mod entry;
mod reader;
pub(crate) mod remux;
mod source;
mod writer;

pub use boxes::FourCc;
pub use entry::{
    AacConfig, AudioParams, Av1Config, AvcConfig, BitRate, CodecConfig, HevcConfig, NalArray,
    PcmConfig, SampleEntry, VideoParams, VpcConfig,
};
pub use reader::{Edit, Reader, Sample, Track, TrackKind};
pub use remux::{Cut, Snap, Span, copy_samples, plan, remux};
pub use source::ByteSource;
#[cfg(all(test, unix))]
pub(crate) use source::trace;
pub use writer::{Brand, FragmentedWriter, Options, TrackConfig, Writer, rotation_matrix};

use crate::media::Error;

pub(crate) fn truncated(what: &str) -> Error {
    Error::Invalid(format!("truncated {what}"))
}

pub(crate) fn too_large(what: &str) -> Error {
    Error::Invalid(format!("{what} exceeds the size limits"))
}

#[cfg(test)]
mod edges;
#[cfg(test)]
mod malformed;
#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
