// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene shadow flag predicates.
//! Port of `sceneFlagsCastShadow` from
//! `src/render/scene/shadow-geometry.ts`.

/// Entity shadow flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowFlags {
    Q1,
    Q2 { bits: u32 },
    Q3 { bits: u32 },
}

/// `sceneFlagsCastShadow`: view models never cast; Q2 content flags gate;
/// Q3 hidden flags gate, otherwise alpha must be fully opaque.
pub fn scene_flags_cast_shadow(flags: ShadowFlags, alpha: f32, view_model: bool) -> bool {
    if view_model {
        return false;
    }
    match flags {
        ShadowFlags::Q2 { bits } => bits & (4 | 16 | 32 | 128 | 8192 | 0x0020_0000) == 0,
        ShadowFlags::Q3 { bits } => {
            if bits & (4 | 8 | 64) != 0 {
                return false;
            }
            alpha >= 1.0
        }
        ShadowFlags::Q1 => alpha >= 1.0,
    }
}
