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

pub const SHOTGUN_DAMAGE: i32 = 10;
pub const RAIL_DAMAGE: i32 = 100;
pub const RAIL_PENETRATION_LIMIT: i32 = 4;
pub const SHOTGUN_SEED_MASK: i32 = 255;
pub const AWARD_TIME: i32 = 2000;

/// Shotgun event seed: `rand & 255` (`q3ShotgunFire`).
pub fn shotgun_seed(rand: i32) -> i32 {
    rand & SHOTGUN_SEED_MASK
}

/// Railgun loop gate: penetrate while `penetrated < 4`.
pub fn rail_penetration_ok(penetrated: i32) -> bool {
    penetrated < RAIL_PENETRATION_LIMIT
}

/// `q3RailStatistics` result: streak bookkeeping after one rail shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailStatistics {
    pub streak: i32,
    pub hits: i32,
    pub impressive_count: i32,
    pub reward_until: i32,
    pub awarded: bool,
}

/// Rail streak: two accuracy hits in a row earn an impressive, consuming
/// both from the streak. Zero hits reset the streak without touching the
/// saved counters (`q3RailStatistics`).
pub fn rail_statistics(streak: i32, hits: i32, impressive_count: i32, reward_until: i32, hits_this_shot: i32, time: i32) -> RailStatistics {
    if hits_this_shot == 0 {
        return RailStatistics {
            streak: 0,
            hits,
            impressive_count,
            reward_until,
            awarded: false,
        };
    }
    let streak = streak.wrapping_add(hits_this_shot);
    let awarded = streak >= 2;
    RailStatistics {
        streak: if awarded { streak - 2 } else { streak },
        hits: hits.wrapping_add(1),
        impressive_count: if awarded { impressive_count.wrapping_add(1) } else { impressive_count },
        reward_until: if awarded { time.wrapping_add(AWARD_TIME) } else { reward_until },
        awarded,
    }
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

    #[test]
    fn shotgun_and_rail() {
        assert_eq!(SHOTGUN_DAMAGE, 10);
        assert_eq!(RAIL_DAMAGE, 100);
        assert_eq!(shotgun_seed(511), 255);
        assert_eq!(shotgun_seed(256), 0);
        assert_eq!(shotgun_seed(1234), 1234 & 255);
        assert!(rail_penetration_ok(3));
        assert!(!rail_penetration_ok(4));
        let zero = rail_statistics(5, 9, 2, 8000, 0, 9000);
        assert_eq!(zero.streak, 0);
        assert_eq!(zero.hits, 9);
        assert_eq!(zero.impressive_count, 2);
        assert_eq!(zero.reward_until, 8000);
        assert!(!zero.awarded);
        let first = rail_statistics(0, 0, 0, 0, 1, 1000);
        assert_eq!(first.streak, 1);
        assert_eq!(first.hits, 1);
        assert!(!first.awarded);
        let second = rail_statistics(first.streak, first.hits, first.impressive_count, first.reward_until, 1, 1000);
        assert!(second.awarded);
        assert_eq!(second.streak, 0);
        assert_eq!(second.hits, 2);
        assert_eq!(second.impressive_count, 1);
        assert_eq!(second.reward_until, 3000);
        let double = rail_statistics(1, 4, 1, 3000, 2, 5000);
        assert!(double.awarded);
        assert_eq!(double.streak, 1);
        assert_eq!(double.reward_until, 7000);
    }
}
