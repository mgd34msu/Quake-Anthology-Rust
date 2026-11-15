// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Hipnotic hazard kernels. Pure core of
//! `src/content/q1/missionpacks/world/hipnotic-hazards.ts`. Trace, particle,
//! and damage delivery stay host-bound.

/// Scan gate: flag 128 excludes (e.g. flying/trigger bodies).
pub fn scan_excluded(movement_flags: u32) -> bool {
    movement_flags & 128 != 0
}

/// Scan gate for non-players without monster inclusion.
pub fn scan_monster_gate(is_player: bool, include_monsters: bool, movement_flags: u32) -> bool {
    is_player || include_monsters || movement_flags & 32 != 0
}

/// Lightning side-offset magnitude per unit of Y delta (16).
/// Mjolnir strike gate (`isStruckByMjolnir`): lightning entity
/// with count 1 targeting the actor.
/// Dormant spikemine removed in deathmatch (`registerDormantSpikemine`).
pub fn spikemine_removed(deathmatch: i32) -> bool {
    deathmatch != 0
}
/// Spikemine dormant bounds.
pub const SPIKEMINE_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

pub fn mjolnir_struck(classname: &str, count: i32, targets_actor: bool) -> bool {
    matches!(
        classname,
        "hipnotic_mjolnir_lightning" | "hipnotic_tesla_lightning"
    ) && count == 1
        && targets_actor
}

pub const LIGHTNING_SIDE: f64 = 16.0;
/// Lightning spark particles: color 225, count = damage * 4, z 100.
pub const LIGHTNING_COLOR: i32 = 225;
pub const LIGHTNING_COUNT_SCALE: f64 = 4.0;
pub const LIGHTNING_Z: f64 = 100.0;

/// Spike-mine target lead (target origin + 10 z).
pub const MINE_LEAD_Z: f64 = 10.0;
/// Spike-mine home speed: skill * 50 + (in front ? 50 : 150).
pub fn mine_speed(skill: i32, in_front: bool) -> f64 {
    skill as f64 * 50.0 + if in_front { 50.0 } else { 150.0 }
}

/// Spike-mine in-front dot gate (> 0.3).
pub const MINE_FRONT_DOT: f64 = 0.3;
/// Spike-mine re-search delay (search_time = time + 1.3).
pub const MINE_SEARCH_DELAY: f64 = 1.3;

/// Lightning bolt segmentation: length / 30, fractional trim (rem - 1) * 15.
pub fn bolt_trim(distance: f64) -> (f64, f64) {
    let segments = distance / 30.0;
    let remainder = segments - segments.floor();
    if remainder > 0.0 {
        let trim = (remainder - 1.0) * 15.0;
        (trim, -trim)
    } else {
        (0.0, 0.0)
    }
}

/// Tesla think delays.
pub const TESLA_IDLE: f64 = 0.25;
pub const TESLA_AFTER_FIRE: f64 = 1.0;
pub const TESLA_SETTLE: f64 = 0.2;
pub const TESLA_DONE: f64 = 0.1;
/// Tesla pull range slack (+10 on the number("distance") trace check).
pub const TESLA_RANGE_SLACK: f64 = 10.0;

#[cfg(test)]
mod hazards_tests {
    use super::*;

    #[test]
    fn gates_and_speeds() {
        assert!(scan_excluded(128));
        assert!(!scan_excluded(32));
        assert!(scan_monster_gate(true, false, 0));
        assert!(scan_monster_gate(false, true, 0));
        assert!(scan_monster_gate(false, false, 32));
        assert!(!scan_monster_gate(false, false, 0));
        assert_eq!(mine_speed(1, true), 100.0);
        assert_eq!(mine_speed(1, false), 200.0);
        assert_eq!(mine_speed(3, true), 200.0);
        let (start_trim, end_trim) = bolt_trim(45.0);
        assert!((start_trim - (-7.5)).abs() < 1e-9);
        assert!((end_trim - 7.5).abs() < 1e-9);
        assert_eq!(bolt_trim(60.0), (0.0, 0.0));
        assert!(mjolnir_struck("hipnotic_mjolnir_lightning", 1, true));
        assert!(mjolnir_struck("hipnotic_tesla_lightning", 1, true));
        assert!(!mjolnir_struck("hipnotic_mjolnir_lightning", 0, true));
        assert!(!mjolnir_struck("hipnotic_mjolnir_lightning", 1, false));
        assert!(!mjolnir_struck("plasma", 1, true));
        assert!(spikemine_removed(1));
        assert!(!spikemine_removed(0));
        assert_eq!(SPIKEMINE_BOUNDS.1, [32.0, 32.0, 64.0]);
        assert_eq!(LIGHTNING_COLOR, 225);
        assert_eq!(LIGHTNING_COUNT_SCALE, 4.0);
        assert_eq!(LIGHTNING_Z, 100.0);
        assert_eq!(MINE_FRONT_DOT, 0.3);
        assert_eq!(MINE_SEARCH_DELAY, 1.3);
        assert_eq!(TESLA_IDLE, 0.25);
        assert_eq!(TESLA_AFTER_FIRE, 1.0);
        assert_eq!(TESLA_SETTLE, 0.2);
        assert_eq!(TESLA_DONE, 0.1);
        assert_eq!(TESLA_RANGE_SLACK, 10.0);
    }
}
