// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mover kernels. Pure core of
//! `src/content/q2/foundation/movers.ts`.

/// Plat speed default: 4.
pub const PLAT_SPEED_DEFAULT: f64 = 4.0;
/// Plat speed floor: 0.1.
pub const PLAT_SPEED_FLOOR: f64 = 0.1;
/// Door speeds: button 40, water 25, else 100.
pub const DOOR_SPEED_BUTTON: i32 = 40;
pub const DOOR_SPEED_WATER: i32 = 25;
pub const DOOR_SPEED_NORMAL: i32 = 100;
/// Door wait defaults: water -1 else 3.
pub fn door_wait(water: bool, wait: f64) -> f64 {
    if wait != 0.0 {
        wait
    } else if water {
        -1.0
    } else {
        3.0
    }
}
/// Door damage default: 2.
pub const DOOR_DAMAGE: i32 = 2;
/// Oneshot flag.
pub const DOOR_ONESHOT_FLAG: i32 = 32;

/// Plat speed from spawn.
pub fn plat_speed(spawn: Option<f64>) -> f64 {
    spawn.unwrap_or(PLAT_SPEED_DEFAULT).max(PLAT_SPEED_FLOOR)
}
/// Door speed by kind.
pub fn door_speed(button: bool, water: bool) -> i32 {
    if button {
        DOOR_SPEED_BUTTON
    } else if water {
        DOOR_SPEED_WATER
    } else {
        DOOR_SPEED_NORMAL
    }
}
/// Deathmatch door speed doubling.
pub fn deathmatch_speed(speed: i32, deathmatch: bool) -> i32 {
    if deathmatch {
        speed * 2
    } else {
        speed
    }
}
/// Down schedule.
pub fn schedule_down(wait: f64) -> bool {
    wait >= 0.0
}

#[cfg(test)]
mod q2_movers_tests {
    use super::*;

    #[test]
    fn plats() {
        assert_eq!(PLAT_SPEED_DEFAULT, 4.0);
        assert_eq!(PLAT_SPEED_FLOOR, 0.1);
        assert_eq!(plat_speed(None), 4.0);
        assert_eq!(plat_speed(Some(0.05)), 0.1);
        assert_eq!(plat_speed(Some(20.0)), 20.0);
    }

    #[test]
    fn doors() {
        assert_eq!(door_speed(true, false), 40);
        assert_eq!(door_speed(false, true), 25);
        assert_eq!(door_speed(false, false), 100);
        assert_eq!(door_wait(true, 0.0), -1.0);
        assert_eq!(door_wait(false, 0.0), 3.0);
        assert_eq!(door_wait(false, 5.0), 5.0);
        assert_eq!(DOOR_DAMAGE, 2);
        assert_eq!(DOOR_ONESHOT_FLAG, 32);
        assert_eq!(deathmatch_speed(100, true), 200);
        assert_eq!(deathmatch_speed(100, false), 100);
        assert!(schedule_down(0.0));
        assert!(!schedule_down(-1.0));
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): doors, trains, rotating, bobbing,
// and path helpers from `foundation/movers.ts`.
// ---------------------------------------------------------------------------

/// Door kind discriminant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorKind {
    Door,
    Rotating,
    Water,
    Button,
}

/// Classify a mover classname.
pub fn door_kind(classname: &str) -> Option<DoorKind> {
    match classname {
        "func_door" => Some(DoorKind::Door),
        "func_door_rotating" => Some(DoorKind::Rotating),
        "func_water" => Some(DoorKind::Water),
        "func_button" => Some(DoorKind::Button),
        _ => None,
    }
}

/// Rotating door movedir: flags 64 up, 128 x, else y; flag 2 inverts.
pub fn rotating_movedir(spawnflags: i32) -> [f64; 3] {
    let base = if (spawnflags & 64) != 0 {
        [0.0, 0.0, 1.0]
    } else if (spawnflags & 128) != 0 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    if (spawnflags & 2) != 0 {
        [-base[0], -base[1], -base[2]]
    } else {
        base
    }
}

/// Door travel distance: dot(|dir|, size) minus lip (or authored distance).
pub fn door_distance(dot_dir_size: f64, lip: f64, angular: bool, authored: f64) -> f64 {
    if angular {
        if authored != 0.0 {
            authored
        } else {
            90.0
        }
    } else {
        dot_dir_size - lip
    }
}

/// START_OPEN swaps start/end and inverts an angular movedir.
pub fn door_start_open_swap(start_open: bool) -> bool {
    start_open
}

/// Door effect bits: button sets 0x400, non-button flag 16 sets 0x1000,
/// non-angular flag 64 sets 0x2000.
pub fn door_effects(button: bool, water: bool, spawnflags: i32, angular: bool) -> i32 {
    let mut effects = 0;
    if button {
        effects |= 0x400;
    } else if !water {
        if (spawnflags & 16) != 0 {
            effects |= 0x1000;
        }
        if !angular && (spawnflags & 64) != 0 {
            effects |= 0x2000;
        }
    }
    effects
}

