// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base map entity registry.
//! Port of the static registry in
//! `src/content/q1/base/map-entities.ts` (`remainingMapClassnames`);
//! the QC behaviors stay host-bound on `Q1EntityServices`.

/// `remainingMapClassnames` in `src/content/q1/base/map-entities.ts`.
pub const REMAINING_MAP_CLASSNAMES: &[&str] = &[
    "func_train",
    "misc_teleporttrain",
    "func_illusionary",
    "func_episodegate",
    "func_bossgate",
    "item_sigil",
    "event_lightning",
    "testplayerstart",
    "trigger_changelevel",
    "trigger_setskill",
    "trigger_onlyregistered",
    "trigger_monsterjump",
    "trap_spikeshooter",
    "trap_shooter",
    "misc_fireball",
    "air_bubbles",
    "light_globe",
    "light_torch_small_walltorch",
    "light_flame_large_yellow",
    "light_flame_small_yellow",
    "light_flame_small_white",
    "ambient_suck_wind",
    "ambient_flouro_buzz",
    "ambient_drip",
    "ambient_thunder",
    "ambient_light_buzz",
    "ambient_swamp1",
    "ambient_swamp2",
    "viewthing",
    "misc_noisemaker",
];

/// Is `classname` a remaining base-map classname?
pub fn is_remaining_map_classname(classname: &str) -> bool {
    REMAINING_MAP_CLASSNAMES.contains(&classname)
}

/// Func-counter count: floor, <=0 -> 10.
pub fn counter_count(count: f64) -> i32 {
    let c = count.floor() as i32;
    if c <= 0 { 10 } else { c }
}
/// Func-oncount count: floor, <=0 -> 1.
pub fn oncount_count(count: f64) -> i32 {
    let c = count.floor() as i32;
    if c <= 0 { 1 } else { c }
}

/// Bubble velocity clamp: xy +-10 -> 5, z >30 ->25, <10 ->15.
pub fn bubble_clamp(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let x = if x > 10.0 { 5.0 } else if x < -10.0 { -5.0 } else { x };
    let y = if y > 10.0 { 5.0 } else if y < -10.0 { -5.0 } else { y };
    let z = if z > 30.0 { 25.0 } else if z < 10.0 { 15.0 } else { z };
    (x, y, z)
}

/// Registry size.
pub fn registry_size() -> usize {
    REMAINING_MAP_CLASSNAMES.len()
}

/// Sigil episode: highest set bit in spawnflags & 15 (1..4).
pub fn sigil_episode(spawnflags: i32) -> i32 {
    let bits = spawnflags & 15;
    if (bits & 8) != 0 {
        4
    } else if (bits & 4) != 0 {
        3
    } else if (bits & 2) != 0 {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry() {
        assert_eq!(registry_size(), 30);
        assert_eq!(bubble_clamp(20.0, 0.0, 40.0), (5.0, 0.0, 25.0));
        assert_eq!(counter_count(0.0), 10);
        assert_eq!(oncount_count(0.0), 1);
        assert!(is_remaining_map_classname("func_train"));
        assert!(is_remaining_map_classname("misc_noisemaker"));
        assert!(!is_remaining_map_classname("info_player_start"));
    }
}
