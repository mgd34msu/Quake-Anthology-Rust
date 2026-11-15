// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 hitscan kernels. Pure core of
//! `src/content/q3/base/game/hitscan.ts` (Bullet_Fire et al): trace loop
//! bounds, gauntlet/lightning ranges and damages, reflection reach.

pub const TRACE_LOOP: i32 = 10;
pub const GAUNTLET_RANGE: f64 = 32.0;
pub const GAUNTLET_DAMAGE: i32 = 50;
pub const LIGHTNING_RANGE: f64 = 768.0;
pub const LIGHTNING_DAMAGE: i32 = 8;
pub const REFLECTION_REACH: f64 = 8192.0;
pub const SURF_NOIMPACT: i32 = 0x10;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Accuracy hit gate: damageable other player, alive, team-split.
pub fn accuracy_hit(
    team_game: bool,
    damageable: bool,
    same_actor: bool,
    player: bool,
    other_player: bool,
    health: i32,
    same_team: bool,
) -> bool {
    damageable && !same_actor && player && other_player && health > 0 && (!team_game || !same_team)
}

/// No-impact surface gate.
pub fn no_impact(surface_flags: i32) -> bool {
    (surface_flags & SURF_NOIMPACT) != 0
}

/// Bullet damage: amount * quad, int-truncated.
pub fn bullet_damage(amount: f64, quad: f64) -> i32 {
    f(f(amount) * quad) as i32
}

/// Lightning endpoint: muzzle + forward * 768.
pub fn lightning_end(muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + forward[0] * LIGHTNING_RANGE,
        muzzle[1] + forward[1] * LIGHTNING_RANGE,
        muzzle[2] + forward[2] * LIGHTNING_RANGE,
    ]
}

/// Gauntlet endpoint: muzzle + forward * 32.
pub fn gauntlet_end(muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + forward[0] * GAUNTLET_RANGE,
        muzzle[1] + forward[1] * GAUNTLET_RANGE,
        muzzle[2] + forward[2] * GAUNTLET_RANGE,
    ]
}

/// Reflection endpoint: point + normalized reflection * 8192.
pub fn reflected_end(start: [f64; 3], point: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let incoming = [
        point[0] - start[0],
        point[1] - start[1],
        point[2] - start[2],
    ];
    let dot = incoming[0] * direction[0] + incoming[1] * direction[1] + incoming[2] * direction[2];
    let refl = [
        incoming[0] + direction[0] * (-2.0 * dot),
        incoming[1] + direction[1] * (-2.0 * dot),
        incoming[2] + direction[2] * (-2.0 * dot),
    ];
    let length = (refl[0] * refl[0] + refl[1] * refl[1] + refl[2] * refl[2]).sqrt();
    let normalized = if length == 0.0 {
        refl
    } else {
        [refl[0] / length, refl[1] / length, refl[2] / length]
    };
    [
        point[0] + normalized[0] * REFLECTION_REACH,
        point[1] + normalized[1] * REFLECTION_REACH,
        point[2] + normalized[2] * REFLECTION_REACH,
    ]
}

#[cfg(test)]
mod q3_hitscan_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(TRACE_LOOP, 10);
        assert_eq!(GAUNTLET_RANGE, 32.0);
        assert_eq!(GAUNTLET_DAMAGE, 50);
        assert_eq!(LIGHTNING_RANGE, 768.0);
        assert_eq!(LIGHTNING_DAMAGE, 8);
        assert_eq!(REFLECTION_REACH, 8192.0);
        assert_eq!(SURF_NOIMPACT, 0x10);
    }

    #[test]
    fn fire() {
        assert!(accuracy_hit(false, true, false, true, true, 10, false));
        assert!(!accuracy_hit(false, false, false, true, true, 10, false));
        assert!(!accuracy_hit(false, true, true, true, true, 10, false));
        assert!(!accuracy_hit(true, true, false, true, true, 10, true));
        assert!(!accuracy_hit(true, true, false, true, true, 0, false));
        assert!(!no_impact(0));
        assert!(no_impact(0x10));
        assert_eq!(bullet_damage(10.0, 3.0), 30);
        assert_eq!(
            lightning_end([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [768.0, 0.0, 0.0]
        );
        assert_eq!(
            gauntlet_end([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            [0.0, 32.0, 0.0]
        );
        let end = reflected_end([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((end[0] - (10.0 - 8192.0)).abs() < 1e-6);
        assert!(end[1].abs() < 1e-9);
        assert!(end[2].abs() < 1e-9);
    }
}
