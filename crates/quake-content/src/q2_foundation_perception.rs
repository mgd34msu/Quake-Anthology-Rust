// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation perception kernels. Pure core of
//! `src/content/q2/foundation/monsters/perception.ts` (`defaultCheckAttack`
//! ranges and chance profiles). Trace and entity wiring stay host-bound.

/// Normal attack chance profile.
pub const NORMAL_STAND: f64 = 0.7;
pub const NORMAL_MELEE: f64 = 0.4;
pub const NORMAL_NEAR: f64 = 0.25;
pub const NORMAL_MID: f64 = 0.06;
pub const NORMAL_FAR: f64 = 0.0;
pub const NORMAL_STRAFE: f64 = 1.0;
/// Melee reach: rerelease 20, classic 80.
pub fn melee_reach(rerelease: bool) -> f64 {
    if rerelease {
        20.0
    } else {
        80.0
    }
}
/// Rerelease ranged tiers: <=20 melee, <=440 near, <=940 mid, else far.
pub fn rerelease_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        NORMAL_STAND
    } else if distance <= 20.0 {
        NORMAL_MELEE
    } else if distance <= 440.0 {
        NORMAL_NEAR
    } else if distance <= 940.0 {
        NORMAL_MID
    } else {
        NORMAL_FAR
    }
}
/// Classic ranged tiers: standing 0.4, <500 0.1, <1000 0.02, else 0.
pub fn classic_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if distance < 500.0 {
        0.1
    } else if distance < 1000.0 {
        0.02
    } else {
        0.0
    }
}
/// Classic skill multiplier: skill 0 -> 0.5x, skill >= 2 -> 2x, else 1x.
pub fn skill_scale(skill: i32) -> f64 {
    if skill == 0 {
        0.5
    } else if skill >= 2 {
        2.0
    } else {
        1.0
    }
}
/// Classic ranged gate: distance >= 1000 refuses.
pub const CLASSIC_RANGE_GATE: f64 = 1000.0;
/// Classic attack cooldown after firing: 2 * random.
pub fn classic_cooldown(random: f64) -> f64 {
    2.0 * random
}
/// Skill-0 melee refusal roll (floor(random*4) != 0 refuses).
pub const SKILL0_DICE: f64 = 4.0;
/// Blind fire delay gate (<= 20).
pub const BLIND_DELAY: f64 = 20.0;

#[cfg(test)]
mod perception_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(NORMAL_STAND, 0.7);
        assert_eq!(NORMAL_MELEE, 0.4);
        assert_eq!(NORMAL_NEAR, 0.25);
        assert_eq!(NORMAL_MID, 0.06);
        assert_eq!(NORMAL_FAR, 0.0);
        assert_eq!(rerelease_chance(true, 10.0), 0.7);
        assert_eq!(rerelease_chance(false, 10.0), 0.4);
        assert_eq!(rerelease_chance(false, 400.0), 0.25);
        assert_eq!(rerelease_chance(false, 900.0), 0.06);
        assert_eq!(rerelease_chance(false, 2000.0), 0.0);
        assert_eq!(classic_chance(true, 10.0), 0.4);
        assert_eq!(classic_chance(false, 400.0), 0.1);
        assert_eq!(classic_chance(false, 900.0), 0.02);
        assert_eq!(classic_chance(false, 2000.0), 0.0);
        assert_eq!(skill_scale(0), 0.5);
        assert_eq!(skill_scale(1), 1.0);
        assert_eq!(skill_scale(2), 2.0);
        assert_eq!(skill_scale(3), 2.0);
        assert_eq!(melee_reach(true), 20.0);
        assert_eq!(melee_reach(false), 80.0);
        assert_eq!(classic_cooldown(0.5), 1.0);
        assert_eq!(CLASSIC_RANGE_GATE, 1000.0);
        assert_eq!(SKILL0_DICE, 4.0);
        assert_eq!(BLIND_DELAY, 20.0);
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): runner + perception decisions from
// `foundation/monsters/index.ts` and `perception.ts`.
// ---------------------------------------------------------------------------

/// Player-trail cap: 8 points.
pub const TRAIL_CAP: usize = 8;
/// Hostile stamp window after sighting: 1 s.
pub const HOSTILE_WINDOW: f64 = 1.0;
/// Sound-target freshness: 5 s.
pub const SOUND_FRESH: f64 = 5.0;

