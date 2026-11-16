// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation monster AI pure decisions.
//! Port of `src/content/q2/foundation/monsters/ai.ts`.
//! Trace, movement, entity, and think orchestration stay host-bound; this
//! is the pure mask/distance/yaw/sweep decision core.

use crate::q2_foundation_gibs::{MASK_MONSTERSOLID, MASK_SHOT};

/// `monsterSolidMask`: rerelease adds `0x40000000`.
pub fn monster_solid_mask(rerelease: bool) -> i32 {
    MASK_MONSTERSOLID | if rerelease { 0x40000000 } else { 0 }
}

/// `attackTraceMask`: rerelease adds `0x40000000`.
pub fn attack_trace_mask(rerelease: bool) -> i32 {
    MASK_SHOT | if rerelease { 0x40000000 } else { 0 }
}

/// `Q2AttackChanceProfile` default (`normalAttackChances`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackChanceProfile {
    pub stand_ground: f64,
    pub melee: f64,
    pub near: f64,
    pub mid: f64,
    pub far: f64,
    pub strafe_scalar: f64,
}

/// `normalAttackChances`.
pub fn normal_attack_chances() -> AttackChanceProfile {
    AttackChanceProfile {
        stand_ground: 0.7,
        melee: 0.4,
        near: 0.25,
        mid: 0.06,
        far: 0.0,
        strafe_scalar: 1.0,
    }
}

/// Ranged attack chance at a distance: rerelease uses the profile bands
/// (20/440/940), classic uses 0.4 standing ground / 0.1 / 0.02.
pub fn ranged_attack_chance(distance: f64, stand_ground: bool, rerelease: bool, profile: &AttackChanceProfile) -> f64 {
    if rerelease {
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
    } else if stand_ground {
        0.4
    } else if distance < 500.0 {
        0.1
    } else if distance < 1000.0 {
        0.02
    } else {
        0.0
    }
}

/// `sourceTraceWorld`: the trace hit nothing, the world, or the world actor.
pub const TRACE_HIT_NONE: u8 = 0;
/// `sourceTraceWorld`: the trace hit the world.
pub const TRACE_HIT_WORLD: u8 = 1;
/// `sourceTraceWorld`: the trace hit an actor.
pub const TRACE_HIT_ACTOR: u8 = 2;

/// `sourceTraceWorld` over a trace-hit kind tag; `is_world_actor` is set
/// when the hit actor equals the world actor.
pub fn source_trace_world(hit_kind: u8, is_world_actor: bool) -> bool {
    hit_kind == TRACE_HIT_NONE || hit_kind == TRACE_HIT_WORLD || is_world_actor
}

/// `soldierSidestep` gate: trip, attack5, and pain4 cannot sidestep.
pub fn soldier_sidestep_gate(move_name: &str) -> bool {
    move_name != "soldier_move_trip"
        && move_name != "soldier_move_attack5"
        && move_name != "soldier_move_pain4"
}

/// Rerelease infantry attack frames used by the duck/sidestep gates.
pub const INFANTRY_ATTAK103: i32 = 186;
/// Infantry attack frame.
pub const INFANTRY_ATTAK311: i32 = 227;
/// Infantry attack frame.
pub const INFANTRY_ATTAK315: i32 = 231;
/// Infantry attack frame.
pub const INFANTRY_ATTAK416: i32 = 255;

/// `infantryDuck` gate: jumping or attack2/attak103/attak315 refuses.
pub fn infantry_duck_gate(jumping: bool, frame: i32, move_name: &str) -> bool {
    !jumping && frame != INFANTRY_ATTAK103 && frame != INFANTRY_ATTAK315 && move_name != "infantry_move_attack2"
}

/// `infantrySidestep` gate: only jumping refuses.
pub fn infantry_sidestep_gate(jumping: bool, _frame: i32, _move_name: &str) -> bool {
    !jumping
}

/// `infantrySidestep` schedules attack4 on those attack frames.
pub fn infantry_sidestep_attack4(frame: i32, move_name: &str, next_move: Option<&str>, cocked: bool) -> bool {
    move_name != "infantry_move_attack4"
        && next_move != Some("infantry_move_attack4")
        && !cocked
        && (frame == INFANTRY_ATTAK103 || frame == INFANTRY_ATTAK311 || frame == INFANTRY_ATTAK416)
}

/// `machineGun` flash: normal frames use the running frame, attak416 uses
/// 22, else 26; death frames use 27 + frame - death211.
pub fn infantry_machinegun_flash(
    frame: i32,
    running: bool,
    attak416_frame: i32,
    death211_frame: i32,
    normal: bool,
) -> i32 {
    if normal {
        if running {
            frame
        } else if frame == attak416_frame {
            22
        } else {
            26
        }
    } else {
        27 + frame - death211_frame
    }
}

/// `soldierDuck` move: attack6 trips, else duck or attack3.
pub fn soldier_duck_move(current_move: &str, needs_cock: bool, random: f64) -> &'static str {
    if current_move == "soldier_move_attack6" {
        "soldier_move_trip"
    } else if needs_cock || random < 0.5 {
        "soldier_move_duck"
    } else {
        "soldier_move_attack3"
    }
}

/// `mutant_checkAttack` state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MutantAttack {
    Melee,
    Missile,
    None,
}

/// `mutant_checkAttack` decision: melee under 80, else missile when the
/// vertical band overlaps and the horizontal distance gate passes.
pub fn mutant_check_attack(
    distance: f64,
    body_min_z: f64,
    body_max_z: f64,
    enemy_min_z: f64,
    enemy_size_z: f64,
    horizontal: f64,
    rand: f64,
) -> MutantAttack {
    if distance < 80.0 {
        return MutantAttack::Melee;
    }
    if body_min_z > enemy_min_z + 0.75 * enemy_size_z || body_max_z < enemy_min_z + 0.25 * enemy_size_z {
        return MutantAttack::None;
    }
    if horizontal < 100.0 || (horizontal > 100.0 && rand < 0.9) {
        return MutantAttack::None;
    }
    MutantAttack::Missile
}

/// `mutant_hit` damage: 10 + floor(rand*5).
pub fn mutant_hit_damage(rand: f64) -> i32 {
    10 + (rand * 5.0).floor() as i32
}

/// `mutant_jump_touch` damage: trunc(40 + 10*rand) above 400 speed.
pub fn mutant_jump_damage(rand: f64, speed: f64) -> i32 {
    if speed > 400.0 {
        (40.0 + 10.0 * rand) as i32
    } else {
        0
    }
}

