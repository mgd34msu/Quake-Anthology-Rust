// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack monster helpers. Pure core of
//! `src/content/q1/missionpacks/monsters/helpers.ts` and the constant parts of
//! `paths.ts`. World-touching operations (trace, damage, sound) stay host-bound.

/// Eye offset for a non-player actor: view_ofs field or hull default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeOffset {
    pub view_ofs: f64,
}

/// `helpers.ts` eye fallback: player 22, movementFlags&2 -> 10, else 25.
pub fn eye_offset(is_player: bool, has_view_ofs: bool, movement_flags: u32) -> f64 {
    if has_view_ofs {
        return 0.0;
    }
    if is_player {
        22.0
    } else if movement_flags & 2 != 0 {
        10.0
    } else {
        25.0
    }
}

/// Bounds center used by radius queries and the eel zap.
pub fn bounds_center(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ]
}

/// `radiusActors`: actors whose bounds center is within radius, reversed.
pub fn radius_actors(
    sorted_actors: &[(bool, [f64; 3])],
    origin: [f64; 3],
    radius: f64,
) -> Vec<usize> {
    let mut found: Vec<usize> = sorted_actors
        .iter()
        .enumerate()
        .filter_map(|(index, (has_body_and_solid, center))| {
            let dx = origin[0] - center[0];
            let dy = origin[1] - center[1];
            let dz = origin[2] - center[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            (*has_body_and_solid && distance <= radius).then_some(index)
        })
        .collect();
    found.reverse();
    found
}

/// Eel zap damage: `45 - max(0, 0.5 * distance)`, halved against self.
pub fn eel_zap_points(distance: f64, is_self: bool) -> f64 {
    let mut points = 45.0 - (0.5 * distance).max(0.0);
    if is_self {
        points *= 0.5;
    }
    points
}

/// Eel zap target gate: not a monster_eel, must have movement flag 16.
pub fn eel_zap_targets(classname: &str, movement_flags: u32) -> bool {
    classname != "monster_eel" && movement_flags & 16 != 0
}

/// Rogue combo enable gate: powered absent, base and ammo present.
pub fn combo_eligible(powered: i32, base: i32, ammo: i32) -> bool {
    powered == 0 && base > 0 && ammo > 0
}

/// Random powerup type by roll: 0.2 bands.
pub fn random_powerup_type(rand: f64) -> &'static str {
    if rand < 0.2 {
        "item_powerup_shield"
    } else if rand < 0.4 {
        "item_powerup_belt"
    } else if rand < 0.6 {
        "item_artifact_invulnerability"
    } else if rand < 0.8 {
        "item_artifact_invisibility"
    } else {
        "item_artifact_super_damage"
    }
}

/// Missile default lifetime (`seconds = 5`).
pub const MISSILE_LIFETIME: f64 = 5.0;
/// Drop-to-floor trace length.
pub const DROP_TO_FLOOR_Z: f64 = -256.0;
/// Human bounds (min/max).
pub const HUMAN_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]);
/// Hull bounds (min/max).
pub const HULL_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
/// path_follow2 trigger bounds (min/max).
pub const PATH_FOLLOW2_BOUNDS: ([f64; 3], [f64; 3]) = ([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]);
/// Path fallback pause (pauseUntil = time + 999999).
pub const PATH_PAUSE_FALLBACK: f64 = 999999.0;
/// Wetsuit refresh after a successful follow (time + 2).
pub const WETSUIT_REFRESH: f64 = 2.0;

/// Eel zap radius (85).
pub const EEL_ZAP_RADIUS: f64 = 85.0;

#[cfg(test)]
mod missionpack_helpers_tests {
    use super::*;

    #[test]
    fn eye_offsets() {
        assert_eq!(eye_offset(true, false, 0), 22.0);
        assert_eq!(eye_offset(false, false, 2), 10.0);
        assert_eq!(eye_offset(false, false, 0), 25.0);
        assert_eq!(eye_offset(false, true, 0), 0.0);
    }

    #[test]
    fn radius_and_zap() {
        let origin = [0.0, 0.0, 0.0];
        let actors: Vec<(bool, [f64; 3])> = vec![
            (true, [10.0, 0.0, 0.0]),
            (true, [100.0, 0.0, 0.0]),
            (false, [20.0, 0.0, 0.0]),
        ];
        assert_eq!(radius_actors(&actors, origin, 50.0), vec![0]);
        assert_eq!(eel_zap_points(10.0, false), 40.0);
        assert_eq!(eel_zap_points(100.0, false), -5.0);
        assert_eq!(eel_zap_points(10.0, true), 20.0);
        assert!(eel_zap_targets("monster_grunt", 16));
        assert!(!eel_zap_targets("monster_eel", 16));
        assert!(!eel_zap_targets("monster_grunt", 0));
        assert_eq!(
            bounds_center([-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]),
            [0.0, 0.0, 8.0]
        );
        assert_eq!(HUMAN_BOUNDS.1[2], 40.0);
        assert_eq!(PATH_FOLLOW2_BOUNDS.1[0], 8.0);
        assert_eq!(MISSILE_LIFETIME, 5.0);
        assert_eq!(DROP_TO_FLOOR_Z, -256.0);
        assert_eq!(EEL_ZAP_RADIUS, 85.0);
        assert_eq!(PATH_PAUSE_FALLBACK, 999999.0);
        assert_eq!(WETSUIT_REFRESH, 2.0);
    }
}
