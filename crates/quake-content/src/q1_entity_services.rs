// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 entity-services kernels. Pure core of
//! `src/content/q1/foundation/entity-services.ts`: punch decay,
//! time rounding, spawn ammo, and radius damage are exact.

pub const MESSAGE_ALL_PLAYERS: i32 = 8388608;
pub const GRENADE_FIX_INTERVAL: f64 = 0.05;
pub const EXPLOSION_REMOVE_FRAME: i32 = 6;
pub const EXPLOSION_FRAME_INTERVAL: f64 = 0.1;
/// Radius damage halves for self and shamblers.
pub const SHAMBLER_RADIUS_HALF: f64 = 0.5;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// QC time setter rounds to binary32.
pub fn qc_time(value: f64) -> f64 {
    f(value)
}

/// DropPunchAngle: normalize the punch, decay the magnitude by
/// 10 * elapsed, clamp at zero, scale.
pub fn drop_punch(angles: [f64; 3], elapsed: f64) -> [f64; 3] {
    let magnitude = (angles[0] * angles[0] + angles[1] * angles[1] + angles[2] * angles[2]).sqrt();
    let unit = if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [
            f(angles[0] / magnitude),
            f(angles[1] / magnitude),
            f(angles[2] / magnitude),
        ]
    };
    let remaining = f(magnitude - f(10.0 * f(elapsed))).max(0.0);
    [
        f(unit[0] * remaining),
        f(unit[1] * remaining),
        f(unit[2] * remaining),
    ]
}

/// Explosion frame think: remove at frame >= 6.
pub fn explosion_removes(frame: i32) -> bool {
    frame >= EXPLOSION_REMOVE_FRAME
}

/// Starting ammo table: shells 25/100, nails 0/100, rockets 0/100,
/// cells 0/100.
pub const START_AMMO: [(&str, i32, i32); 4] = [
    ("q1:ammo/shells", 25, 100),
    ("q1:ammo/nails", 0, 100),
    ("q1:ammo/rockets", 0, 100),
    ("q1:ammo/cells", 0, 100),
];

/// Ammunition of the id1 weapons.
pub fn ammo_item(weapon: &str) -> Option<&'static str> {
    match weapon {
        "shotgun" | "supershotgun" => Some("q1:ammo/shells"),
        "nailgun" | "supernailgun" => Some("q1:ammo/nails"),
        "grenadelauncher" | "rocketlauncher" => Some("q1:ammo/rockets"),
        "lightning" => Some("q1:ammo/cells"),
        _ => None,
    }
}

/// Initial maxHealth: rerelease nightmare singleplayer gets 50.
pub fn initial_max_health(rerelease: bool, skill: i32, deathmatch: i32) -> i32 {
    if rerelease && skill == 3 && deathmatch == 0 {
        50
    } else {
        100
    }
}

/// Radius damage points: amount - half distance, halved self/shambler.
pub fn radius_points(amount: f64, distance: f64, self_damage: bool, shambler: bool) -> i32 {
    let mut points = f(amount - f(0.5 * distance));
    if self_damage {
        points *= 0.5;
    }
    if shambler {
        points *= 0.5;
    }
    f(points) as i32
}

/// MESSAGE_ALL_PLAYERS spawnflag test.
pub fn message_all_players(spawnflags: i32) -> bool {
    (spawnflags & MESSAGE_ALL_PLAYERS) != 0
}

/// Dynamic slot start: maxClients + 1.
pub fn next_dynamic_slot(max_clients: i32) -> i32 {
    max_clients + 1
}

#[cfg(test)]
mod q1_entity_services_tests {
    use super::*;

    #[test]
    fn punch_and_time() {
        assert_eq!(qc_time(1.5), 1.5);
        assert_eq!(drop_punch([3.0, 4.0, 0.0], 0.0), [3.0, 4.0, 0.0]);
        assert_eq!(drop_punch([3.0, 4.0, 0.0], 1.0), [0.0, 0.0, 0.0]);
        assert_eq!(drop_punch([0.0, 0.0, 0.0], 0.5), [0.0, 0.0, 0.0]);
        let decayed = drop_punch([0.0, 30.0, 40.0], 1.0);
        assert!(decayed[1] > 0.0 && decayed[2] > 0.0);
        assert!(explosion_removes(6));
        assert!(!explosion_removes(5));
    }

    #[test]
    fn ammo_and_damage() {
        assert_eq!(START_AMMO.len(), 4);
        assert_eq!(START_AMMO[0], ("q1:ammo/shells", 25, 100));
        assert_eq!(ammo_item("shotgun"), Some("q1:ammo/shells"));
        assert_eq!(ammo_item("supershotgun"), Some("q1:ammo/shells"));
        assert_eq!(ammo_item("nailgun"), Some("q1:ammo/nails"));
        assert_eq!(ammo_item("supernailgun"), Some("q1:ammo/nails"));
        assert_eq!(ammo_item("grenadelauncher"), Some("q1:ammo/rockets"));
        assert_eq!(ammo_item("rocketlauncher"), Some("q1:ammo/rockets"));
        assert_eq!(ammo_item("lightning"), Some("q1:ammo/cells"));
        assert_eq!(ammo_item("axe"), None);
        assert_eq!(initial_max_health(true, 3, 0), 50);
        assert_eq!(initial_max_health(true, 3, 1), 100);
        assert_eq!(initial_max_health(false, 3, 0), 100);
        assert_eq!(radius_points(100.0, 40.0, false, false), 80);
        assert_eq!(radius_points(100.0, 40.0, true, false), 40);
        assert_eq!(radius_points(100.0, 40.0, false, true), 40);
        assert_eq!(radius_points(100.0, 40.0, true, true), 20);
        assert!(message_all_players(MESSAGE_ALL_PLAYERS));
        assert!(!message_all_players(1));
        assert_eq!(MESSAGE_ALL_PLAYERS, 8388608);
        assert_eq!(GRENADE_FIX_INTERVAL, 0.05);
        assert_eq!(next_dynamic_slot(16), 17);
    }
}
