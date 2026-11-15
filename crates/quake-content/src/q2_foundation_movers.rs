// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 doors, trains, buttons, water, bobbing, rotating. Port of the pure core
//! of `src/content/q2/foundation/movers.ts` (g_func.c). Think/use/touch
//! callbacks are host wiring; the spawn/geometry math is exact.

/// Door speed defaults: button 40, water 25, else 100. Deathmatch doubles
/// plain (non-button, non-angular, non-water) doors.
pub fn door_speed(
    button: bool,
    angular: bool,
    water: bool,
    deathmatch: bool,
    authored: f64,
) -> f64 {
    if authored != 0.0 {
        return authored;
    }
    let base = if button {
        40.0
    } else if water {
        25.0
    } else {
        100.0
    };
    if !button && !angular && !water && deathmatch {
        base * 2.0
    } else {
        base
    }
}

/// Angular door movedir from spawnflags: 64 -> up, 128 -> +X, else +Y;
/// flag 2 negates.
pub fn angular_movedir(spawnflags: i32) -> [f64; 3] {
    let mut base = if spawnflags & 64 != 0 {
        [0.0, 0.0, 1.0]
    } else if spawnflags & 128 != 0 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    if spawnflags & 2 != 0 {
        base = [-base[0], -base[1], -base[2]];
    }
    base
}

/// Func_rotating movedir: 4 -> up, 8 -> +X, else +Y; flag 2 negates.
pub fn rotating_movedir(spawnflags: i32) -> [f64; 3] {
    let mut base = if spawnflags & 4 != 0 {
        [0.0, 0.0, 1.0]
    } else if spawnflags & 8 != 0 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    if spawnflags & 2 != 0 {
        base = [-base[0], -base[1], -base[2]];
    }
    base
}

/// Door travel distance: |movedir|-weighted size minus the lip field
/// (default 4 button, 0 water, 8 else). Angular doors use the distance field
/// (default 90).
pub fn door_distance(
    size: [f64; 3],
    movedir_abs: [f64; 3],
    lip: f64,
    button: bool,
    water: bool,
    angular: bool,
    distance_field: f64,
) -> f64 {
    if angular {
        if distance_field != 0.0 {
            distance_field
        } else {
            90.0
        }
    } else {
        let lip = if lip != 0.0 {
            lip
        } else if button {
            4.0
        } else if water {
            0.0
        } else {
            8.0
        };
        movedir_abs[0] * size[0] + movedir_abs[1] * size[1] + movedir_abs[2] * size[2] - lip
    }
}

/// START_OPEN (flag 1) swaps start/end.
pub fn start_open_swap(start: [f64; 3], end: [f64; 3], spawnflags: i32) -> ([f64; 3], [f64; 3]) {
    if spawnflags & 1 != 0 {
        (end, start)
    } else {
        (start, end)
    }
}

/// Door effects bits: button 0x400; flag 16 -> 0x1000; non-angular flag 64 ->
/// 0x2000.
pub fn door_effects(button: bool, water: bool, angular: bool, spawnflags: i32) -> i32 {
    if button {
        0x400
    } else if water {
        0
    } else {
        (if spawnflags & 16 != 0 { 0x1000 } else { 0 })
            | (if !angular && spawnflags & 64 != 0 {
                0x2000
            } else {
                0
            })
    }
}

/// Door sound defaults: water, button, and regular triples.
pub fn door_sound_defaults(water: bool, button: bool) -> [&'static str; 3] {
    if water {
        ["world/mov_watr.wav", "", "world/stp_watr.wav"]
    } else if button {
        ["switches/butn2.wav", "", ""]
    } else {
        [
            "doors/dr1_strt.wav",
            "doors/dr1_mid.wav",
            "doors/dr1_end.wav",
        ]
    }
}

/// Sound enable: water needs sounds 1|2, others anything but 1.
pub fn door_sound_enabled(water: bool, sounds: i32) -> bool {
    if water {
        sounds == 1 || sounds == 2
    } else {
        sounds != 1
    }
}