/// Sight recent window: classic 0.1 s, rerelease one frame.
pub fn sight_recent(now: f64, sight_time: Option<f64>, classic: bool, frame_seconds: f64) -> bool {
    match sight_time {
        Some(t) => {
            if classic {
                t >= now - 0.1
            } else {
                t >= now - frame_seconds
            }
        }
        None => false,
    }
}

/// `targetable`: live, alive, observed, and (visible or disguise violation).
pub fn targetable(live: bool, health: f64, notarget: bool, violating: bool) -> bool {
    live && health > 0.0 && (!notarget || violating)
}

/// Classic visual candidate gates.
pub fn visual_candidate_classic(
    distance: f64,
    light_level: Option<f64>,
    visible: bool,
    hostile_until: f64,
    now: f64,
    in_front: bool,
    good_guy: bool,
) -> bool {
    if distance >= 1000.0 {
        return false;
    }
    if let Some(light) = light_level {
        if light <= 5.0 {
            return false;
        }
    }
    if !visible {
        return false;
    }
    if distance >= 80.0 && distance < 500.0 && hostile_until < now && !in_front {
        return false;
    }
    if distance >= 500.0 && !in_front {
        return false;
    }
    !good_guy
}

/// Rerelease visual candidate gates.
pub fn visual_candidate_rerelease(
    distance: f64,
    hostile_until: f64,
    now: f64,
    spawnflags_suicide: bool,
    visible: bool,
    in_front: bool,
) -> bool {
    if distance > 940.0 {
        return false;
    }
    if distance <= 440.0 && hostile_until >= now && !spawnflags_suicide {
        return true;
    }
    visible && (distance <= 20.0 || in_front)
}

/// `findTarget` combat-point gate: combat points block attacks.
pub fn combat_point_blocks(combat_point: bool, rerelease: bool, target_distance: f64, has_enemy: bool) -> bool {
    if !combat_point {
        return false;
    }
    if !rerelease {
        return true;
    }
    has_enemy && target_distance > 100.0
}

/// `checkAttack` sound-target freshness gate: fresh (<5 s) refuses.
pub fn sound_target_fresh(now: f64, sound_time: f64) -> bool {
    now - sound_time <= SOUND_FRESH
}

/// Reroll for direction chase: rerelease requires an idle random change.
pub fn move_reroll(now: f64, random_change_time: f64, charging: bool, alternate_fly: bool, random: f64) -> bool {
    now >= random_change_time && !charging && !alternate_fly && (random * 4.0).floor() == 1.0
}

/// `closeEnough` with the 2-unit widening.
pub fn close_enough(
    body_origin: [f64; 3],
    body_min: [f64; 3],
    body_max: [f64; 3],
    target_origin: [f64; 3],
    target_min: [f64; 3],
    target_max: [f64; 3],
    distance: f64,
) -> bool {
    let d = distance + 2.0;
    let axis = |b0: f64, b1: f64, t0: f64, t1: f64| -> bool { t0 <= b1 + d && t1 >= b0 - d };
    axis(
        body_origin[0] + body_min[0],
        body_origin[0] + body_max[0],
        target_origin[0] + target_min[0],
        target_origin[0] + target_max[0],
    ) && axis(
        body_origin[1] + body_min[1],
        body_origin[1] + body_max[1],
        target_origin[1] + target_min[1],
        target_origin[1] + target_max[1],
    ) && axis(
        body_origin[2] + body_min[2],
        body_origin[2] + body_max[2],
        target_origin[2] + target_min[2],
        target_origin[2] + target_max[2],
    )
}

/// Classic pursuit reach: straight distance within step.
pub fn pursuit_reached_classic(d1: f64, step: f64) -> bool {
    d1 <= step
}

/// Rerelease pursuit reach: last sighting inside the mover bounds.
pub fn pursuit_reached_rerelease(sighting: [f64; 3], body_origin: [f64; 3], body_min: [f64; 3], body_max: [f64; 3]) -> bool {
    sighting[0] >= body_origin[0] + body_min[0]
        && sighting[0] <= body_origin[0] + body_max[0]
        && sighting[1] >= body_origin[1] + body_min[1]
        && sighting[1] <= body_origin[1] + body_max[1]
        && sighting[2] >= body_origin[2] + body_min[2]
        && sighting[2] <= body_origin[2] + body_max[2]
}

/// Hostile deadline after a sighting.
pub fn hostile_deadline(now: f64) -> f64 {
    now + HOSTILE_WINDOW
}

/// Blind-fire fallback: behind-0.1 s prediction.
pub fn blind_prediction(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + velocity[0] * -0.1,
        origin[1] + velocity[1] * -0.1,
        origin[2] + velocity[2] * -0.1,
    ]
}