/// Gunner pain move by damage: <=10 pain3, <=25 pain2, else pain1.
pub fn gunner_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "gunner_move_pain3"
    } else if damage <= 25.0 {
        "gunner_move_pain2"
    } else {
        "gunner_move_pain1"
    }
}

/// Shambler claw damage: smash 110+floor(rand*10), swing 70+.
pub fn shambler_claw_damage(smash: bool, rand: f64) -> i32 {
    (if smash { 110 } else { 70 }) + (rand * 10.0).floor() as i32
}
/// Shambler claw reach: smash 120, swing 80.
pub fn shambler_claw_reach(smash: bool) -> i32 {
    if smash { 120 } else { 80 }
}

/// Arachnid melee damage/reach.
pub const ARACHNID_MELEE_DAMAGE: i32 = 15;
pub const ARACHNID_MELEE_REACH: i32 = 50;
/// Arachnid rail damage.
pub const ARACHNID_RAIL_DAMAGE: i32 = 35;
/// Arachnid rail flash by frame: rails8=7 ->229, rails_up7=121 ->230,
/// rails_up11=125 ->231, else 228.
pub fn arachnid_rail_flash(frame: i32) -> i32 {
    if frame == 7 { 229 } else if frame == 121 { 230 } else if frame == 125 { 231 } else { 228 }
}

/// Guardian attack by distance: >500 is atk2, melee kick <120, else atk1.
pub fn guardian_attack(distance: f64, melee_ready: bool) -> i32 {
    if distance > 500.0 { 2 } else if melee_ready && distance < 120.0 { 1 } else { 0 }
}

/// Slam falloff amount: 1 - dist/radius, clamped 0..1.
pub fn slam_amount(distance: f64, radius: f64) -> f64 {
    if distance >= radius { 0.0 } else { 1.0 - distance / radius }
}
/// Slam damage: trunc(max(1, dmg*a^2)).
pub fn slam_damage(damage: f64, amount: f64) -> i32 {
    (damage * amount * amount).max(1.0) as i32
}

/// Chainfist means of death.
pub const CHAINFIST_MOD: i32 = 40;
/// Gib means of death.
pub const GIB_MOD: i32 = 20;
/// Jump nudge speed.
pub const JUMP_NUDGE_SPEED: f64 = 150.0;
/// `reactsToPain`: not ducked, no combat point, skill 3 needs chainfist.
pub fn reacts_to_pain(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    !ducked && !combat_point && (skill < 3 || chainfist)
}

/// Rogue blocked-shot chance: 0.25 + 0.05*skill.
pub fn rogue_blocked_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}
/// Rogue floater slide chance: skill 0 never, else 1 - 0.5/skill.
pub fn rogue_floater_slide_chance(skill: i32) -> f64 {
    if skill == 0 { 0.0 } else { 1.0 - 0.5 / skill as f64 }
}

/// Carrier rocket spreads by index.
pub const CARRIER_SPREADS: [f64; 4] = [0.4, 0.025, -0.025, -0.4];
/// Carrier spawn time: trunc((now + 0.1 - timestamp) / 0.5).
pub fn carrier_spawn_time(now: f64, timestamp: f64) -> i32 {
    ((now + 0.1 - timestamp) / 0.5) as i32
}

/// Rogue parasite drain trace mask.
pub const ROGUE_DRAIN_MASK: i32 = 0x6000003;
/// Rogue dodge chance: 0.25 * (skill + 1).
pub fn rogue_dodge_chance(skill: i32) -> f64 {
    0.25 * (skill as f64 + 1.0)
}
/// Rogue dodge eta window.
pub fn rogue_dodge_eta(eta: f64) -> bool {
    eta >= 0.1 && eta <= 5.0
}

/// `bossCheckAttack` ranged chance: stand 0.4, hover 0.8, <500 0.4, else 0.2.
pub fn boss_ranged_chance(stand_ground: bool, hover: bool, distance: f64) -> f64 {
    if stand_ground {
        0.4
    } else if hover {
        0.8
    } else if distance < 500.0 {
        0.4
    } else {
        0.2
    }
}
/// `bossCheckAttack` trace mask.
pub const BOSS_TRACE_MASK: i32 = 1 | 0x2000000 | 16 | 8;
/// Boss explosion heights: 24 + floor(rand*16).
pub fn boss_explosion_height(rand: f64) -> i32 {
    24 + (rand * 16.0).floor() as i32
}

/// Actor names by slot.
pub const ACTOR_NAMES: [&str; 8] = [
    "Hellrot", "Tokay", "Killme", "Disruptor", "Adrianator", "Rambear", "Titus", "Bitterman",
];
/// Actor name by slot.
pub fn actor_name(slot: usize) -> &'static str {
    ACTOR_NAMES[slot % 8]
}
/// Actor attack pause: (floor(rand*16)+10)*0.1.
pub fn actor_pause(rand: f64) -> f64 {
    ((rand * 16.0).floor() + 10.0) * 0.1
}

/// Boss2 pain: <30 light, else heavy.
pub fn boss2_pain_move(damage: f64) -> &'static str {
    if damage < 30.0 { "boss2_move_pain_light" } else { "boss2_move_pain_heavy" }
}
/// Boss2 attack: 125 range or roll <=0.6 is pre-mg.
pub fn boss2_attack_mg(distance: f64, rand: f64) -> bool {
    distance <= 125.0 || rand <= 0.6
}

/// Jorg pain move by damage: <=50 pain1, <=100 pain2, else pain3.
pub fn jorg_pain_move(damage: f64) -> &'static str {
    if damage <= 50.0 {
        "jorg_move_pain1"
    } else if damage <= 100.0 {
        "jorg_move_pain2"
    } else {
        "jorg_move_pain3"
    }
}
/// Jorg BFG damage.
pub const JORG_BFG_DAMAGE: i32 = 50;