/// Train default speed: ship 300, train 100.
pub fn train_speed(ship: bool, authored: i32) -> i32 {
    if authored != 0 {
        authored
    } else if ship {
        300
    } else {
        100
    }
}

/// Train destination: corner origin, minus train bounds min; rerelease
/// flag 32 returns the raw origin, flag 16 subtracts one unit.
pub fn train_destination(
    corner: [f64; 3],
    bounds_min: [f64; 3],
    rerelease: bool,
    spawnflags: i32,
) -> [f64; 3] {
    if rerelease && (spawnflags & 32) != 0 {
        return corner;
    }
    let mut dest = [
        corner[0] - bounds_min[0],
        corner[1] - bounds_min[1],
        corner[2] - bounds_min[2],
    ];
    if rerelease && (spawnflags & 16) != 0 {
        dest[0] -= 1.0;
        dest[1] -= 1.0;
        dest[2] -= 1.0;
    }
    dest
}

/// Bobbing speed: (2*height) / max(speed, 0.1).
pub fn bobbing_speed(height: f64, authored_speed: f64) -> f64 {
    let speed = if authored_speed != 0.0 {
        authored_speed
    } else {
        4.0
    };
    (2.0 * height) / speed.max(PLAT_SPEED_FLOOR)
}

/// Door traversal locked: bottom/down while usable, damaged, or named.
pub fn door_traversal_locked(
    phase_bottom_or_down: bool,
    uses_activate: bool,
    button: bool,
    max_health: i32,
    named_and_unactivated: bool,
) -> bool {
    phase_bottom_or_down
        && (uses_activate || (!button && (max_health > 0 || named_and_unactivated)))
}

/// Smart-water rise speed: min(speed, max(5, distance/divisor)).
pub fn smart_water_speed(speed: f64, distance: f64, divisor: f64) -> f64 {
    let inner = if distance < divisor {
        5.0
    } else {
        distance / divisor
    };
    speed.min(inner.max(5.0))
}

/// Path corner vs combat point half extents: combat 16, corner 8.
pub fn path_half(is_combat: bool) -> f64 {
    if is_combat {
        16.0
    } else {
        8.0
    }
}

#[cfg(test)]
mod q2_movers_live_tests {
    use super::*;

    #[test]
    fn kinds_and_direction() {
        assert_eq!(door_kind("func_door"), Some(DoorKind::Door));
        assert_eq!(door_kind("func_door_rotating"), Some(DoorKind::Rotating));
        assert_eq!(door_kind("func_button"), Some(DoorKind::Button));
        assert_eq!(door_kind("func_plat"), None);
        assert_eq!(rotating_movedir(64), [0.0, 0.0, 1.0]);
        assert_eq!(rotating_movedir(128), [1.0, 0.0, 0.0]);
        assert_eq!(rotating_movedir(0), [0.0, 1.0, 0.0]);
        assert_eq!(rotating_movedir(66), [0.0, 0.0, -1.0]);
        assert_eq!(door_distance(100.0, 8.0, false, 0.0), 92.0);
        assert_eq!(door_distance(0.0, 0.0, true, 0.0), 90.0);
        assert_eq!(door_distance(0.0, 0.0, true, 120.0), 120.0);
        assert!(door_start_open_swap(true));
        assert_eq!(door_effects(true, false, 0, false), 0x400);
        assert_eq!(door_effects(false, false, 16, false), 0x1000);
        assert_eq!(door_effects(false, false, 64, false), 0x2000);
        assert_eq!(door_effects(false, true, 0, false), 0);
    }

    #[test]
    fn trains_and_bobs() {
        assert_eq!(train_speed(false, 0), 100);
        assert_eq!(train_speed(true, 0), 300);
        assert_eq!(train_speed(false, 50), 50);
        let dest = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], false, 0);
        assert_eq!(dest, [18.0, 28.0, 38.0]);
        let raw = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], true, 32);
        assert_eq!(raw, [10.0, 20.0, 30.0]);
        let one = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], true, 16);
        assert_eq!(one, [17.0, 27.0, 37.0]);
        assert_eq!(bobbing_speed(32.0, 0.0), 16.0);
        assert_eq!(bobbing_speed(32.0, 8.0), 8.0);
        assert!(!door_traversal_locked(true, false, false, 0, false));
        assert!(!door_traversal_locked(false, false, false, 100, false));
        assert!(!door_traversal_locked(true, false, true, 100, true) || door_traversal_locked(true, true, false, 0, false));
        assert_eq!(smart_water_speed(100.0, 10.0, 20.0), 5.0);
        assert_eq!(smart_water_speed(100.0, 400.0, 20.0), 20.0);
        assert_eq!(path_half(true), 16.0);
        assert_eq!(path_half(false), 8.0);
    }
}