/// Rerelease sound select: authored value wins ("0"/" " mean silent),
/// else the enabled default.
pub fn door_sound_select<'a>(
    authored: Option<&'a str>,
    enabled: bool,
    default: &'a str,
) -> &'a str {
    match authored {
        Some(value) => {
            if value == "0" || value == " " {
                ""
            } else {
                value
            }
        }
        None => {
            if enabled {
                default
            } else {
                ""
            }
        }
    }
}

/// Team speed equalization: every member scales to the slowest travel time.
pub fn team_speeds(distances: &[f64], speeds: &[f64]) -> (f64, Vec<f64>) {
    let shortest = distances.iter().fold(f64::INFINITY, |a, d| a.min(d.abs()));
    let time = shortest / speeds[0];
    if time <= 0.0 {
        return (time, speeds.to_vec());
    }
    let mut out = Vec::with_capacity(speeds.len());
    for (i, &distance) in distances.iter().enumerate() {
        let speed = distance.abs() / time;
        out.push(speed);
        let _ = i;
    }
    (time, out)
}

/// Door trigger box: team bounds inflated by 60 on x/y.
pub fn door_trigger_bounds(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [min[0] - 60.0, min[1] - 60.0, min[2]],
        [max[0] + 60.0, max[1] + 60.0, max[2]],
    )
}

/// Smart water rise speed: at least 5, capped at the door speed, divisor
/// scaled once past the water divisor distance.
pub fn smart_water_speed(distance: f64, divisor: f64, door_speed: f64) -> f64 {
    door_speed.min(5.0_f64.max(if distance < divisor {
        5.0
    } else {
        distance / divisor
    }))
}

/// Train destination: rerelease flag 32 returns the target origin raw;
/// otherwise origin minus the train bounds min, rerelease flag 16 subtracts
/// 1 per axis.
pub fn train_destination(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    rerelease: bool,
    spawnflags: i32,
) -> [f64; 3] {
    if rerelease && spawnflags & 32 != 0 {
        return origin;
    }
    let mut dest = [
        origin[0] - bounds_min[0],
        origin[1] - bounds_min[1],
        origin[2] - bounds_min[2],
    ];
    if rerelease && spawnflags & 16 != 0 {
        dest = [dest[0] - 1.0, dest[1] - 1.0, dest[2] - 1.0];
    }
    dest
}

/// Bobbing ping-pong speed: 2 * height / max(speed field, 0.1).
pub fn bobbing_speed(height: f64, speed_field: f64) -> f64 {
    (2.0 * height) / speed_field.max(0.1)
}

/// Bobbing height default: 32; movedir defaults to +Z when unrotated.
pub const BOBBING_DEFAULT_HEIGHT: f64 = 32.0;

/// Door traversal lock: bottom/down phase with (use is the activator) or
/// (not a button and (health > 0 or (targetname set and not activated))).
pub fn door_locked(
    phase: &str,
    use_is_activator: bool,
    button: bool,
    max_health: f64,
    has_targetname: bool,
    activated: bool,
) -> bool {
    if phase != "bottom" && phase != "down" {
        return false;
    }
    use_is_activator || (!button && (max_health > 0.0 || (has_targetname && !activated)))
}