/// Makron attack by roll: <=0.3 attack3, <=0.6 attack4, else attack5.
pub fn makron_attack_move(rand: f64) -> &'static str {
    if rand <= 0.3 {
        "makron_move_attack3"
    } else if rand <= 0.6 {
        "makron_move_attack4"
    } else {
        "makron_move_attack5"
    }
}
/// Makron pain move by damage: <=40 pain4, <=110 pain5, <=150 pain6, else None.
pub fn makron_pain_move(damage: f64) -> Option<&'static str> {
    if damage <= 40.0 {
        Some("makron_move_pain4")
    } else if damage <= 110.0 {
        Some("makron_move_pain5")
    } else if damage <= 150.0 {
        Some("makron_move_pain6")
    } else {
        None
    }
}
/// Makron torso think frame range (346..365).
pub const MAKRON_TORSO_FIRST: i32 = 346;
pub const MAKRON_TORSO_LAST: i32 = 365;
/// Makron small gate: `damage <= 25 && rand < 0.2` swallows the pain.
pub fn makron_pain_small_blocked(damage: f64, rand: f64) -> bool {
    damage <= 25.0 && rand < 0.2
}
/// Makron pain6 gate: above 150 is none; 111..150 needs both rolls.
pub fn makron_pain6_blocked(damage: f64, rand1: f64, rand2: f64) -> bool {
    if damage > 150.0 {
        return true;
    }
    damage > 110.0 && rand1 > 0.45 && rand2 > 0.35
}

/// Supertank pain move by damage: <=10 pain1, <=25 pain2, else pain3.
pub fn supertank_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "supertank_move_pain1"
    } else if damage <= 25.0 {
        "supertank_move_pain2"
    } else {
        "supertank_move_pain3"
    }
}
/// Supertank rocket flash by frame: attak2_8=27 ->70, attak2_11=30 ->71, else 72.
pub fn supertank_rocket_flash(frame: i32) -> i32 {
    if frame == 27 { 70 } else if frame == 30 { 71 } else { 72 }
}

/// Tank pain move by damage: <=30 pain1, <=60 pain2, else pain3.
pub fn tank_pain_move(damage: f64) -> &'static str {
    if damage <= 30.0 {
        "tank_move_pain1"
    } else if damage <= 60.0 {
        "tank_move_pain2"
    } else {
        "tank_move_pain3"
    }
}
/// Tank blaster flash by frame: attak110=64 ->1, attak113=67 ->2, else 3.
pub fn tank_blaster_flash(frame: i32) -> i32 {
    if frame == 64 { 1 } else if frame == 67 { 2 } else { 3 }
}
/// Tank rocket flash by frame: attak324=138 ->23, attak327=141 ->24, else 25.
pub fn tank_rocket_flash(frame: i32) -> i32 {
    if frame == 138 { 23 } else if frame == 141 { 24 } else { 25 }
}

/// Insane pain band: <25, <50, <75, else 100.
pub fn insane_pain_band(health: f64) -> i32 {
    if health < 25.0 {
        25
    } else if health < 50.0 {
        50
    } else if health < 75.0 {
        75
    } else {
        100
    }
}

/// Flipper bite damage.
pub const FLIPPER_BITE_DAMAGE: i32 = 5;

/// Hover pain: heavy (>25) is pain1, light first is pain3 else pain2.
pub fn hover_pain_move(light: bool, first: bool) -> &'static str {
    if !light {
        "hover_move_pain1"
    } else if first {
        "hover_move_pain3"
    } else {
        "hover_move_pain2"
    }
}
/// Hover corpse timestamp lead.
pub const HOVER_DEATH_LEAD: f64 = 15.0;

/// Flyer slash damage.
pub const FLYER_SLASH_DAMAGE: i32 = 5;
/// Flyer hyperblaster effects by frame: 64 on attak204/207/210 (82/85/88).
pub fn flyer_blaster_effects(frame: i32) -> i32 {
    if frame == 82 || frame == 85 || frame == 88 { 64 } else { 0 }
}

/// Floater wham/zap damage: 5 + floor(rand*6).
pub fn floater_hit_damage(rand: f64) -> i32 {
    5 + (rand * 6.0).floor() as i32
}

/// Chick pain move by damage: <=10 pain1, <=25 pain2, else pain3.
pub fn chick_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "chick_move_pain1"
    } else if damage <= 25.0 {
        "chick_move_pain2"
    } else {
        "chick_move_pain3"
    }
}
/// Chick slash damage: 10 + floor(rand*6).
pub fn chick_slash_damage(rand: f64) -> i32 {
    10 + (rand * 6.0).floor() as i32
}

/// Gladiator ranged attack range.
pub const GLADIATOR_RANGE: f64 = 112.0;
/// Gladiator melee damage: 20 + floor(rand*5).
pub fn gladiator_melee_damage(rand: f64) -> i32 {
    20 + (rand * 5.0).floor() as i32
}
/// Gladiator rail damage.
pub const GLADIATOR_RAIL_DAMAGE: i32 = 50;

/// Berserk spike damage: 15 + floor(rand*6).
pub fn berserk_spike_damage(rand: f64) -> i32 {
    15 + (rand * 6.0).floor() as i32
}
/// Berserk club damage: 5 + floor(rand*6).
pub fn berserk_club_damage(rand: f64) -> i32 {
    5 + (rand * 6.0).floor() as i32
}
/// Berserk pain1 when damage < 20 or rand < 0.5.
pub fn berserk_pain1(damage: f64, rand: f64) -> bool {
    damage < 20.0 || rand < 0.5
}
/// Berserk death1 when damage >= 50.
pub fn berserk_death1(damage: f64) -> bool {
    damage >= 50.0
}

/// Brain power cells.
pub const BRAIN_POWER_CELLS: i32 = 100;
/// Brain melee damage: 15 + floor(rand*5).
pub fn brain_melee_damage(rand: f64) -> i32 {
    15 + (rand * 5.0).floor() as i32
}
/// Brain tentacle damage: 10 + floor(rand*5).
pub fn brain_tentacle_damage(rand: f64) -> i32 {
    10 + (rand * 5.0).floor() as i32
}

/// Medic cable offsets by frame (10 entries).
pub const MEDIC_CABLE_OFFSETS: [[f64; 3]; 10] = [
    [45.0, -9.2, 15.5],
    [48.4, -9.7, 15.2],
    [47.8, -9.8, 15.8],
    [47.3, -9.3, 14.3],
    [45.4, -10.1, 13.1],
    [41.9, -12.7, 12.0],
    [37.8, -15.8, 11.2],
    [34.3, -18.4, 10.7],
    [32.7, -19.7, 10.4],
    [32.7, -19.7, 10.4],
];
/// Medic patient sense radius.
pub const MEDIC_SENSE_RADIUS: f64 = 1024.0;
/// Medic hyperblaster effects by frame: 8 on attack9/12 (185/188), 64 on
/// attack19/22/25/28 (195/198/201/204), else 0.
pub fn medic_blaster_effects(frame: i32) -> i32 {
    match frame {
        185 | 188 => 8,
        195 | 198 | 201 | 204 => 64,
        _ => 0,
    }
}

