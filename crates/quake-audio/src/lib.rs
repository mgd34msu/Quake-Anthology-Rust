// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio: PCM mixing and WAV decoding.
//! Port of `src/audio/` (wav + mixer subset).

pub mod engine;
pub mod environments;
pub mod geometry;
pub mod mixer;
pub mod music;
pub mod output;
pub mod reverb;
pub mod reverb_presets;
pub mod source_paint;
pub mod streams;
pub mod types;
pub mod vorbis;
pub mod wav;

pub use wav::{
    decode_q3_wav, decode_quake_wav, decode_wav, read_wav_info, DecodedWav, PcmSound, WavInfo,
};

pub use reverb::{EfxReverbParams, StereoReverb, UnderwaterFilter};

pub use vorbis::{parse_vorbis_header, VorbisHeader};

pub mod cinematic_routing;

pub mod realtime;

pub mod sound_bank;
