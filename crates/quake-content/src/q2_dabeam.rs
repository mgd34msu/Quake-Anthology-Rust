// SPDX-License-Identifier: GPL-2.0-or-later
//! Dabeam constants.
//! Port of `src/content/q2/missionpacks/monsters/dabeam.ts`
//! (`monsterDabeamCallbacks`): beam reach, render flags, and
//! think interval.

/// Dabeam trace reach.
pub const DABEAM_RANGE: f64 = 2048.0;

/// Beam render flags.
pub const DABEAM_RENDER_FLAGS: i32 = 160;

/// Beam think interval seconds.
pub const DABEAM_THINK: f64 = 0.1;

/// Trace mask for the beam.
pub const DABEAM_MASK: i32 = 1 | 0x2000000 | 0x4000000;

/// Damage flag.
pub const DABEAM_DAMAGE_FLAG: i32 = 4;

/// First-frame spark count.
pub const DABEAM_SPARK_COUNT: i32 = 10;

/// Dabeam classname.
pub const DABEAM_CLASS: &str = "dabeam";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dabeam_constants() {
        assert_eq!(DABEAM_RANGE, 2048.0);
        assert_eq!(DABEAM_RENDER_FLAGS, 128 | 32);
        assert_eq!(DABEAM_THINK, 0.1);
        assert_eq!(DABEAM_MASK, 1 | 0x2000000 | 0x4000000);
        assert_eq!(DABEAM_CLASS, "dabeam");
    }
}