/// `parasiteDrainReachable`: direction within 256 and pitch within 30 degrees.
pub fn parasite_drain_reachable(start: [f64; 3], end: [f64; 3]) -> bool {
    let direction = [start[0] - end[0], start[1] - end[1], start[2] - end[2]];
    let distance = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
    if distance > 256.0 {
        return false;
    }
    let value = quake_contracts::math::Vec3 {
        x: direction[0] as f32,
        y: direction[1] as f32,
        z: direction[2] as f32,
    };
    let mut pitch = quake_core::math::vector_to_angles_rule(value, quake_core::math::VectorToAnglesRule::NativeAi).x as f64;
    if pitch < -180.0 {
        pitch += 360.0;
    }
    pitch.abs() <= 30.0
}

/// `enemyCloaked`: rerelease enemy with cloak alpha 0 cannot be attacked.
pub fn enemy_cloaked(rerelease: bool, has_enemy: bool, cloak_alpha: Option<f64>) -> bool {
    rerelease && has_enemy && cloak_alpha == Some(0.0)
}

/// `inFront` facing threshold: classic 0.3; rerelease -0.3, or 0.15 for a
/// spawning non-targeted monster. `third_eye` forces visible in rerelease.
pub fn in_front_threshold(rerelease: bool, third_eye: bool, spawning: bool) -> Option<f64> {
    if rerelease && third_eye {
        return None;
    }
    Some(if !rerelease {
        0.3
    } else if spawning {
        0.15
    } else {
        -0.3
    })
}

/// Water content mask is 8 | 16 | 32 = 56.
pub const MASK_WATER: i32 = 56;

/// `waterAboveWaistAt`: waived-deep water probed at feet+1, +26, +48.
pub fn water_above_waist(
    point_contents: &dyn Fn([f64; 3]) -> i32,
    point: [f64; 3],
    mins_z: f64,
) -> bool {
    let feet_z = point[2] + mins_z + 1.0;
    [0.0, 26.0, 48.0]
        .iter()
        .all(|rise| (point_contents([point[0], point[1], feet_z + rise]) & MASK_WATER) != 0)
}