#[cfg(test)]
mod doors_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn speed_cases() {
        assert!(near(door_speed(true, false, false, false, 0.0), 40.0));
        assert!(near(door_speed(false, false, true, false, 0.0), 25.0));
        assert!(near(door_speed(false, false, false, true, 0.0), 200.0));
        assert!(near(door_speed(false, false, false, false, 55.0), 55.0));
        assert_eq!(angular_movedir(64), [0.0, 0.0, 1.0]);
        assert_eq!(angular_movedir(128), [1.0, 0.0, 0.0]);
        assert_eq!(angular_movedir(0), [0.0, 1.0, 0.0]);
        assert_eq!(angular_movedir(2), [0.0, -1.0, 0.0]);
        assert_eq!(rotating_movedir(4), [0.0, 0.0, 1.0]);
        assert_eq!(rotating_movedir(8), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn distance_cases() {
        // size 100x50x20 along +X: 100 - 8 = 92
        assert!(near(
            door_distance(
                [100.0, 50.0, 20.0],
                [1.0, 0.0, 0.0],
                0.0,
                false,
                false,
                false,
                0.0
            ),
            92.0
        ));
        assert!(near(
            door_distance(
                [100.0, 50.0, 20.0],
                [1.0, 0.0, 0.0],
                0.0,
                true,
                false,
                false,
                0.0
            ),
            96.0
        ));
        assert!(near(
            door_distance(
                [100.0, 50.0, 20.0],
                [1.0, 0.0, 0.0],
                0.0,
                false,
                true,
                false,
                0.0
            ),
            100.0
        ));
        assert!(near(
            door_distance(
                [10.0, 10.0, 10.0],
                [1.0, 0.0, 0.0],
                0.0,
                false,
                false,
                true,
                0.0
            ),
            90.0
        ));
        assert!(near(
            door_distance(
                [10.0, 10.0, 10.0],
                [1.0, 0.0, 0.0],
                0.0,
                false,
                false,
                true,
                45.0
            ),
            45.0
        ));
        assert_eq!(door_effects(true, false, false, 0), 0x400);
        assert_eq!(door_effects(false, false, false, 80), 0x3000);
        assert_eq!(door_effects(false, false, true, 64), 0);
        let (s, e) = start_open_swap([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 1);
        assert_eq!(s, [4.0, 5.0, 6.0]);
        assert_eq!(e, [1.0, 2.0, 3.0]);
        let (s, _) = start_open_swap([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 0);
        assert_eq!(s, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn sound_team_cases() {
        assert_eq!(door_sound_defaults(true, false)[0], "world/mov_watr.wav");
        assert_eq!(door_sound_defaults(false, true)[0], "switches/butn2.wav");
        assert_eq!(door_sound_defaults(false, false)[2], "doors/dr1_end.wav");
        assert!(door_sound_enabled(true, 2));
        assert!(!door_sound_enabled(true, 3));
        assert!(door_sound_enabled(false, 0));
        assert_eq!(door_sound_select(None, true, "d.wav"), "d.wav");
        assert_eq!(door_sound_select(None, false, "d.wav"), "");
        assert_eq!(door_sound_select(Some("0"), true, "d.wav"), "");
        assert_eq!(door_sound_select(Some("x.wav"), true, "d.wav"), "x.wav");
        let (time, speeds) = team_speeds(&[100.0, 200.0], &[50.0, 100.0]);
        assert!(near(time, 2.0) && speeds == [50.0, 100.0]);
        let (lo, hi) = door_trigger_bounds([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
        assert_eq!(lo, [-60.0, -60.0, 0.0]);
        assert_eq!(hi, [70.0, 70.0, 10.0]);
    }

    #[test]
    fn train_bob_cases() {
        assert_eq!(smart_water_speed(100.0, 20.0, 25.0), 5.0);
        assert!(near(smart_water_speed(2000.0, 20.0, 100.0), 100.0));
        assert_eq!(
            train_destination([100.0, 100.0, 100.0], [10.0, 10.0, 10.0], false, 0),
            [90.0, 90.0, 90.0]
        );
        assert_eq!(
            train_destination([100.0, 100.0, 100.0], [10.0, 10.0, 10.0], true, 32),
            [100.0, 100.0, 100.0]
        );
        assert_eq!(
            train_destination([100.0, 100.0, 100.0], [10.0, 10.0, 10.0], true, 16),
            [89.0, 89.0, 89.0]
        );
        assert!(near(bobbing_speed(32.0, 4.0), 16.0));
        assert!(near(bobbing_speed(32.0, 0.0), 640.0));
        assert!(door_locked("bottom", false, false, 0.0, true, false));
        assert!(!door_locked("top", false, false, 0.0, true, false));
    }
}
