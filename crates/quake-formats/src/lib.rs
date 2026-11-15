// SPDX-License-Identifier: GPL-2.0-or-later
//! File format parsers: BSP, models, PAK/WAD, images.
//! Port of `src/formats/` (headers + archive directory).

pub mod animation;
pub mod bmp;
mod bsp;
pub mod models;
pub mod entities;
pub mod gif;
pub mod indexed;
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
pub mod mip;
pub mod normals;
mod pak;
pub mod palette;
pub mod png;
pub mod q12_common;
pub mod q12_model;
pub mod q3;
pub mod q3_bsp;
pub mod q3_font_dat;
pub mod q3_model_text;
pub mod quakec_map;
pub mod q1_textures;
pub mod q2_lightgrid;
pub mod q2_map;
pub mod q2_bspx;
pub mod roq;
pub mod roq_audio;
pub mod roq_stream;
pub mod roq_decoder;
pub mod roq_playback;
pub mod cin;
pub mod media_input;
pub mod cinematic_material;
pub mod capture;
pub mod q1_bsp_records;
pub mod q1_bsp_queries;
pub mod q1_bsp_extensions;
pub mod q1_lit;
pub mod q1_bsp;
pub mod pose_lru;
pub mod cin_playback;
pub mod ogg;
pub mod ogg_playback;
pub mod playback;
pub mod roq_frame;
pub mod quaternion;
pub mod sprite;
pub mod tga;
pub mod truetype;
pub mod wad;
pub mod zip;

pub use bsp::{classify_bsp, BspKind};
pub use entities::{parse_q1_entities, q1_entity_value, Q1Entity, Q1Property};
pub use pak::{PakEntry, PakHeader, PakReader};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bsp_kind_detects_q1() {
        let mut h = [0u8; 8];
        h[0..4].copy_from_slice(&29u32.to_le_bytes());
        assert_eq!(classify_bsp(&h), Ok(BspKind::Q1));
        assert!(classify_bsp(&[0u8; 4][..]).is_err());
    }
    #[test]
    fn pak_roundtrips() {
        assert!(PakReader::parse(&[]).is_err());
        let mut pak = Vec::new();
        pak.extend_from_slice(b"PACK");
        pak.extend_from_slice(&0u32.to_le_bytes());
        pak.extend_from_slice(&0u32.to_le_bytes());
        let reader = PakReader::parse(&pak).unwrap();
        assert_eq!(reader.entries.len(), 0);
    }
}
pub mod pal_goldens;