/// `targetDistance`: classic is the origin-to-origin length; rerelease is
/// the axis-separated box distance. `self_bounds`/`enemy_bounds` are
/// `(min, max)` triples.
pub fn target_distance(
    self_origin: [f64; 3],
    self_bounds: ([f64; 3], [f64; 3]),
    enemy_origin: [f64; 3],
    enemy_bounds: ([f64; 3], [f64; 3]),
    rerelease: bool,
) -> f64 {
    if !rerelease {
        let dx = enemy_origin[0] - self_origin[0];
        let dy = enemy_origin[1] - self_origin[1];
        let dz = enemy_origin[2] - self_origin[2];
        return (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let axis = |a: f64, amin: f64, amax: f64, b: f64, bmin: f64, bmax: f64| {
        (b + bmin - a - amax).max(a + amin - b - bmax).max(0.0)
    };
    let x = axis(
        self_origin[0],
        self_bounds.0[0],
        self_bounds.1[0],
        enemy_origin[0],
        enemy_bounds.0[0],
        enemy_bounds.1[0],
    );
    let y = axis(
        self_origin[1],
        self_bounds.0[1],
        self_bounds.1[1],
        enemy_origin[1],
        enemy_bounds.0[1],
        enemy_bounds.1[1],
    );
    let z = axis(
        self_origin[2],
        self_bounds.0[2],
        self_bounds.1[2],
        enemy_origin[2],
        enemy_bounds.0[2],
        enemy_bounds.1[2],
    );
    (x * x + y * y + z * z).sqrt()
}

/// `facingIdeal`: body yaw within 45 degrees of the ideal yaw.
pub fn facing_ideal(current_yaw: f64, ideal_yaw: f64) -> bool {
    let delta = ((current_yaw - ideal_yaw) % 360.0 + 360.0) % 360.0;
    delta <= 45.0 || delta >= 315.0
}

/// `changeYaw` new yaw: boundary-inclusive half-turn reversal, speed
/// clamped to `yaw_speed` (rerelease scales by `frame_seconds * 10`).
/// Plain modulo wrap, no Q1 quantization.
pub fn change_yaw_target(
    current_yaw: f64,
    ideal_yaw: f64,
    yaw_speed: f64,
    rerelease: bool,
    frame_seconds: f64,
) -> f64 {
    let current = ((current_yaw % 360.0) + 360.0) % 360.0;
    let mut movement = ideal_yaw - current;
    if ideal_yaw > current {
        if movement >= 180.0 {
            movement -= 360.0;
        }
    } else if movement <= -180.0 {
        movement += 360.0;
    }
    let speed = yaw_speed * if rerelease { frame_seconds * 10.0 } else { 1.0 };
    movement = movement.clamp(-speed, speed);
    ((current + movement) % 360.0 + 360.0) % 360.0
}

/// `chaseDirection` yaw candidates in try order (diagonal, cardinals
/// possibly swapped by the direction roll or dominant axis, the ideal's
/// 45-degree floor, the 8-way sweep, then the turnaround). The caller
/// attempts each yaw via the host step and takes the first success;
/// host-side early exits (rogue blocked, liveness) are not modeled here.
pub fn chase_yaw_candidates(ideal_yaw: f64, delta: [f64; 2], direction_roll: i32, descending: bool) -> Vec<i32> {
    let old = ((ideal_yaw / 45.0).trunc() as i32) * 45;
    let turnaround = (old - 180).rem_euclid(360);
    let mut x = if delta[0] > 10.0 {
        0
    } else if delta[0] < -10.0 {
        180
    } else {
        -1
    };
    let mut y = if delta[1] < -10.0 {
        270
    } else if delta[1] > 10.0 {
        90
    } else {
        -1
    };
    let mut candidates = Vec::new();
    if x != -1 && y != -1 {
        let diagonal = if x == 0 {
            if y == 90 { 45 } else { 315 }
        } else if y == 90 {
            135
        } else {
            215
        };
        if diagonal != turnaround {
            candidates.push(diagonal);
        }
    }
    if (direction_roll & 1) != 0 || delta[1].abs() > delta[0].abs() {
        std::mem::swap(&mut x, &mut y);
    }
    if x != -1 && x != turnaround {
        candidates.push(x);
    }
    if y != -1 && y != turnaround {
        candidates.push(y);
    }
    candidates.push(old);
    for index in 0..8 {
        let yaw = if descending { 315 - index * 45 } else { index * 45 };
        if yaw != turnaround {
            candidates.push(yaw);
        }
    }
    candidates.push(turnaround);
    candidates
}

/// `slide` step amount: rerelease (non-fly) clamps to `8/(frame*100)`,
/// rogue with all flags clear clamps to `8`, else the full distance.
pub fn slide_amount(
    distance: f64,
    rerelease: bool,
    frame_seconds: f64,
    is_fly: bool,
    rogue: bool,
    flags_zero: bool,
) -> f64 {
    if rerelease && !is_fly {
        distance.min(8.0 / (frame_seconds * 100.0))
    } else if rogue && flags_zero {
        distance.min(8.0)
    } else {
        distance
    }
}

/// `stepDirection` backtrack test: after a successful step with a large
/// residual yaw delta, the move is undone (rogue widow hunters exempt).
/// Classic compares the raw delta, rerelease the wrapped delta.
pub fn step_backtracks(
    current_yaw: f64,
    ideal_yaw: f64,
    rerelease: bool,
    rogue: bool,
    is_widow: bool,
) -> bool {
    let raw = current_yaw - ideal_yaw;
    let delta = if rerelease { raw.rem_euclid(360.0) } else { raw };
    delta > 45.0 && delta < 315.0 && !(rogue && is_widow)
}

/// `proneShot` facing test: forward dotted with the normalized flat
/// difference to the enemy, threshold 0.8. A zero difference fails.
pub fn prone_shot_facing(forward: [f64; 3], difference: [f64; 2]) -> bool {
    let len = (difference[0] * difference[0] + difference[1] * difference[1]).sqrt();
    if len == 0.0 {
        return false;
    }
    let dot = forward[0] * difference[0] / len + forward[1] * difference[1] / len;
    dot >= 0.8
}

// ---------------------------------------------------------------------------
// AI orchestration decisions (`ai.ts` `checkGround`/`categorizePosition`/
// `walkMove`/`stepDirection`/`runAi`/`flyCheck` + `index.ts` `dodge`/`start`).
// Pure kernels; trace/move/entity writes stay host-bound.
// ---------------------------------------------------------------------------

/// `categorizePosition` water level from the contents at the feet and at
/// +26/+48 above the feet: 0 dry, 1 knee, 2 waist, 3 deep.
pub fn categorize_water_level(feet: i32, at26: i32, at48: i32) -> u8 {
    if (feet & MASK_WATER) == 0 {
        0
    } else if (at26 & MASK_WATER) == 0 {
        1
    } else if (at48 & MASK_WATER) == 0 {
        2
    } else {
        3
    }
}

/// `categorizePosition` water type: the feet contents unless dry.
pub fn categorize_water_type(water_level: u8, feet_contents: i32) -> i32 {
    if water_level == 0 {
        0
    } else {
        feet_contents
    }
}

/// `checkGround` steep-slope test over the short ground trace: a non-plane
/// contact, or a plane normal that is too flat against gravity, leaves the
/// monster airborne. Caller handles the startSolid/allSolid gates.
pub fn check_ground_steep(contact_is_plane: bool, normal_z: f64, gravity_z: f64) -> bool {
    if !contact_is_plane {
        return true;
    }
    if gravity_z < 0.0 {
        normal_z < 0.7
    } else {
        normal_z > -0.7
    }
}

/// `dropToFloor` start offset: classic always offsets by `-direction`;
/// rerelease only when the unoffset origin starts solid.
pub fn drop_to_floor_start(classic: bool, start_solid: bool) -> bool {
    classic || start_solid
}

/// `dodge` classic refuse roll: refuse when `r > 0.25`.
pub fn dodge_classic_refuse(random: f64) -> bool {
    random > 0.25
}

/// `dodge` classic soldier move: skill 0 ducks; otherwise pause until
/// `now + eta + 0.3` and duck when `roll > (skill==1 ? 0.33 : 0.66)`,
/// else attack3. Returns the move name; the caller applies the pause.
pub fn soldier_classic_dodge_move(skill: i32, roll: f64) -> &'static str {
    if skill == 0 {
        "soldier_move_duck"
    } else if roll > if skill == 1 { 0.33 } else { 0.66 } {
        "soldier_move_duck"
    } else {
        "soldier_move_attack3"
    }
}

/// `dodge` rerelease eta/random refuse gate (after the ducker/dodger
/// presence test): eta outside `[frameSeconds, 2.5]` or `r > 0.5` refuses.
pub fn dodge_eta_refuse(eta: f64, frame_seconds: f64, random: f64) -> bool {
    eta < frame_seconds || eta > 2.5 || random > 0.5
}

/// `dodge` rerelease sidestep skill gate: skill below 2 refuses (imposing
/// the 0.8 + 0.6*rand dodge delay) when `roll >= (skill==0 ? 0.25 : 0.5)`.
pub fn dodge_skill_refuse(skill: i32, roll: f64) -> bool {
    skill < 2 && roll >= if skill == 0 { 0.25 } else { 0.5 }
}

/// `dodge` sidestep direction: with a trace, step away from the side the
/// projectile's end point lies on (`right` dot `>= 0` is lefty); without a
/// trace, coin flip `rand < 0.5`.
pub fn dodge_lefty(trace_present: bool, right_dot: f64, rand: f64) -> bool {
    if trace_present {
        right_dot >= 0.0
    } else {
        rand < 0.5
    }
}

/// `runAi("charge")` sliding sidestep side: tesla (rogue classic) and
/// tesla_mine (rerelease) step straight (0), else `lefty ? 90 : -90`.
pub fn charge_slide_side(enemy_class: &str, rogue_classic: bool, rerelease: bool, lefty: bool) -> f64 {
    if (rogue_classic && enemy_class == "tesla") || (rerelease && enemy_class == "tesla_mine") {
        0.0
    } else if lefty {
        90.0
    } else {
        -90.0
    }
}

/// `runAi("charge")` sliding sidestep distance: classic steps the full
/// distance; rerelease scales by the move's `sidestepScale`.
pub fn charge_sidestep_distance(distance: f64, rerelease: bool, sidestep_scale: f64) -> f64 {
    if rerelease {
        distance * sidestep_scale
    } else {
        distance
    }
}

/// `sidestepScale` for the foundation charge-slide moves with a non-zero
/// scale in the source tables: soldier attack6 slide 0.65, infantry
/// attack4 charge 0.5, else 0 (the table default).
pub fn sidestep_scale_for(move_name: &str) -> f64 {
    if move_name == "soldier_move_attack6" {
        0.65
    } else if move_name == "infantry_move_attack4" {
        0.5
    } else {
        0.0
    }
}

/// Alternate-fly steering yaw: `yaw(normal(sub(target, body.origin)))`,
/// wrapped into `[0, 360)`.
pub fn fly_steer_yaw(delta: [f64; 2]) -> f64 {
    delta[1].atan2(delta[0]).to_degrees().rem_euclid(360.0)
}

/// `flyCheck` retry test: wet corpse or `rand > 0.5` reschedules `M_FlyCheck`
/// (retry) or returns; otherwise schedule `M_FliesOn` after `flies_delay`.
pub fn fly_check_retry(wet_corpse: bool, random: f64) -> bool {
    wet_corpse || random > 0.5
}

/// `flyCheck` flies-on delay: `5 + 10 * rand`.
pub fn flies_delay(random: f64) -> f64 {
    5.0 + 10.0 * random
}

/// `flyCheck` corpse status: water above the body base at `mins_z + 1`.
pub fn wet_corpse_contents(contents: i32) -> bool {
    (contents & MASK_WATER) != 0
}

/// Turret aim lead (`turret.ts` `fire`): within 512 and
/// `random + (3 - skill) * 0.1 < 0.8`, lead by `distance / 1000` of the
/// enemy velocity; spawnflags `& 80` disables the lead. Returns the led
/// target origin when the lead applies.
pub fn turret_lead_end(
    enemy_origin: [f64; 3],
    enemy_velocity: [f64; 3],
    distance: f64,
    spawnflags: i32,
    random: f64,
    skill: i32,
) -> Option<[f64; 3]> {
    if (spawnflags & 80) != 0 {
        return None;
    }
    if !(distance < 512.0 && random + (3 - skill) as f64 * 0.1 < 0.8) {
        return None;
    }
    let scale = distance / 1000.0;
    Some([
        enemy_origin[0] + enemy_velocity[0] * scale,
        enemy_origin[1] + enemy_velocity[1] * scale,
        enemy_origin[2] + enemy_velocity[2] * scale,
    ])
}

/// Turret aim clamp (`turret.ts` `aim`): pitch/yaw windows per
/// `turretOrientation` (-1/-2/0/90/180/270), passthrough otherwise.
pub fn turret_aim_clamp(orientation: i32, pitch: f64, yaw: f64) -> (f64, f64) {
    let clamp = |v: f64, lo: f64, hi: f64| v.max(lo).min(hi);
    match orientation {
        -1 => {
            let mut p = pitch;
            if p < -90.0 {
                p += 360.0;
            }
            (p.min(-5.0), yaw)
        }
        -2 => {
            let mut p = pitch;
            if p > -90.0 {
                p -= 360.0;
            }
            (clamp(p, -355.0, -185.0), yaw)
        }
        0 => {
            let mut p = pitch;
            if p < -180.0 {
                p += 360.0;
            }
            let mut y = yaw;
            if y > 180.0 {
                y -= 360.0;
            }
            (clamp(p, -85.0, 85.0), clamp(y, -85.0, 85.0))
        }
        90 => {
            let mut p = pitch;
            if p < -180.0 {
                p += 360.0;
            }
            let mut y = yaw;
            if y > 270.0 {
                y -= 360.0;
            }
            (clamp(p, -85.0, 85.0), clamp(y, 5.0, 175.0))
        }
        180 => {
            let mut p = pitch;
            if p < -180.0 {
                p += 360.0;
            }
            (clamp(p, -85.0, 85.0), clamp(yaw, 95.0, 265.0))
        }
        270 => {
            let mut p = pitch;
            if p < -180.0 {
                p += 360.0;
            }
            let mut y = yaw;
            if y < 90.0 {
                y += 360.0;
            }
            (clamp(p, -85.0, 85.0), clamp(y, 185.0, 355.0))
        }
        _ => (pitch, yaw),
    }
}

/// Stalker `blocked` jump-band test: horizontal visibility of the landing
/// spot decides between the up and down jump (kernel reuse wrapper for the
/// director's blocked decision; the trace itself stays host-side).
pub fn stalker_blocked_jump_move(enemy_z: f64, self_z: f64) -> &'static str {
    if enemy_z >= self_z {
        "stalker_move_jump_up"
    } else {
        "stalker_move_jump_down"
    }
}