#[cfg(test)]
mod perception_live_tests {
    use super::*;

    #[test]
    fn sight_and_targets() {
        assert!(sight_recent(2.0, Some(1.95), true, 0.1));
        assert!(!sight_recent(2.0, Some(1.8), true, 0.1));
        assert!(!sight_recent(2.0, None, true, 0.1));
        assert!(targetable(true, 100.0, false, false));
        assert!(!targetable(true, 0.0, false, false));
        assert!(targetable(true, 100.0, true, true));
        assert!(!targetable(true, 100.0, true, false));
        assert!(visual_candidate_classic(100.0, Some(10.0), true, 3.0, 2.0, false, false));
        assert!(!visual_candidate_classic(100.0, Some(10.0), true, 1.0, 2.0, false, false));
        assert!(!visual_candidate_classic(100.0, Some(5.0), true, 3.0, 2.0, true, false));
        assert!(!visual_candidate_classic(1100.0, Some(10.0), true, 3.0, 2.0, true, false));
        assert!(visual_candidate_rerelease(100.0, 3.0, 2.0, false, false, false));
        assert!(visual_candidate_rerelease(100.0, 1.0, 2.0, false, true, true));
        assert!(!visual_candidate_rerelease(1000.0, 3.0, 2.0, false, true, true));
        assert!(combat_point_blocks(true, false, 10.0, false));
        assert!(combat_point_blocks(true, true, 150.0, true));
        assert!(!combat_point_blocks(true, true, 50.0, true));
        assert!(sound_target_fresh(10.0, 6.0));
        assert!(!sound_target_fresh(10.0, 4.0));
        assert!(move_reroll(2.0, 1.0, false, false, 0.25));
        assert!(!move_reroll(2.0, 1.0, true, false, 0.25));
        assert!(close_enough(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            [20.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            0.0
        ));
        assert!(!close_enough(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            [100.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            0.0
        ));
        assert!(pursuit_reached_classic(5.0, 10.0));
        assert!(pursuit_reached_rerelease(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0]
        ));
        assert!(!pursuit_reached_rerelease(
            [20.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0]
        ));
        assert_eq!(hostile_deadline(2.0), 3.0);
        assert_eq!(blind_prediction([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]), [-10.0, 0.0, 0.0]);
        assert_eq!(TRAIL_CAP, 8);
        assert_eq!(HOSTILE_WINDOW, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): runner + perception decisions from
// `foundation/monsters/index.ts` and `perception.ts`.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// `MonsterPerception` class + `defaultCheckAttack` tick
// (`foundation/monsters/perception.ts`). Host trace/entity writes stay
// behind explicit inputs; all decisions here are pure over actor ids.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Species-specific `M_CheckAttack` slot (`Q2AttackChanceProfile`).
///
/// `normalAttackChances` in the source is the default instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AttackChanceProfile {
    pub stand_ground: f64,
    pub melee: f64,
    pub near: f64,
    pub mid: f64,
    pub far: f64,
    pub strafe_scalar: f64,
}

pub fn normal_attack_chances() -> Q2AttackChanceProfile {
    Q2AttackChanceProfile {
        stand_ground: NORMAL_STAND,
        melee: NORMAL_MELEE,
        near: NORMAL_NEAR,
        mid: NORMAL_MID,
        far: NORMAL_FAR,
        strafe_scalar: NORMAL_STRAFE,
    }
}

/// `defaultCheckAttack` inputs that remain host-bound in the source.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckAttackInput {
    /// Enemy eye target; `None` means no eye (cloaked/no enemy).
    pub has_eye: bool,
    pub cloaked: bool,
    /// Enemy health > 0.
    pub enemy_alive: bool,
    /// LOS trace hit the enemy (or, rerelease, any player).
    pub los_hits_enemy: bool,
    /// Rogue/rerelease non-solid bypass + blind-fire path taken.
    pub blind_fires: bool,
    /// Non-solid enemy with rogue flag (forces missile roll).
    pub rogue_non_solid: bool,
    /// Rerelease non-player non-solid enemy (forces missile roll).
    pub rerelease_non_solid_non_player: bool,
    pub distance: f64,
    pub has_melee: bool,
    pub has_ranged: bool,
    pub stand_ground: bool,
    pub now: f64,
    pub attack_finished: f64,
    pub melee_time: f64,
    pub strafe_time: f64,
    pub locomotion_fly: bool,
    /// Tesla check zeroes rerelease strafe.
    pub tesla_target: bool,
    pub classname_daedalus: bool,
    pub random: f64,
    pub second_random: f64,
    pub skill: i32,
    pub combat_point: bool,
    pub pathing: bool,
    pub sound_target_fresh: bool,
}

impl Default for CheckAttackInput {
    fn default() -> Self {
        Self {
            has_eye: true,
            cloaked: false,
            enemy_alive: true,
            los_hits_enemy: true,
            blind_fires: false,
            rogue_non_solid: false,
            rerelease_non_solid_non_player: false,
            distance: 200.0,
            has_melee: true,
            has_ranged: true,
            stand_ground: false,
            now: 0.0,
            attack_finished: 0.0,
            melee_time: 0.0,
            strafe_time: 0.0,
            locomotion_fly: false,
            tesla_target: false,
            classname_daedalus: false,
            random: 0.99,
            second_random: 0.99,
            skill: 1,
            combat_point: false,
            pathing: false,
            sound_target_fresh: false,
        }
    }
}

/// Resulting `attackState` (`"straight"` on refusal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackState {
    Straight,
    Melee,
    Missile,
    Blind,
    Sliding,
}

