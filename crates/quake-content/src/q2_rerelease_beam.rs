// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease spawn-placement + beam kernels. Pure core of
//! `src/content/q2/rerelease/monsters/spawn-placement.ts` and `beam.ts`.

/// Spawn drop length (256); startsolid nudges up 1 first.
pub const SPAWN_DROP: f64 = 256.0;
pub const SPAWN_START_LIFT: f64 = 1.0;
/// Ground spawn probe depth (36) and corner z tolerance (18).
pub const GROUND_PROBE: f64 = 36.0;
pub const GROUND_TOLERANCE: f64 = 18.0;
/// Ground corner depth below bottom (1).
pub const GROUND_CORNER: f64 = 1.0;

/// Beam length (2048) and trace mask.
pub const BEAM_LENGTH: f64 = 2048.0;
pub const BEAM_MASK: i32 = 3 | 0x2000000 | 0x4000000 | 0x40000000;
/// Beam exclude cap (16 actors).
pub const BEAM_EXCLUDE_MAX: usize = 16;
/// Beam spark particle count (10).
pub const BEAM_SPARKS: i32 = 10;
/// Beam damage means/mod: 30 / 4.
pub const BEAM_MOD: i32 = 30;
pub const BEAM_MEANS: i32 = 4;
/// Beam width (frame = 2) and render flag (128).
pub const BEAM_WIDTH: f64 = 2.0;
pub const BEAM_FLAGS: i32 = 128;
/// Beam skins: medic 0xf3f3f1f1, normal 0xf2f2f0f0.
pub const BEAM_SKIN_MEDIC: u32 = 0xf3f3f1f1;
pub const BEAM_SKIN: u32 = 0xf2f2f0f0;
/// Beam free schedule (0.2s).
pub const BEAM_FREE: f64 = 0.2;

/// Beam skin selection: medic white vs normal.
pub fn beam_skin(medic: bool) -> u32 {
    if medic {
        BEAM_SKIN_MEDIC
    } else {
        BEAM_SKIN
    }
}

#[cfg(test)]
mod beam_tests {
    use super::*;

    #[test]
    fn spawn_and_beam() {
        assert_eq!(SPAWN_DROP, 256.0);
        assert_eq!(SPAWN_START_LIFT, 1.0);
        assert_eq!(GROUND_PROBE, 36.0);
        assert_eq!(GROUND_TOLERANCE, 18.0);
        assert_eq!(GROUND_CORNER, 1.0);
        assert_eq!(BEAM_LENGTH, 2048.0);
        assert_eq!(BEAM_MASK, 0x6000003 | 0x40000000);
        assert_eq!(BEAM_EXCLUDE_MAX, 16);
        assert_eq!(BEAM_SPARKS, 10);
        assert_eq!(BEAM_MOD, 30);
        assert_eq!(BEAM_MEANS, 4);
        assert_eq!(BEAM_WIDTH, 2.0);
        assert_eq!(BEAM_FLAGS, 128);
        assert_eq!(beam_skin(true), 0xf3f3f1f1);
        assert_eq!(beam_skin(false), 0xf2f2f0f0);
        assert_eq!(BEAM_FREE, 0.2);
    }
}