/// Stalker pain jump (`stalker.ts` `pain`): damage `> 10` jumps straight up
/// half the time when grounded, else pain. Returns the move name.
pub fn stalker_pain_move(damage: f64, grounded: bool, random: f64) -> Option<&'static str> {
    if damage > 10.0 {
        Some(if grounded && random < 0.5 {
            "stalker_move_jump_straightup"
        } else {
            "stalker_move_pain"
        })
    } else {
        None
    }
}

#[cfg(test)]
mod q2_monster_ai_tests {
    use super::*;

    #[test]
    fn machinegun_flash_selection() {
        assert_eq!(infantry_machinegun_flash(200, true, 255, 210, true), 200);
        assert_eq!(infantry_machinegun_flash(255, false, 255, 210, true), 22);
        assert_eq!(infantry_machinegun_flash(186, false, 255, 210, true), 26);
        assert_eq!(infantry_machinegun_flash(220, false, 255, 210, false), 37);
    }

    #[test]
    fn infantry_duck_and_sidestep() {
        assert!(infantry_duck_gate(false, 0, "infantry_move_run"));
        assert!(!infantry_duck_gate(true, 0, "infantry_move_run"));
        assert!(!infantry_duck_gate(false, INFANTRY_ATTAK103, "infantry_move_run"));
        assert!(!infantry_duck_gate(false, INFANTRY_ATTAK315, "infantry_move_run"));
        assert!(!infantry_duck_gate(false, 0, "infantry_move_attack2"));
        assert!(infantry_sidestep_gate(false, 0, "infantry_move_run"));
        assert!(!infantry_sidestep_gate(true, 0, "infantry_move_run"));
        assert!(infantry_sidestep_attack4(INFANTRY_ATTAK311, "infantry_move_attack3", None, false));
        assert!(!infantry_sidestep_attack4(INFANTRY_ATTAK311, "infantry_move_attack4", None, false));
        assert!(!infantry_sidestep_attack4(INFANTRY_ATTAK311, "infantry_move_attack3", None, true));
    }

