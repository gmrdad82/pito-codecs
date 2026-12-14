#[path = "../src/testref.rs"]
mod testref;

#[cfg(feature = "cli")]
#[allow(dead_code)]
#[path = "../src/pcod/refs.rs"]
mod pcod_refs;

mod alac;
mod alpha;
mod api_paths;
mod bombs;
mod convert_hevc;
mod gpu_malformed;
mod join;
mod level;
mod media;
mod no_ffmpeg;
mod pcod;
mod pcod_audio_copy;
mod pcod_commands;
mod pcod_compare;
mod pcod_crophold;
mod pcod_declick;
mod pcod_extract;
mod pcod_filmstrip;
mod pcod_gif;
mod pcod_images;
mod pcod_progress;
mod pcod_ranges;
mod pcod_tracks;
mod readme;
mod s16;
mod skill;
mod synth;
mod testref_tests;
mod threads;
mod video_times;
