// SPDX-License-Identifier: GPL-2.0-or-later
//! File format parsers: BSP, models, PAK/WAD, images.
//! Port of `src/formats/` (headers + archive directory).

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant,
    clippy::result_large_err,
    clippy::should_implement_trait,
    clippy::new_without_default,
    clippy::len_without_is_empty,
    clippy::wrong_self_convention,
    clippy::doc_lazy_continuation
)]

pub mod animation;
pub mod bmp;
mod bsp;
pub mod capture;
pub mod cin;
pub mod cin_playback;
pub mod cinematic_material;
pub mod entities;
pub mod gif;
pub mod indexed;
pub mod iqm;
pub mod jpeg;
pub mod jpeg_encoder;
pub mod md2;
pub mod md3;
pub mod md3_lod;
pub mod md3_replacements;
pub mod md3_scene;
pub mod md4;
pub mod md5;
pub mod mdl;
pub mod media_input;
pub mod mip;
pub mod models;
pub mod normals;
pub mod ogg;
pub mod ogg_playback;
mod pak;
pub mod palette;
pub mod playback;
pub mod png;
pub mod pose_lru;
pub mod q12_common;
pub mod q12_model;
pub mod q1_bsp;
pub mod q1_bsp_extensions;
pub mod q1_bsp_queries;
pub mod q1_bsp_records;
pub mod q1_lit;
pub mod q1_textures;
pub mod q2_bspx;
pub mod q2_lightgrid;
pub mod q2_map;
pub mod q3;
pub mod q3_bsp;
pub mod q3_font_dat;
pub mod q3_model_text;
pub mod quakec_map;
pub mod quaternion;
pub mod roq;
pub mod roq_audio;
pub mod roq_decoder;
pub mod roq_frame;
pub mod roq_playback;
pub mod roq_stream;
pub mod sprite;
pub mod tga;
pub mod truetype;
pub mod wad;
pub mod zip;

pub use bsp::{classify_bsp, BspKind};
pub use entities::{parse_q1_entities, q1_entity_value, Q1Entity, Q1Property};
pub use pak::{PakEntry, PakHeader, PakReader};