    #[test]
    fn soldier_duck_and_sidestep() {
        assert!(!soldier_sidestep_gate("soldier_move_trip"));
        assert!(!soldier_sidestep_gate("soldier_move_attack5"));
        assert!(!soldier_sidestep_gate("soldier_move_pain4"));
        assert!(soldier_sidestep_gate("soldier_move_run"));
        assert_eq!(soldier_duck_move("soldier_move_attack6", false, 0.9), "soldier_move_trip");
        assert_eq!(soldier_duck_move("soldier_move_run", true, 0.9), "soldier_move_duck");
        assert_eq!(soldier_duck_move("soldier_move_run", false, 0.3), "soldier_move_duck");
        assert_eq!(soldier_duck_move("soldier_move_run", false, 0.7), "soldier_move_attack3");
    }

    #[test]
    fn trace_world_kinds() {
        assert!(source_trace_world(TRACE_HIT_NONE, false));
        assert!(source_trace_world(TRACE_HIT_WORLD, false));
        assert!(source_trace_world(TRACE_HIT_ACTOR, true));
        assert!(!source_trace_world(TRACE_HIT_ACTOR, false));
        assert!(!source_trace_world(99, false));
    }

    #[test]
    fn cloak_and_front_gates() {
        assert!(enemy_cloaked(true, true, Some(0.0)));
        assert!(!enemy_cloaked(true, true, Some(0.5)));
        assert!(!enemy_cloaked(false, true, Some(0.0)));
        assert_eq!(in_front_threshold(false, false, false), Some(0.3));
        assert_eq!(in_front_threshold(true, false, true), Some(0.15));
        assert_eq!(in_front_threshold(true, false, false), Some(-0.3));
        assert_eq!(in_front_threshold(true, true, false), None);
        assert!(parasite_drain_reachable([100.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert_eq!(mutant_check_attack(50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0), MutantAttack::Melee);
        assert_eq!(mutant_check_attack(100.0, 0.0, 10.0, 0.0, 10.0, 150.0, 0.95), MutantAttack::Missile);
        assert_eq!(mutant_check_attack(100.0, 0.0, 10.0, 0.0, 10.0, 150.0, 0.5), MutantAttack::None);
        assert_eq!(mutant_hit_damage(0.99), 14);
        assert_eq!(mutant_jump_damage(0.0, 500.0), 40);
        assert_eq!(mutant_jump_damage(0.0, 400.0), 0);
        assert_eq!(MEDIC_CABLE_OFFSETS.len(), 10);
        assert_eq!(medic_blaster_effects(185), 8);
        assert_eq!(medic_blaster_effects(198), 64);
        assert_eq!(medic_blaster_effects(0), 0);
        assert_eq!(brain_melee_damage(0.99), 19);
        assert_eq!(brain_tentacle_damage(0.99), 14);
        assert_eq!(berserk_spike_damage(0.99), 20);
        assert_eq!(berserk_club_damage(0.99), 10);
        assert!(berserk_pain1(10.0, 0.9));
        assert!(berserk_death1(50.0));
        assert_eq!(gladiator_melee_damage(0.99), 24);
        assert_eq!(GLADIATOR_RAIL_DAMAGE, 50);
        assert_eq!(gunner_pain_move(5.0), "gunner_move_pain3");
        assert_eq!(gunner_pain_move(20.0), "gunner_move_pain2");
        assert_eq!(gunner_pain_move(30.0), "gunner_move_pain1");
        assert_eq!(chick_pain_move(5.0), "chick_move_pain1");
        assert_eq!(chick_slash_damage(0.99), 15);
        assert_eq!(floater_hit_damage(0.99), 10);
        assert_eq!(FLYER_SLASH_DAMAGE, 5);
        assert_eq!(flyer_blaster_effects(85), 64);
        assert_eq!(hover_pain_move(false, true), "hover_move_pain1");
        assert_eq!(hover_pain_move(true, true), "hover_move_pain3");
        assert_eq!(FLIPPER_BITE_DAMAGE, 5);
        assert_eq!(insane_pain_band(10.0), 25);
        assert_eq!(insane_pain_band(60.0), 75);
        assert_eq!(insane_pain_band(90.0), 100);
        assert_eq!(tank_pain_move(20.0), "tank_move_pain1");
        assert_eq!(tank_blaster_flash(64), 1);
        assert_eq!(tank_rocket_flash(138), 23);
        assert_eq!(supertank_pain_move(5.0), "supertank_move_pain1");
        assert_eq!(supertank_rocket_flash(27), 70);
        assert_eq!(makron_attack_move(0.5), "makron_move_attack4");
        assert!(makron_pain_small_blocked(25.0, 0.1));
        assert!(!makron_pain_small_blocked(25.0, 0.3));
        assert!(makron_pain6_blocked(151.0, 0.0, 0.0));
        assert!(makron_pain6_blocked(120.0, 0.5, 0.4));
        assert!(!makron_pain6_blocked(120.0, 0.5, 0.3));
        assert_eq!(makron_pain_move(30.0), Some("makron_move_pain4"));
        assert_eq!(makron_pain_move(200.0), None);
        assert_eq!(jorg_pain_move(40.0), "jorg_move_pain1");
        assert_eq!(jorg_pain_move(75.0), "jorg_move_pain2");
        assert_eq!(boss2_pain_move(20.0), "boss2_move_pain_light");
        assert!(boss2_attack_mg(100.0, 0.9));
        assert_eq!(actor_name(0), "Hellrot");
        assert_eq!(actor_pause(0.0), 1.0);
        assert_eq!(boss_ranged_chance(false, true, 100.0), 0.8);
        assert_eq!(BOSS_TRACE_MASK, 33554457);
        assert_eq!(boss_explosion_height(0.5), 32);
        assert_eq!(ROGUE_DRAIN_MASK, 0x6000003);
        assert_eq!(rogue_dodge_chance(3), 1.0);
        assert!(rogue_dodge_eta(1.0));
        assert_eq!(CARRIER_SPREADS[0], 0.4);
        assert_eq!(carrier_spawn_time(2.0, 0.0), 4);
        assert_eq!(rogue_blocked_chance(2), 0.35);
        assert_eq!(rogue_floater_slide_chance(0), 0.0);
        assert_eq!(CHAINFIST_MOD, 40);
        assert!(reacts_to_pain(false, false, 3, true));
        assert!(!reacts_to_pain(false, false, 3, false));
        assert_eq!(slam_amount(0.0, 165.0), 1.0);
        assert_eq!(slam_damage(8.0, 1.0), 8);
        assert_eq!(guardian_attack(600.0, false), 2);
        assert_eq!(guardian_attack(200.0, false), 0);
        assert_eq!(ARACHNID_MELEE_DAMAGE, 15);
        assert_eq!(arachnid_rail_flash(7), 229);
        assert_eq!(arachnid_rail_flash(0), 228);
        assert_eq!(shambler_claw_damage(true, 0.5), 115);
        assert_eq!(shambler_claw_reach(false), 80);
        assert!(!parasite_drain_reachable([300.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert!(!parasite_drain_reachable([100.0, 0.0, 100.0], [0.0, 0.0, 0.0]));
    }

    #[test]
    fn attack_chance_bands() {
        let profile = normal_attack_chances();
        assert_eq!(profile.stand_ground, 0.7);
        assert_eq!(ranged_attack_chance(100.0, true, true, &profile), 0.7);
        assert_eq!(ranged_attack_chance(10.0, false, true, &profile), 0.4);
        assert_eq!(ranged_attack_chance(100.0, false, true, &profile), 0.25);
        assert_eq!(ranged_attack_chance(500.0, false, true, &profile), 0.06);
        assert_eq!(ranged_attack_chance(1000.0, false, true, &profile), 0.0);
        assert_eq!(ranged_attack_chance(100.0, true, false, &profile), 0.4);
        assert_eq!(ranged_attack_chance(100.0, false, false, &profile), 0.1);
        assert_eq!(ranged_attack_chance(750.0, false, false, &profile), 0.02);
        assert_eq!(ranged_attack_chance(1000.0, false, false, &profile), 0.0);
    }

    #[test]
    fn waist_probe_depth() {
        let wet = |_: [f64; 3]| 0x28;
        let dry = |_: [f64; 3]| 0;
        assert!(water_above_waist(&wet, [0.0, 0.0, 0.0], -18.0));
        assert!(!water_above_waist(&dry, [0.0, 0.0, 0.0], -18.0));
        // Only the first probe wet is not waist-deep.
        let shallow = |p: [f64; 3]| if p[2] < 0.0 { 0x28 } else { 0 };
        assert!(!water_above_waist(&shallow, [0.0, 0.0, 0.0], -18.0));
    }

    #[test]
    fn masks_by_edition() {
        assert_eq!(monster_solid_mask(false), 1 | 2 | 0x20000 | 0x2000000);
        assert_eq!(monster_solid_mask(true), 0x42020003);
        assert_eq!(attack_trace_mask(false), 1 | 2 | 8 | 16 | 0x2000000);
        assert_eq!(attack_trace_mask(true), 0x4200001b);
    }

    #[test]
    fn distances() {
        let b = ([-8.0, -8.0, -20.0], [8.0, 8.0, 24.0]);
        // Classic: 3-4-0 triangle length.
        assert_eq!(
            target_distance([0.0, 0.0, 0.0], b, [3.0, 4.0, 0.0], b, false),
            5.0
        );
        // Rerelease: overlapping boxes are distance zero.
        assert_eq!(
            target_distance([0.0, 0.0, 0.0], b, [10.0, 0.0, 0.0], b, true),
            0.0
        );
        // Rerelease: separated by 18 on x (10+8 vs 0+8 wait: gap = 10-8-8... computed below).
        let d = target_distance([0.0, 0.0, 0.0], b, [30.0, 0.0, 0.0], b, true);
        assert_eq!(d, 30.0 - 8.0 - 8.0);
    }

    #[test]
    fn facing_and_yaw() {
        assert!(facing_ideal(10.0, 0.0));
        assert!(facing_ideal(350.0, 0.0));
        assert!(!facing_ideal(100.0, 0.0));
        // Exact half turn reverses when the ideal lies ahead.
        assert_eq!(change_yaw_target(0.0, 180.0, 1000.0, false, 0.0), 180.0);
        // Speed clamp.
        assert_eq!(change_yaw_target(0.0, 90.0, 30.0, false, 0.0), 30.0);
        // Rerelease scales speed by frame_seconds * 10 (0.1s frame -> 1x... use 0.2 -> 2x).
        assert_eq!(change_yaw_target(0.0, 90.0, 30.0, true, 0.2), 60.0);
        // No quantization wrap: -30 stays -30 mod 360.
        assert_eq!(change_yaw_target(330.0, 300.0, 1000.0, false, 0.0), 300.0);
    }

    #[test]
    fn chase_order() {
        // Delta +x only: x cardinal 0, no diagonal; old = trunc(10/45)*45 = 0.
        let c = chase_yaw_candidates(10.0, [20.0, 0.0], 0, false);
        assert_eq!(c[0], 0);
        assert!(c.contains(&180)); // turnaround last
        assert_eq!(*c.last().unwrap(), 180);
        // Diagonal (0, 90) -> 45 first; turnaround skip test: old=45 -> turnaround 225.
        let d = chase_yaw_candidates(45.0, [20.0, 20.0], 0, false);
        assert_eq!(d[0], 45);
        // Swap when the y axis dominates and roll is even.
        let s = chase_yaw_candidates(45.0, [2.0, 20.0], 0, false);
        assert_eq!(s[0], 90);
        // Odd roll swaps the cardinals.
        let r = chase_yaw_candidates(45.0, [20.0, 2.0], 1, false);
        assert_eq!(r[0], 0);
        assert!(r.iter().all(|v| *v != -1));
    }

    #[test]
    fn slide_and_backtrack() {
        assert_eq!(slide_amount(20.0, true, 0.1, false, false, false), 0.8);
        assert_eq!(slide_amount(5.0, false, 0.1, false, true, true), 5.0);
        assert_eq!(slide_amount(20.0, false, 0.1, false, true, true), 8.0);
        assert_eq!(slide_amount(20.0, true, 0.1, true, false, false), 20.0);
        // Classic raw delta: 100 > 45 and < 315 backtracks.
        assert!(step_backtracks(100.0, 0.0, false, false, false));
        // Rerelease wrapped: -100 wraps to 260, still backtracks.
        assert!(step_backtracks(-100.0, 0.0, true, false, false));
        // Rogue widow exempt.
        assert!(!step_backtracks(100.0, 0.0, false, true, true));
        // Small delta does not.
        assert!(!step_backtracks(10.0, 0.0, true, false, false));
    }

    #[test]
    fn prone() {
        assert!(prone_shot_facing([1.0, 0.0, 0.0], [3.0, 0.0]));
        assert!(!prone_shot_facing([1.0, 0.0, 0.0], [0.0, 3.0]));
        assert!(!prone_shot_facing([1.0, 0.0, 0.0], [0.0, 0.0]));
        assert!(prone_shot_facing([0.6, 0.8, 0.0], [1.0, 1.0]));
    }
}