/// `defaultCheckAttack` tick over explicit inputs.
///
/// Pure mirror of `perception.ts`: eye/cloak gate, LOS gate with the
/// rerelease/rogue blind-fire fallback, melee reach, ranged chance with
/// skill scaling and non-solid forcing, fly strafe (`0.3` classic,
/// `0.6`/`0.8` daedalus otherwise, `* strafeScalar` rerelease, Tesla 0),
/// and the pathing strike. Returns `(attacked, state, attack_finished)`.
pub fn default_check_attack(
    input: &CheckAttackInput,
    rerelease: bool,
    rogue: bool,
    profile: Q2AttackChanceProfile,
) -> (bool, AttackState, f64) {
    if !input.has_eye || input.cloaked {
        return (false, AttackState::Straight, input.attack_finished);
    }
    if input.enemy_alive && !input.los_hits_enemy {
        if input.blind_fires {
            return (true, AttackState::Blind, input.attack_finished);
        }
        return (false, AttackState::Straight, input.attack_finished);
    }
    let reach = melee_reach(rerelease);
    let in_reach = if rerelease {
        input.distance <= reach
    } else {
        input.distance < reach
    };
    if in_reach {
        if !rerelease && input.skill == 0 && (input.random * 4.0).floor() != 0.0 {
            return (false, AttackState::Straight, input.attack_finished);
        }
        let state = if input.has_melee && (!rerelease || input.melee_time <= input.now) {
            AttackState::Melee
        } else {
            AttackState::Missile
        };
        return (true, state, input.attack_finished);
    }
    if rerelease && !input.has_ranged {
        return (false, AttackState::Straight, input.attack_finished);
    }
    if !input.has_ranged {
        return (false, AttackState::Straight, input.attack_finished);
    }
    if input.now < input.attack_finished || (!rerelease && input.distance >= CLASSIC_RANGE_GATE) {
        return (false, AttackState::Straight, input.attack_finished);
    }
    let chance = if rerelease {
        ranged_profile_chance(&profile, input.stand_ground, input.distance)
    } else {
        classic_chance(input.stand_ground, input.distance) * skill_scale(input.skill)
    };
    let force_missile = if rerelease {
        input.rerelease_non_solid_non_player || input.random < chance
    } else {
        input.random < chance || (rogue && input.rogue_non_solid)
    };
    if force_missile {
        let cooldown = if rerelease {
            0.0
        } else {
            input.now + 2.0 * input.second_random
        };
        return (true, AttackState::Missile, cooldown);
    }
    if input.locomotion_fly && (!rerelease || input.strafe_time <= input.now) {
        let mut strafe = if rerelease || rogue {
            if input.classname_daedalus {
                0.8
            } else {
                0.6
            }
        } else {
            0.3
        };
        if input.tesla_target {
            strafe = 0.0;
        } else if rerelease {
            strafe *= profile.strafe_scalar;
        }
        if rerelease && strafe == 0.0 {
            return (false, AttackState::Straight, input.attack_finished);
        }
        let next = if input.second_random < strafe {
            AttackState::Sliding
        } else {
            AttackState::Straight
        };
        return (false, next, input.attack_finished);
    }
    if rerelease && !input.locomotion_fly && !input.pathing {
        return (false, AttackState::Straight, input.attack_finished);
    }
    if rogue && !rerelease {
        return (
            false,
            if input.second_random < 0.4 {
                AttackState::Sliding
            } else {
                AttackState::Straight
            },
            input.attack_finished,
        );
    }
    (false, AttackState::Straight, input.attack_finished)
}

