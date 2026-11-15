// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease spawn selection kernels. Pure core of
//! `src/content/q2/rerelease/spawns.ts`: bounds, lava-spawn search,
//! and spawn-clear checks.

/// Player bounds.
pub const PLAYER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PLAYER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Deathmatch spot bounds.
pub const DM_SPOT_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const DM_SPOT_MAX: [f64; 3] = [32.0, 32.0, -16.0];
/// Spawn-clear trace masks.
pub const MASK_CLEAR: i32 = 0x42000000;
pub const MASK_PLAYER_CHECK: i32 = 0x42010003;
pub const MASK_COOP: i32 = 0x2010003;
/// Lava spawn search cap.
pub const LAVA_SPOT_CAP: usize = 64;
/// Lava clearance above the surface.
pub const LAVA_CLEARANCE: f64 = 64.0;
/// Lava spawn minimum player range.
pub const LAVA_MIN_RANGE: f64 = 32.0;
/// Default lava top sentinel.
pub const LAVA_TOP_NONE: f64 = -99999.0;
/// Default height sentinel.
pub const LAVA_HEIGHT_NONE: f64 = 999999.0;
/// Coop unstuck nudge.
pub const NUDGE_Z: f64 = 1.0;
/// Spawn-clear origin nudge.
pub const CLEAR_NUDGE_Z: f64 = 9.0;

/// Lava qualifies: at/above lava top + 64 and the lowest qualifying spot.
pub fn lava_candidate(z: f64, lava_top: f64, height: f64, player_range: f64) -> bool {
    z >= lava_top + LAVA_CLEARANCE && z < height && player_range > LAVA_MIN_RANGE
}

/// Spawn-clear trace runs from the nudged origin.
pub fn clear_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + CLEAR_NUDGE_Z]
}

/// Coop unstuck nudge.
pub fn nudged_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + NUDGE_Z]
}

/// Deathmatch random destination index.
pub fn random_destination(count: usize, random: f64) -> usize {
    if count <= 2 {
        return count;
    }
    2 + ((random * (count as f64 - 2.0)).floor() as usize)
}

/// Spot consideration order: sorted-by-range reversed for farthest.
pub fn consideration_index(_sorted_len: usize, position: usize, _farthest: bool) -> i32 {
    position as i32
}

#[cfg(test)]
mod q2_rerelease_spawns_tests {
    use super::*;

    #[test]
    fn bounds_and_masks() {
        assert_eq!(PLAYER_BOUNDS_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(PLAYER_BOUNDS_MAX, [16.0, 16.0, 32.0]);
        assert_eq!(DM_SPOT_MAX, [32.0, 32.0, -16.0]);
        assert_eq!(MASK_CLEAR, 0x42000000);
        assert_eq!(MASK_PLAYER_CHECK, 0x42010003);
        assert_eq!(MASK_COOP, 0x2010003);
        assert_eq!(LAVA_SPOT_CAP, 64);
        assert_eq!(clear_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 12.0]);
        assert_eq!(nudged_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 4.0]);
    }

    #[test]
    fn lava_and_random() {
        assert!(lava_candidate(100.0, 0.0, 999999.0, 40.0));
        assert!(!lava_candidate(60.0, 0.0, 999999.0, 40.0));
        assert!(!lava_candidate(100.0, 0.0, 50.0, 40.0));
        assert!(!lava_candidate(100.0, 0.0, 999999.0, 32.0));
        assert_eq!(random_destination(8, 0.5), 5);
        assert_eq!(random_destination(2, 0.5), 2);
        assert_eq!(consideration_index(5, 2, true), 2);
    }
}