/// Rerelease profile-banded chance (`profile.standGround` else melee
/// `<=20`, near `<=440`, mid `<=940`, far).
fn ranged_profile_chance(profile: &Q2AttackChanceProfile, stand_ground: bool, distance: f64) -> f64 {
    if stand_ground {
        profile.stand_ground
    } else if distance <= 20.0 {
        profile.melee
    } else if distance <= 440.0 {
        profile.near
    } else if distance <= 940.0 {
        profile.mid
    } else {
        profile.far
    }
}

/// `MonsterPerception` state (`perception.ts`). Actor keys are opaque ids;
/// host resolution stays with the caller.
#[derive(Clone, Debug, Default)]
pub struct MonsterPerception {
    pub sight_client: Option<i64>,
    pub sight_actor: Option<i64>,
    pub sight_time: f64,
    pub primary_time: Option<f64>,
    pub secondary_time: Option<f64>,
    pub alerted: HashMap<i64, f64>,
    pub trails: HashMap<i64, Vec<[f64; 3]>>,
    pub trail_times: HashMap<i64, Vec<f64>>,
    pub player_origins: HashMap<i64, [f64; 3]>,
    pub hostile: HashMap<i64, f64>,
    pub last_frame: f64,
    pub reported_primary_actor: Option<i64>,
    pub reported_secondary_actor: Option<i64>,
}

impl MonsterPerception {
    pub fn new() -> Self {
        Self {
            last_frame: f64::NEG_INFINITY,
            ..Self::default()
        }
    }

    /// `beginFrame` guard: same-frame re-entry is a no-op.
    pub fn begin_frame_guard(last_frame: f64, now: f64) -> bool {
        last_frame == now
    }

    /// `targetable`: live, alive, observed, visible or violating.
    pub fn targetable(live: bool, health: f64, notarget: bool, violating: bool) -> bool {
        targetable(live, health, notarget, violating)
    }

    /// Trail cap enforcement (`> 8` shifts oldest).
    pub fn push_trail(trail: &mut Vec<[f64; 3]>, point: [f64; 3]) {
        trail.push(point);
        while trail.len() > TRAIL_CAP {
            trail.remove(0);
        }
    }

    /// `nearestNoise` selection: nearest fresh primary (or secondary for
    /// non-spawnflag-1 enemies) record.
    pub fn nearest_noise(
        origin: [f64; 3],
        records: &[(i64, [f64; 3], bool, bool)],
    ) -> Option<i64> {
        let mut best: Option<(i64, f64)> = None;
        for (actor, record_origin, fresh, is_secondary) in records {
            if !fresh {
                continue;
            }
            let _ = is_secondary;
            let dx = record_origin[0] - origin[0];
            let dy = record_origin[1] - origin[1];
            let dz = record_origin[2] - origin[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let replace = match best {
                None => true,
                Some((_, best_distance)) => distance < best_distance,
            };
            if replace {
                best = Some((*actor, distance));
            }
        }
        best.map(|(actor, _)| actor)
    }

    /// Classic `visualCandidate` gate over explicit inputs.
    pub fn visual_candidate(
        rerelease: bool,
        distance: f64,
        light_level: Option<f64>,
        visible: bool,
        hostile_until: f64,
        now: f64,
        in_front: bool,
        good_guy: bool,
        spawnflags_suicide: bool,
    ) -> bool {
        if rerelease {
            visual_candidate_rerelease(distance, hostile_until, now, spawnflags_suicide, visible, in_front)
        } else {
            visual_candidate_classic(distance, light_level, visible, hostile_until, now, in_front, good_guy)
        }
    }

    /// `findTarget` combat-point early-out (`checkAttack` in `perception.ts`).
    pub fn combat_point_blocks(combat_point: bool, rerelease: bool, target_distance: f64, has_enemy: bool) -> bool {
        combat_point_blocks(combat_point, rerelease, target_distance, has_enemy)
    }

    /// `checkAttack` sound-target freshness gate (<5 s refuses).
    pub fn sound_target_fresh(now: f64, sound_time: f64) -> bool {
        sound_target_fresh(now, sound_time)
    }

    /// Hostile stamp after a visual sighting (`now + 1`).
    pub fn stamp_hostile(&mut self, actor: i64, now: f64) {
        self.hostile.insert(actor, hostile_deadline(now));
    }
}
