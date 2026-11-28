// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease gunner/shambler/guardian kernels and live definitions.
//! Pure core of `src/content/q2/rerelease/monsters/gunner.ts`,
//! `shambler.ts`, and `guardian.ts`. World trace and weapons stay
//! host-bound.

/// Gunner species stats.
pub const GUNNER_HEALTH: f64 = 175.0;
pub const GUNNER_GIB: f64 = -70.0;
pub const GUNNER_MASS: f64 = 200.0;
pub const GUNNER_SCALE: f64 = 1.15;
pub const GUNNER_MODEL: &str = "models/monsters/gunner/tris.md2";
pub const GUNNER_CLASSNAME: &str = "monster_gunner";
pub const GUNNER_KIND: &str = "gunner";
pub const GUNNER_INITIAL_MOVE: &str = "gunner_move_stand";
/// Gunner grenade z window (+/-64) beyond 512 units.
pub const GUNNER_GRENADE_RANGE: f64 = 512.0;
pub const GUNNER_GRENADE_Z: f64 = 64.0;
/// Gunner pain: <=10 pain3, <=25 pain2, else pain1.
pub fn gunner_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "gunner_move_pain3"
    } else if damage <= 25.0 {
        "gunner_move_pain2"
    } else {
        "gunner_move_pain1"
    }
}
/// Gunner grenade check: 50% chance.
pub const GUNNER_GRENADE_CHANCE: f64 = 0.5;
/// Gunner fidget chance (0.05).
pub const GUNNER_FIDGET: f64 = 0.05;

/// Shambler species stats.
pub const SHAMBLER_HEALTH: f64 = 600.0;
pub const SHAMBLER_GIB: f64 = -60.0;
pub const SHAMBLER_MASS: f64 = 500.0;
pub const SHAMBLER_SCALE: f64 = 1.0;
pub const SHAMBLER_MODEL: &str = "models/monsters/shambler/tris.md2";
pub const SHAMBLER_CLASSNAME: &str = "monster_shambler";
pub const SHAMBLER_KIND: &str = "shambler";
pub const SHAMBLER_INITIAL_MOVE: &str = "shambler_move_stand";
/// Shambler swing range (80) and chance (0.5).
pub const SHAMBLER_SWING: f64 = 80.0;
pub const SHAMBLER_SWING_CHANCE: f64 = 0.5;
/// Shambler pain gate: damage <= 30 ignored unless random <= 0.2.
pub fn shambler_pain_ok(chainfist: bool, damage: f64, random: f64) -> bool {
    chainfist || damage > 30.0 || random <= 0.2
}

/// Guardian species stats.
pub const GUARDIAN_HEALTH: f64 = 2500.0;
pub const GUARDIAN_GIB: f64 = -200.0;
pub const GUARDIAN_MASS: f64 = 850.0;
pub const GUARDIAN_SCALE: f64 = 1.0;
pub const GUARDIAN_MODEL: &str = "models/monsters/guardian/tris.md2";
pub const GUARDIAN_CLASSNAME: &str = "monster_guardian";
pub const GUARDIAN_KIND: &str = "guardian";
pub const GUARDIAN_INITIAL_MOVE: &str = "guardian_move_stand";
/// Guardian pain gate: damage <= 10 ignored; <= 75 needs random <= 0.2.
pub fn guardian_pain_ok(chainfist: bool, damage: f64, random: f64) -> bool {
    chainfist || damage > 10.0 && (damage > 75.0 || random <= 0.2)
}

// ---------------------------------------------------------------------------
// Live execution layer: think/attack/pain/die state machines over the
// director host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `gunner.ts`, `shambler.ts` and `guardian.ts`. Pure `dispatch_*` kernels
// are callable without a host; `execute_*` functions draw host
// randomness/reads, consult them, then apply the result through the
// director/host seam. World trace, `fire*` weapon calls, beam updates,
// muzzleflash projection and gib spawning stay host-bound.
// ---------------------------------------------------------------------------

use crate::q2_foundation::{Q2MonsterDefinition, NORMAL_BOUNDS_MIN};
use crate::q2_gibs::GibOptions;
use crate::q2_live_callbacks::gib_spawn_plan;
use crate::q2_monster_director::{AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_common::{check_gib, LastAttackCause};
use crate::q2_rerelease_frames::GUARDIAN_FRAME_MAP;
use crate::q2_rerelease_frames::SHAMBLER_FRAME_MAP;
use crate::q2_rerelease_variant_defs::{GUARDIAN_BOUNDS_MAX, GUARDIAN_BOUNDS_MIN};

/// Rerelease gunner named callbacks (`rereleaseGunnerDefinition.callbacks`,
/// which spreads the base `gunnerDefinition.callbacks` first).
pub const GUNNER_THINK: &[&str] = &[
    "gunner_stand",
    "gunner_run",
    "gunner_dead",
    "gunner_idlesound",
    "gunner_opengun",
    "gunner_fidget",
    "gunner_duck_down",
    "gunner_duck_hold",
    "gunner_duck_up",
    "GunnerGrenade",
    "gunner_shrink",
    "gunner_runandshoot",
    "gunner_blind_check",
    "GunnerFire",
    "gunner_fire_chain",
    "gunner_refire_chain",
    "gunner_jump_now",
    "gunner_jump2_now",
    "gunner_jump_wait_land",
];
/// Shambler named callbacks.
pub const SHAMBLER_THINK: &[&str] = &[
    "shambler_run",
    "shambler_maybe_idle",
    "shambler_windup",
    "shambler_lightning_update",
    "ShamblerSaveLoc",
    "ShamblerCastLightning",
    "shambler_melee1",
    "shambler_melee2",
    "sham_smash10",
    "ShamClaw",
    "sham_swingl9",
    "sham_swingr9",
    "shambler_shrink",
    "shambler_dead",
    "shambler_bolt_free",
];
/// Guardian named callbacks (moves plus beam/boss source thinks).
pub const GUARDIAN_THINK: &[&str] = &[
    "guardian_run",
    "guardian_footstep",
    "BossExplode",
    "guardian_atk1",
    "guardian_atk1_charge",
    "guardian_atk1_finish",
    "guardian_atk2",
    "guardian_atk2_out",
    "guardian_fire_blaster",
    "guardian_laser_fire",
    "guardian_kick",
    "guardian_dead",
    "guardian_fire_update",
    "beam_think",
    "BossExplode_think",
];

fn frame_of(map: &[(&str, i32)], name: &str) -> i32 {
    map.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Gunner grenade flash id by frame (53/54/55/56 bands).
pub fn gunner_grenade_flash(frame: i32) -> i32 {
    use crate::q2_rerelease_frames::GUNNER_FRAME_MAP;
    let f = |n: &str| frame_of(GUNNER_FRAME_MAP, n);
    if frame == f("attak105") || frame == f("attak309") {
        53
    } else if frame == f("attak108") || frame == f("attak312") {
        54
    } else if frame == f("attak111") || frame == f("attak315") {
        55
    } else {
        56
    }
}
/// Gunner grenade2 flash id (256 + 56 - id band).
pub fn gunner_grenade2_flash(id: i32) -> i32 {
    256 + 56 - id
}
/// Gunner chain flash id (`45 + frame - attak216`).
pub fn gunner_chain_flash(frame: i32) -> i32 {
    use crate::q2_rerelease_frames::GUNNER_FRAME_MAP;
    45 + frame - frame_of(GUNNER_FRAME_MAP, "attak216")
}
/// Gunner grenade shot spec (50/600/2.5/90).
pub const GUNNER_GRENADE_SHOT: (f64, f64, f64, f64) = (50.0, 600.0, 2.5, 90.0);
/// Gunner chain shot spec (3/4/300/500/0).
pub const GUNNER_CHAIN_SHOT: (f64, f64, f64, f64, f64) = (3.0, 4.0, 300.0, 500.0, 0.0);
/// Gunner pain sound (coin flip).
pub fn gunner_pain_sound(random: f64) -> &'static str {
    if random < 0.5 {
        "gunner/gunpain2.wav"
    } else {
        "gunner/gunpain1.wav"
    }
}
/// Gunner death sound.
pub const GUNNER_DEATH_SOUND: &str = "gunner/death1.wav";
/// Gunner pain window (3s).
pub const GUNNER_PAIN_WINDOW: f64 = 3.0;
/// Gunner grenade re-arm stamp: `now + 2 + random`.
pub fn gunner_grenade_stamp(now: f64, random: f64) -> f64 {
    now + 2.0 + random
}
/// Gunner blind attack-end stamp: `now + random * 2`.
pub fn gunner_blind_stamp(now: f64, random: f64) -> f64 {
    now + random * 2.0
}
/// Gunner jumping gate.
pub fn gunner_jumping(move_name: &str) -> bool {
    matches!(move_name, "gunner_move_jump" | "gunner_move_jump2")
}
/// Gunner shooting gate (duck/sidestep suppression).
pub fn gunner_shooting(move_name: &str) -> bool {
    matches!(
        move_name,
        "gunner_move_attack_chain"
            | "gunner_move_fire_chain"
            | "gunner_move_attack_grenade"
            | "gunner_move_attack_grenade2"
    )
}
/// Rerelease gunner `run`.
pub fn gunner_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gunner_move_stand"
    } else {
        "gunner_move_run"
    }
}
/// Rerelease gunner `pain` move (existing banded kernel, module head).
pub fn gunner_pain_move(damage: f64) -> &'static str {
    gunner_pain(damage)
}
/// Rerelease gunner `die`: gib or already dead yields no move.
pub fn gunner_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("gunner_move_death")
    }
}
/// Rerelease gunner `attack` (non-blind).
pub fn gunner_attack(
    distance: f64,
    timestamp: f64,
    now: f64,
    clear_chain: bool,
    grenade_ready: bool,
    random: f64,
    choose_grenade2: bool,
) -> Option<&'static str> {
    if timestamp > now || (distance <= 175.0 && clear_chain) {
        return Some("gunner_move_attack_chain");
    }
    if timestamp <= now && random <= 0.5 && grenade_ready {
        return Some(if choose_grenade2 {
            "gunner_move_attack_grenade2"
        } else {
            "gunner_move_attack_grenade"
        });
    }
    if clear_chain {
        return Some("gunner_move_attack_chain");
    }
    None
}
/// Rerelease gunner blind `attack`: grenade-only on success.
pub fn gunner_blind_attack(
    blind_delay: f64,
    choice: f64,
    target_empty: bool,
    grenade_ready: bool,
    choose_grenade2: bool,
) -> Option<&'static str> {
    let chance = crate::q2_rerelease_tank::blind_chance(blind_delay);
    if target_empty || choice > chance {
        return None;
    }
    if grenade_ready {
        Some(if choose_grenade2 {
            "gunner_move_attack_grenade2"
        } else {
            "gunner_move_attack_grenade"
        })
    } else {
        None
    }
}
/// Rerelease gunner blind chance tiers (shared with tank blind law).
pub fn gunner_blind_chance(delay: f64) -> f64 {
    crate::q2_rerelease_tank::blind_chance(delay)
}
/// Rerelease gunner `refire_chain`: alive, visible, coin flip continues.
pub fn gunner_refire_chain(alive: bool, visible: bool, random: f64) -> &'static str {
    if alive && visible && random <= 0.5 {
        "gunner_move_fire_chain"
    } else {
        "gunner_move_endfire_chain"
    }
}
/// Rerelease gunner `fidget`: only off stand ground, with no enemy, and
/// on a rare roll (the rerelease adds the enemy-null gate over the base).
pub fn gunner_fidget(stand_ground: bool, has_enemy: bool, random: f64) -> bool {
    !stand_ground && !has_enemy && random <= 0.05
}
/// Rerelease gunner grenade vertical impulse (`grenade`): when no pitch
/// solution exists, lob high; otherwise a small random pop.
pub fn gunner_grenade_up(predicted_null: bool, random: f64) -> f64 {
    if predicted_null {
        200.0 + (random * 2.0 - 1.0) * 10.0
    } else {
        random * 10.0
    }
}
/// Base gunner `gunner_duck_down`: `None` when already ducked (no-op),
/// else duck and flag the skill-gated grenade shot.
pub fn gunner_duck_down(ducked: bool, skill: i32, random: f64) -> Option<bool> {
    if ducked {
        return None;
    }
    Some(skill >= 2 && random > 0.5)
}
/// Rerelease gunner jump impulse (up flag).
pub fn gunner_jump(up: bool) -> (f64, f64) {
    if up {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Rerelease gunner `blindFire` flag (`rereleaseGunnerDefinition`).
pub const GUNNER_BLIND_FIRE: bool = true;
/// Rerelease gunner sight/search sounds (`sight` / `search`).
pub const GUNNER_SIGHT_SOUND: &str = "gunner/sight1.wav";
pub const GUNNER_SEARCH_SOUND: &str = "gunner/gunsrch1.wav";
/// Inherited base-callback sounds (`gunnerDefinition.callbacks` spread).
pub const GUNNER_IDLE_SOUND: &str = "gunner/gunidle1.wav";
pub const GUNNER_OPENGUN_SOUND: &str = "gunner/gunatck1.wav";
/// Rerelease gunner `blocked` jump heights (`blockedCheckJump(192, 40)`).
pub const GUNNER_JUMP_DROP: f64 = 192.0;
pub const GUNNER_JUMP_HEIGHT: f64 = 40.0;
/// Rerelease gunner grenade fire parameters (`fireGrenade(50, 600, 2.5, 90)`).
pub const GUNNER_GRENADE_DAMAGE: f64 = 50.0;
pub const GUNNER_GRENADE_SPEED: f64 = 600.0;
pub const GUNNER_GRENADE_RADIUS: f64 = 2.5;
pub const GUNNER_GRENADE_RADIUS_DAMAGE: f64 = 90.0;
/// Rerelease gunner chain fire parameters (`fireBullet(3, 4, 300, 500, 0)`).
pub const GUNNER_CHAIN_DAMAGE: f64 = 3.0;
pub const GUNNER_CHAIN_SPREAD: f64 = 4.0;
pub const GUNNER_CHAIN_SPEED: f64 = 300.0;
pub const GUNNER_CHAIN_RANGE: f64 = 500.0;
/// Rerelease gunner `gunner_shrink` bounds max z.
pub const GUNNER_SHRINK_MAX_Z: f64 = -4.0;

/// Rerelease gunner grenade spread/flash by frame (`grenade` burst bands).
pub fn gunner_grenade_spread(frame: i32) -> (f64, i32) {
    use crate::q2_rerelease_frames::GUNNER_FRAME_MAP;
    let f = |n: &str| frame_of(GUNNER_FRAME_MAP, n);
    if frame == f("attak105") || frame == f("attak309") {
        (-0.1, 53)
    } else if frame == f("attak108") || frame == f("attak312") {
        (-0.05, 54)
    } else if frame == f("attak111") || frame == f("attak315") {
        (0.05, 55)
    } else {
        (0.1, 56)
    }
}
/// Rerelease gunner grenade pitch clamp (`max(-0.5, min(0.4, nz))`).
pub fn gunner_grenade_pitch(normalized_z: f64) -> f64 {
    normalized_z.clamp(-0.5, 0.4)
}
/// Rerelease gunner grenade aim lift (`distance > 512`, `|z| < 64`).
pub fn gunner_grenade_aim_lift(distance: f64, aim_z: f64) -> f64 {
    if distance > GUNNER_GRENADE_RANGE && aim_z.abs() < GUNNER_GRENADE_Z {
        aim_z + distance - GUNNER_GRENADE_RANGE
    } else {
        aim_z
    }
}
/// Rerelease gunner `grenadeCheck` (`clearShot` + `>=100` + pitch gate).
pub fn gunner_grenade_check(
    has_enemy: bool,
    clear_shot: bool,
    distance: f64,
    pitch_ok: bool,
) -> bool {
    has_enemy && clear_shot && distance >= 100.0 && pitch_ok
}
/// Rerelease gunner `reactsToPain`: `!ducked && !combatPoint && (skill<3 || chainfist)`.
pub fn gunner_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    !ducked && !combat_point && (skill < 3 || chainfist)
}
/// Rerelease gunner `duck`: `(duck, fire_grenade)`.
pub fn gunner_duck(jumping: bool, shooting: bool, move_name: &str, random: f64) -> (bool, bool) {
    if gunner_jumping(move_name) || jumping {
        return (false, false);
    }
    if gunner_shooting(move_name) || shooting {
        return (false, false);
    }
    let fire = random > 0.5;
    (true, fire)
}
/// Rerelease gunner `sidestep` gate.
pub fn gunner_sidestep(jumping: bool, shooting: bool, move_name: &str) -> bool {
    if gunner_jumping(move_name) || jumping || gunner_shooting(move_name) || shooting {
        return false;
    }
    if move_name == "gunner_move_pain1" {
        return false;
    }
    true
}
/// Rerelease gunner `blocked` jump move (`up` -> jump2, `down` -> jump).
pub fn gunner_blocked_move(jump_result: &str) -> Option<&'static str> {
    match jump_result {
        "up" => Some("gunner_move_jump2"),
        "down" => Some("gunner_move_jump"),
        _ => None,
    }
}
/// Rerelease gunner `gunner_jump_wait_land` frame step.
pub fn gunner_jump_wait_frame(frame: i32, grounded: bool, jump_finished: bool) -> i32 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

/// Shambler `run` (`brutal` is set host-side by the caller).
pub fn shambler_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "shambler_move_stand"
    } else {
        "shambler_move_run"
    }
}
/// Shambler `brutal`: enemy is a player.
pub fn shambler_brutal(has_enemy: bool, is_player: bool) -> bool {
    has_enemy && is_player
}
/// Shambler ranged `attack` (lightning).
pub fn shambler_ranged_move() -> &'static str {
    "shambler_attack_magic"
}
/// Shambler `melee`: smash at full health or high roll, else swing hands.
pub fn shambler_melee(random: f64, full_health: bool) -> &'static str {
    if random > 0.6 || full_health {
        "shambler_attack_smash"
    } else if random > 0.3 {
        "shambler_attack_swingl"
    } else {
        "shambler_attack_swingr"
    }
}
/// Shambler pain sound.
pub const SHAMBLER_PAIN_SOUND: &str = "shambler/shurt2.wav";
/// Shambler death sound.
pub const SHAMBLER_DEATH_SOUND: &str = "shambler/sdeath.wav";
/// Shambler pain window (2s).
pub const SHAMBLER_PAIN_WINDOW: f64 = 2.0;
/// Shambler pain stamp quantum (0.001s).
pub const SHAMBLER_PAIN_STAMP: f64 = 0.001;
/// Shambler pain frame block (smash/swing bands, skill-gated host-side).
pub fn shambler_pain_frame_blocked(frame: i32) -> bool {
    (frame >= frame_of(SHAMBLER_FRAME_MAP, "smash01")
        && frame <= frame_of(SHAMBLER_FRAME_MAP, "smash12"))
        || (frame >= frame_of(SHAMBLER_FRAME_MAP, "swingl01")
            && frame <= frame_of(SHAMBLER_FRAME_MAP, "swingl09"))
        || (frame >= frame_of(SHAMBLER_FRAME_MAP, "swingr01")
            && frame <= frame_of(SHAMBLER_FRAME_MAP, "swingr09"))
}
/// Shambler `die`: gib or already dead yields no move.
pub fn shambler_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("shambler_move_death")
    }
}
/// Shambler swing follow-up: within 80 and coin flip chains the opposite hand.
pub fn shambler_swing_chain(distance: f64, random: f64) -> bool {
    distance < 80.0 && random < 0.5
}
/// Shambler claw shot spec (smash/claw damage + kick base).
pub fn shambler_claw_damage(smash: bool, random: f64) -> f64 {
    if smash {
        110.0 + (random * 10.0).trunc()
    } else {
        70.0 + (random * 10.0).trunc()
    }
}
/// Shambler claw kick.
pub fn shambler_claw_kick(smash: bool) -> f64 {
    if smash {
        120.0
    } else {
        80.0
    }
}

/// Shambler sight/idle/windup sounds.
pub const SHAMBLER_SIGHT_SOUND: &str = "shambler/ssight.wav";
pub const SHAMBLER_IDLE_SOUND: &str = "shambler/sidle.wav";
pub const SHAMBLER_WINDUP_SOUND: &str = "shambler/sattck1.wav";
pub const SHAMBLER_SAVE_SOUND: &str = "shambler/sboom.wav";
pub const SHAMBLER_SMACK_SOUND: &str = "shambler/smack.wav";
pub const SHAMBLER_MELEE1_SOUND: &str = "shambler/melee1.wav";
pub const SHAMBLER_MELEE2_SOUND: &str = "shambler/melee2.wav";
/// Shambler lightning beam width / bolt lifetime (host remainder).
pub const SHAMBLER_BEAM_WIDTH: f64 = 2.0;
pub const SHAMBLER_BOLT_LIFETIME: f64 = 0.1;
/// Shambler lightning hand tables (`shambler.ts` `leftHand` / `rightHand`).
pub const SHAMBLER_LEFT_HAND: [[f64; 3]; 5] = [
    [44.0, 36.0, 25.0],
    [10.0, 44.0, 57.0],
    [-1.0, 40.0, 70.0],
    [-10.0, 34.0, 75.0],
    [7.4, 24.0, 89.0],
];
pub const SHAMBLER_RIGHT_HAND: [[f64; 3]; 5] = [
    [28.0, -38.0, 25.0],
    [31.0, -7.0, 70.0],
    [20.0, 0.0, 80.0],
    [16.0, 1.2, 81.0],
    [27.0, -11.0, 83.0],
];
/// Shambler `sham_swingl9` / `sham_swingr9` follow-up move.
pub fn shambler_swing_followup(from_left: bool) -> &'static str {
    if from_left {
        "shambler_attack_swingr"
    } else {
        "shambler_attack_swingl"
    }
}
/// Shambler `shambler_maybe_idle` sound roll (`> 0.8`).
pub fn shambler_maybe_idle(random: f64) -> bool {
    random > 0.8
}
/// Shambler `ShamblerCastLightning` fallback offset scan (`z = 48 - i*4`).
pub fn shambler_cast_offset(clear_index: Option<usize>) -> [f64; 3] {
    let i = clear_index.unwrap_or(0);
    [0.0, 0.0, 48.0 - (i as f64) * 4.0]
}
/// Shambler `reactsToPain` (shared law).
pub fn shambler_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    !ducked && !combat_point && (skill < 3 || chainfist)
}
/// Shambler `claw` charge distance (smash 0, claw 10).
pub fn shambler_claw_charge(smash: bool) -> f64 {
    if smash {
        0.0
    } else {
        10.0
    }
}
/// Shambler `claw` hit offset x/z by bounds min (host supplies `min_x`).
pub fn shambler_claw_offset(min_x: f64) -> [f64; 3] {
    [80.0, min_x, -4.0]
}
/// Shambler `ShamblerCastLightning` bullet spec (`fireBullet(..., 15, 0, 0, 45)`).
pub const SHAMBLER_CAST_SPREAD: f64 = 15.0;
/// Shambler `ShamblerCastLightning` bullet kick.
pub const SHAMBLER_CAST_KICK: f64 = 45.0;
/// Shambler `ShamblerCastLightning` trace length.
pub const SHAMBLER_CAST_TRACE_LEN: f64 = 8192.0;
/// Shambler `ShamblerCastLightning` trace mask (`0x46004003 | 8 | 16`).
pub const SHAMBLER_CAST_TRACE_MASK: i32 = 0x46004003 | 8 | 16;
/// Shambler `ShamblerCastLightning` base damage (`8 + floor(rand * 4)`).
pub fn shambler_cast_damage(random: f64) -> f64 {
    8.0 + (random * 4.0).trunc()
}
/// Shambler `shambler_shrink` bounds max z.
pub const SHAMBLER_SHRINK_MAX_Z: f64 = 0.0;
/// Shambler `shambler_dead` corpse bounds.
pub const SHAMBLER_DEAD_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 0.0]);

/// Guardian `run`.
pub fn guardian_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "guardian_move_stand"
    } else {
        "guardian_move_run"
    }
}
/// Guardian `attack`: far laser, else kick in melee band, else spin.
pub fn guardian_attack(distance: f64, melee_ready: bool) -> &'static str {
    if distance > 500.0 {
        "guardian_move_atk2_in"
    } else if melee_ready && distance < 120.0 {
        "guardian_move_kick"
    } else {
        "guardian_move_atk1_in"
    }
}
/// Guardian pain sound: none in TS (spin stop instead).
pub const GUARDIAN_SPIN_LOOP: &str = "weapons/hyprbl1a.wav";
/// Guardian spin charge sound.
pub const GUARDIAN_SPIN_CHARGE: &str = "weapons/hyprbu1a.wav";
/// Guardian laser sound.
pub const GUARDIAN_LASER_SOUND: &str = "weapons/laser2.wav";
/// Guardian footstep sound.
pub const GUARDIAN_FOOTSTEP_SOUND: &str = "zortemp/step.wav";
/// Guardian pain window (3s).
pub const GUARDIAN_PAIN_WINDOW: f64 = 3.0;
/// Guardian pain frame block: spin, fire, or kick bands.
pub fn guardian_pain_frame_blocked(frame: i32) -> bool {
    (frame >= frame_of(GUARDIAN_FRAME_MAP, "atk1_spin1")
        && frame <= frame_of(GUARDIAN_FRAME_MAP, "atk1_spin15"))
        || (frame >= frame_of(GUARDIAN_FRAME_MAP, "atk2_fire1")
            && frame <= frame_of(GUARDIAN_FRAME_MAP, "atk2_fire4"))
        || (frame >= frame_of(GUARDIAN_FRAME_MAP, "kick_in1")
            && frame <= frame_of(GUARDIAN_FRAME_MAP, "kick_in13"))
}
/// Guardian `die` (unconditional death move, no gib branch).
pub fn guardian_die_move() -> &'static str {
    "guardian_move_death"
}
/// Guardian `atk1` timestamp: `now + 0.65 + random * 1.5`.
pub fn guardian_atk1_timestamp(now: f64, random: f64) -> f64 {
    now + 0.65 + random * 1.5
}
/// Guardian blaster shot spec.
pub const GUARDIAN_BLASTER_SHOT: (f64, f64, f64) = (2.0, 1000.0, 64.0);
/// Guardian blaster flash id.
pub const GUARDIAN_BLASTER_FLASH: i32 = 227;
/// Guardian kick shot spec.
pub const GUARDIAN_KICK_SHOT: (f64, f64) = (85.0, 700.0);
/// Guardian laser beam damage (`fireMonsterBeam(..., 25, ...)`).
pub const GUARDIAN_LASER_DAMAGE: f64 = 25.0;
/// Guardian `guardian_laser_fire` muzzle offsets by frame parity.
pub const GUARDIAN_LASER_OFFSET_ODD: [f64; 3] = [125.0, -70.0, 60.0];
pub const GUARDIAN_LASER_OFFSET_EVEN: [f64; 3] = [112.0, -62.0, 60.0];
/// Guardian `reactsToPain` (shared law).
pub fn guardian_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    !ducked && !combat_point && (skill < 3 || chainfist)
}
/// Guardian `guardian_fire_blaster` spin loop redirect (`atk1_spin12` -> spin5).
pub fn guardian_blaster_redirect(
    frame: i32,
    timestamp: f64,
    now: f64,
    alive: bool,
    visible: bool,
) -> bool {
    alive && visible && frame == frame_of(GUARDIAN_FRAME_MAP, "atk1_spin12") && timestamp > now
}
/// Guardian `guardian_kick` melee timestamp on miss (`now + 1`).
pub fn guardian_kick_stamp(now: f64) -> f64 {
    now + 1.0
}
/// Guardian `guardian_dead` gib damage (`throwGib(..., 125)` scale).
pub const GUARDIAN_GIB_DAMAGE: f64 = 125.0;
/// Guardian `guardian_fire_update` laser muzzle offset by frame parity.
pub fn guardian_laser_offset(frame: i32) -> [f64; 3] {
    if frame & 1 != 0 {
        GUARDIAN_LASER_OFFSET_ODD
    } else {
        GUARDIAN_LASER_OFFSET_EVEN
    }
}

/// Rerelease gunner top bound (`rerelease/m_gunner.cpp`: `{16, 16, 36}`).
pub const GUNNER_RR_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 36.0];

/// Rerelease gunner definition row (TS `rereleaseGunnerDefinition`).
/// Ranged-only (chain/grenade) with blind fire; `bounds_max.z = 36.0` and
/// scale is `Math.fround(1.15)` (`GUNNER_SCALE`).
pub fn gunner_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: GUNNER_CLASSNAME,
        kind: GUNNER_KIND,
        model: GUNNER_MODEL,
        health: GUNNER_HEALTH,
        gib_health: GUNNER_GIB,
        mass: GUNNER_MASS,
        bounds_min: NORMAL_BOUNDS_MIN,
        bounds_max: GUNNER_RR_BOUNDS_MAX,
        scale: GUNNER_SCALE,
        initial_move: GUNNER_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Rerelease gunner definition rows, in TS order (single row).
pub fn gunner_definitions() -> Vec<Q2MonsterDefinition> {
    vec![gunner_definition()]
}

/// TS `rereleaseGunnerDefinition` assembly. The weapon (`fire*` calls)
/// stay host-bound; the row is identical to [`gunner_definitions`].
pub fn create_rerelease_gunner_definition() -> Q2MonsterDefinition {
    gunner_definition()
}

/// Guardian definition row (TS `createGuardianDefinition` return).
/// Melee (kick) and ranged (blaster/laser); no blind fire. Bounds
/// reuse [`GUARDIAN_BOUNDS_MIN`] / [`GUARDIAN_BOUNDS_MAX`].
pub fn guardian_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: GUARDIAN_CLASSNAME,
        kind: GUARDIAN_KIND,
        model: GUARDIAN_MODEL,
        health: GUARDIAN_HEALTH,
        gib_health: GUARDIAN_GIB,
        mass: GUARDIAN_MASS,
        bounds_min: GUARDIAN_BOUNDS_MIN,
        bounds_max: GUARDIAN_BOUNDS_MAX,
        scale: GUARDIAN_SCALE,
        initial_move: GUARDIAN_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Guardian definition rows, in TS order (single row).
pub fn guardian_definitions() -> Vec<Q2MonsterDefinition> {
    vec![guardian_definition()]
}

/// TS `createGuardianDefinition(monsters)` assembly. The beam/boss
/// source thinks and `fire*` weapon calls stay host-bound; the row is
/// identical to [`guardian_definitions`].
pub fn create_guardian_definition() -> Q2MonsterDefinition {
    guardian_definition()
}

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_gunner", "gunner_run", GUNNER_INITIAL_MOVE),
        ("monster_shambler", "shambler_run", SHAMBLER_INITIAL_MOVE),
        ("monster_guardian", "guardian_run", GUARDIAN_INITIAL_MOVE),
    ]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

fn distance_to_enemy(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<f64> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let o = host.origin(actor);
    let e = host.origin(enemy);
    let dx = e[0] - o[0];
    let dy = e[1] - o[1];
    let dz = e[2] - o[2];
    Some((dx * dx + dy * dy + dz * dz).sqrt())
}

fn trace_clear(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
    mask: i32,
) -> bool {
    let m = match director.get(actor) {
        Some(m) => m,
        None => return false,
    };
    let enemy = match m.enemy {
        Some(e) => e,
        None => return false,
    };
    let from = host.origin(actor);
    let to = host.origin(enemy);
    host.trace_visible(from, to, actor, mask).fraction >= 0.5
}

/// Executable gunner `run` (`run`: `finishDodge` + base run).
pub fn execute_gunner_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    director.finish_dodge(actor);
    let mv = gunner_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gunner `attack` (blind or non-blind; `finishDodge` first).
pub fn execute_gunner_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let distance = distance_to_enemy(director, actor, &*host)?;
    let (timestamp, now, attack_state, blind_delay, blind_target) = {
        let m = director.get(actor)?;
        (
            m.timestamp,
            host.now(),
            m.attack_state,
            m.blind_delay,
            m.blind_target,
        )
    };
    if attack_state == AttackState::Blind {
        if timestamp > now {
            return None;
        }
        let choice = host.random();
        let bump = 4.1 + host.random() * 3.0;
        if let Some(m) = director.get_mut(actor) {
            m.blind_delay += bump;
        }
        if blind_target == [0.0, 0.0, 0.0] || choice > gunner_blind_chance(blind_delay) {
            return None;
        }
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
        }
        // `grenadeCheck`: clear shot, `>=100` from the muzzle to the
        // (here blind) target, and a pitch solution. The pitch solve
        // (`calculatePitchToFire`) is host-bound and approximated by
        // the sight line; the distance gate is applied exactly.
        let clear_shot = trace_clear(director, actor, &*host, 0x46004003);
        let origin = host.origin(actor);
        let dx = blind_target[0] - origin[0];
        let dy = blind_target[1] - origin[1];
        let dz = blind_target[2] - origin[2];
        let blind_distance = (dx * dx + dy * dy + dz * dz).sqrt();
        let grenade_ready = gunner_grenade_check(true, clear_shot, blind_distance, clear_shot);
        if grenade_ready {
            let mv = if host.random() < 0.5 {
                "gunner_move_attack_grenade2"
            } else {
                "gunner_move_attack_grenade"
            };
            if let Some(m) = director.get_mut(actor) {
                m.attack_finished = gunner_blind_stamp(now, host.random());
                m.timestamp = gunner_grenade_stamp(now, host.random());
            }
            director.set_move(actor, mv);
            return Some(mv);
        }
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
            m.timestamp = gunner_grenade_stamp(now, host.random());
        }
        return None;
    }
    let clear_chain = trace_clear(director, actor, &*host, 0x46004003);
    // `grenadeCheck` (see the blind branch): the pitch solve is
    // host-bound and approximated by the sight line here.
    let grenade_ready = gunner_grenade_check(true, clear_chain, distance, clear_chain);
    let mv = gunner_attack(
        distance,
        timestamp,
        now,
        clear_chain,
        grenade_ready,
        host.random(),
        host.random() < 0.5,
    )?;
    if mv == "gunner_move_attack_grenade" || mv == "gunner_move_attack_grenade2" {
        if let Some(m) = director.get_mut(actor) {
            m.timestamp = gunner_grenade_stamp(now, host.random());
        }
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gunner `pain`: skin stamp, jump/window gates, sound, move.
/// `chainfist` is the `meansOfDeath == 40` cause gate; `finishDodge` runs
/// first and `reactsToPain` gates the move (timer still stamps first).
#[allow(clippy::too_many_arguments)]
pub fn execute_gunner_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let (health, max_health, pain_time, now, move_name, ducked, combat_point) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.current_move.name.clone(),
            m.ducked,
            m.combat_point,
        )
    };
    host.set_skin(actor, if health < max_health / 2.0 { 1 } else { 0 });
    if gunner_jumping(&move_name) || now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + GUNNER_PAIN_WINDOW;
    }
    let pain_roll = host.random();
    host.emit_sound(actor, gunner_pain_sound(pain_roll));
    if !gunner_reacts(ducked, combat_point, host.skill(), chainfist) {
        return None;
    }
    let mv = gunner_pain(damage);
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = false;
    }
    if ducked {
        director.set_duck(actor, false);
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gunner `die`: gib or death move. `damage` is the TS
/// `reaction.damage` driving the gib impulse (host passes the killer).
/// Gib models stay host-bound (counts/options only, like berserk).
pub fn execute_gunner_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = health <= gib_health;
    if dead && !should_gib {
        return None;
    }
    if should_gib {
        host.emit_sound(actor, "misc/udeath.wav");
        // TS halves the skin (`trunc(skin / 2)`); the director has no
        // skin getter, so the host remainder owns that stamp.
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions::default();
        let mut plans = Vec::new();
        // 2x bone + 2x sm_meat (plain toss gibs).
        for _ in 0..2 {
            for _ in 0..2 {
                if let Ok(p) = gib_spawn_plan(
                    origin,
                    bmin,
                    bmax,
                    vel,
                    [0.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    0,
                    0,
                    0,
                    damage,
                    def,
                    rerelease,
                    [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                    host.random(),
                    [host.random(), host.random(), host.random()],
                    host.random(),
                ) {
                    plans.push(p);
                }
            }
        }
        // Skinned parts: chest/garm/gun/foot/head (garm/gun upright,
        // head carries the head flag).
        for part in ["chest", "garm", "gun", "foot", "head"] {
            if let Ok(p) = gib_spawn_plan(
                origin,
                bmin,
                bmax,
                vel,
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                0,
                0,
                0,
                damage,
                GibOptions {
                    skinned: true,
                    upright: part == "garm" || part == "gun",
                    head: part == "head",
                    ..def
                },
                rerelease,
                [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                host.random(),
                [host.random(), host.random(), host.random()],
                host.random(),
            ) {
                plans.push(p);
            }
        }
        for p in &plans {
            host.spawn_gib(p);
        }
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, GUNNER_DEATH_SOUND);
    let mv = gunner_die_move(false, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable gunner `gunner_refire_chain` (frame callback).
pub fn execute_gunner_refire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let mv = gunner_refire_chain(alive, visible, host.random());
    director.set_move(actor, mv);
    mv
}

/// Executable shambler `run` (brutal stamp + move).
pub fn execute_shambler_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand, has_enemy, is_player) = {
        let m = director.get(actor)?;
        let is_player = m.enemy.map(|e| host.is_player(e)).unwrap_or(false);
        (m.stand_ground, m.enemy.is_some(), is_player)
    };
    if let Some(m) = director.get_mut(actor) {
        m.brutal = shambler_brutal(has_enemy, is_player);
    }
    let mv = shambler_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable shambler `melee` (full-health smash else coin bands).
pub fn execute_shambler_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health) = {
        let m = director.get(actor)?;
        (host.health(actor), m.max_health)
    };
    let mv = shambler_melee(host.random(), health == max_health);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable shambler `pain`: timestamp-stamp + chainfist/skill gates.
#[allow(clippy::too_many_arguments)]
pub fn execute_shambler_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    skill: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (frame, pain_time, now) = {
        let m = director.get(actor)?;
        (m.frame, m.pain_time, host.now())
    };
    // Pre-stamp (`entity.timestamp = now + 0.001`) mirrors the TS quantum
    // gate; the director carries it as `timestamp` while pain respects
    // `painTime`.
    let (timestamp, _) = {
        let m = director.get(actor)?;
        (m.timestamp, ())
    };
    if now < timestamp {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.timestamp = now + SHAMBLER_PAIN_STAMP;
    }
    host.emit_sound(actor, SHAMBLER_PAIN_SOUND);
    if !shambler_pain_ok(chainfist, damage, host.random()) {
        return None;
    }
    if skill >= 2 && shambler_pain_frame_blocked(frame) {
        return None;
    }
    let (ducked, combat_point) = {
        let m = director.get(actor)?;
        (m.ducked, m.combat_point)
    };
    if !shambler_reacts(ducked, combat_point, skill, chainfist) {
        return None;
    }
    if now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + SHAMBLER_PAIN_WINDOW;
    }
    director.set_move(actor, "shambler_move_pain");
    Some("shambler_move_pain")
}

/// Executable shambler `die`: gib or death move. `damage` is the TS
/// `reaction.damage` driving the gib impulse (host passes the killer).
/// Gib models stay host-bound (counts/options only, like berserk).
/// `clearBeam` (hide/remove `beam`/`beam2`) has no seam and stays
/// host-bound; the host must run it before this move is applied.
/// Callers without a `lastAttack` cause use the no-cause path below
/// (same as tank: the cause defaults to `None`).
pub fn execute_shambler_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    execute_shambler_die_with_cause(director, actor, damage, host, None)
}
/// Cause-aware shambler `die` (see `execute_shambler_die`). `cause` is
/// the caller-owned `entity.lastAttack?.cause` for the `checkGib`
/// means-20 leg (dead by q2 means 20 still gibs, per TS `common.ts`).
#[allow(clippy::too_many_arguments)]
pub fn execute_shambler_die_with_cause(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
    cause: Option<LastAttackCause>,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = check_gib(health, gib_health, dead, cause);
    if dead && !should_gib {
        return None;
    }
    if should_gib {
        host.emit_sound(actor, "misc/udeath.wav");
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions::default();
        // sm_meat + chest (plain toss), head2 (head flag).
        let mut plans = Vec::new();
        for _ in 0..2 {
            if let Ok(p) = gib_spawn_plan(
                origin,
                bmin,
                bmax,
                vel,
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                0,
                0,
                0,
                damage,
                def,
                rerelease,
                [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                host.random(),
                [host.random(), host.random(), host.random()],
                host.random(),
            ) {
                plans.push(p);
            }
        }
        if let Ok(p) = gib_spawn_plan(
            origin,
            bmin,
            bmax,
            vel,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            damage,
            GibOptions { head: true, ..def },
            rerelease,
            [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
            host.random(),
            [host.random(), host.random(), host.random()],
            host.random(),
        ) {
            plans.push(p);
        }
        for p in &plans {
            host.spawn_gib(p);
        }
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, SHAMBLER_DEATH_SOUND);
    let mv = shambler_die_move(false, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable guardian `run`.
pub fn execute_guardian_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = guardian_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable guardian `attack`: far laser / kick / spin.
pub fn execute_guardian_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let distance = distance_to_enemy(director, actor, &*host)?;
    let (melee_time, now) = {
        let m = director.get(actor)?;
        (m.melee_time, host.now())
    };
    let mv = guardian_attack(distance, melee_time < now);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable guardian `pain`: chainfist/skill gates + frame blocks.
pub fn execute_guardian_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (frame, pain_time, now) = {
        let m = director.get(actor)?;
        (m.frame, m.pain_time, host.now())
    };
    if (!chainfist && damage <= 10.0) || now < pain_time {
        return None;
    }
    if !chainfist && damage <= 75.0 && host.random() > 0.2 {
        return None;
    }
    if guardian_pain_frame_blocked(frame) {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + GUARDIAN_PAIN_WINDOW;
    }
    let (ducked, combat_point) = {
        let m = director.get(actor)?;
        (m.ducked, m.combat_point)
    };
    // `spinSound(false)` is a host loop-stop with no seam; the host must
    // stop `GUARDIAN_SPIN_LOOP` when pain moves (see `execute_guardian_spin`).
    if !guardian_reacts(ducked, combat_point, host.skill(), chainfist) {
        return None;
    }
    director.set_move(actor, "guardian_move_pain1");
    Some("guardian_move_pain1")
}

/// Executable guardian `die` (unconditional death move, no gib branch).
/// `spinSound(false)` is host loop-stop (see `execute_guardian_spin`).
pub fn execute_guardian_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, guardian_die_move());
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(guardian_die_move())
}

/// Executable guardian `guardian_atk1` (frame callback).
pub fn execute_guardian_atk1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let now = host.now();
    let stamp = guardian_atk1_timestamp(now, host.random());
    if let Some(m) = director.get_mut(actor) {
        m.timestamp = stamp;
    }
    director.set_move(actor, "guardian_move_atk1_spin");
    Some("guardian_move_atk1_spin")
}

// ---------------------------------------------------------------------------
// Live additions: rereleaseGunnerDefinition jump/grenade/dodge + guardian /
// shambler orchestration. Fire/beam/gib world effects stay host-bound behind
// the plan structs below; every decision, move, timer and sound is applied
// here through the director/host seam, mirroring the TS source exactly.
// ---------------------------------------------------------------------------

/// Decided grenade shot (`GunnerGrenade`): flash/spread/pitch/right/up plus
/// the fixed `fireGrenade` spec. Muzzle projection, aim help and the actual
/// spawn stay host-bound (`projectFlash`/`calculatePitchToFire` need traces).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunnerGrenadePlan {
    pub flash: i32,
    pub spread: f64,
    pub pitch: f64,
    pub right: f64,
    pub up: f64,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub gravity: f64,
}
/// Decided chaingun shot (`GunnerFire`): flash plus fixed `fireBullet` spec.
/// Predicted direction stays host-bound (`predictedDirection` needs traces).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunnerChainPlan {
    pub flash: i32,
    pub damage: f64,
    pub spread: f64,
    pub speed: f64,
    pub range: f64,
    pub kick: f64,
}

/// Executable gunner `sight` / `search` sounds.
pub fn execute_gunner_sight(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GUNNER_SIGHT_SOUND);
}
/// Executable gunner `search` sound.
pub fn execute_gunner_search(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GUNNER_SEARCH_SOUND);
}
/// Executable gunner `gunner_stand` (base callback via the spread).
pub fn execute_gunner_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "gunner_move_stand");
    Some("gunner_move_stand")
}
/// Executable gunner `gunner_idlesound` (base callback via the spread).
pub fn execute_gunner_idlesound(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GUNNER_IDLE_SOUND);
}
/// Executable gunner `gunner_opengun` (base callback via the spread).
pub fn execute_gunner_opengun(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GUNNER_OPENGUN_SOUND);
}
/// Executable gunner `gunner_fire_chain` (base callback via the spread).
pub fn execute_gunner_fire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "gunner_move_fire_chain");
    Some("gunner_move_fire_chain")
}
/// Executable gunner `gunner_fidget` (frame callback).
pub fn execute_gunner_fidget(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand, has_enemy) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.enemy.is_some())
    };
    if gunner_fidget(stand, has_enemy, host.random()) {
        director.set_move(actor, "gunner_move_fidget");
        return Some("gunner_move_fidget");
    }
    None
}
/// Executable gunner `gunner_shrink` bounds max-z (host applies the hull).
pub fn execute_gunner_shrink(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> f64 {
    GUNNER_SHRINK_MAX_Z
}
/// Executable gunner `gunner_runandshoot` (frame callback).
pub fn execute_gunner_runandshoot(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "gunner_move_runandshoot");
    Some("gunner_move_runandshoot")
}
/// Executable gunner `gunner_blind_check`: steer ideal yaw at blind target.
pub fn execute_gunner_blind_check(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (manual, blind, origin) = match director.get(actor) {
        Some(m) => (m.manual_steering, m.blind_target, host.origin(actor)),
        None => return,
    };
    if !manual {
        return;
    }
    let dx = blind[0] - origin[0];
    let dy = blind[1] - origin[1];
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let yaw = dy.atan2(dx).to_degrees();
    let yaw = if yaw < 0.0 { yaw + 360.0 } else { yaw };
    if let Some(m) = director.get_mut(actor) {
        m.ideal_yaw = yaw;
    }
}
/// Executable gunner `GunnerGrenade` (frame callback): decides flash/spread/
/// pitch/right/up and returns the host remainder behind a plan.
/// Host remainder: `projectFlash`, `calculatePitchToFire` traces, muzzleflash
/// emit, `fireGrenade` spawn (no seam; never faked).
pub fn execute_gunner_grenade(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GunnerGrenadePlan> {
    let (frame, manual, blind, has_enemy) = {
        let m = director.get(actor)?;
        (
            m.frame,
            m.manual_steering,
            m.blind_target,
            m.enemy.is_some(),
        )
    };
    if !has_enemy {
        return None;
    }
    use crate::q2_rerelease_frames::GUNNER_FRAME_MAP;
    let f = |n: &str| frame_of(GUNNER_FRAME_MAP, n);
    let (spread, mut id) = gunner_grenade_spread(frame);
    let banded = frame == f("attak105")
        || frame == f("attak309")
        || frame == f("attak108")
        || frame == f("attak312")
        || frame == f("attak111")
        || frame == f("attak315");
    if !banded {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
    }
    if f("attak301") <= frame && frame <= f("attak324") {
        id = gunner_grenade2_flash(id);
    }
    // TS: `blind && !visible ? blindFireTarget : enemy.origin`, and a
    // blind+invisible zero target is a no-op. Visibility stays host-bound
    // behind the trace proxy.
    let visible_now = trace_clear(director, actor, &*host, 0x46004003);
    let target = if manual && !visible_now {
        blind
    } else {
        {
            let e = director.get(actor).and_then(|m| m.enemy)?;
            host.origin(e)
        }
    };
    if manual && !visible_now && target == [0.0, 0.0, 0.0] {
        return None;
    }
    let origin = host.origin(actor);
    let dx = target[0] - origin[0];
    let dy = target[1] - origin[1];
    let dz = target[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let lifted = gunner_grenade_aim_lift(distance, dz);
    let len = if distance == 0.0 { 1.0 } else { distance };
    let pitch = gunner_grenade_pitch(lifted / len);
    let right = (host.random() * 2.0 - 1.0) * 10.0;
    // `up` keys on the pitch solve (`calculatePitchToFire` null), which
    // is host-bound; a blocked sight line is the documented proxy.
    let predicted_null = !trace_clear(director, actor, &*host, 0x46004003);
    let up = gunner_grenade_up(predicted_null, host.random());
    Some(GunnerGrenadePlan {
        flash: id,
        spread,
        pitch,
        right,
        up,
        damage: GUNNER_GRENADE_DAMAGE,
        speed: GUNNER_GRENADE_SPEED,
        radius: GUNNER_GRENADE_RADIUS,
        radius_damage: GUNNER_GRENADE_RADIUS_DAMAGE,
        gravity: 800.0,
    })
}
/// Executable gunner `GunnerFire` (frame callback): flash + fixed spec.
/// Predicted direction stays host-bound (`predictedDirection` needs traces).
pub fn execute_gunner_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<GunnerChainPlan> {
    // TS: `enemyBody(context) === null` is an early-out (no enemy, no shot).
    director.get(actor).and_then(|m| m.enemy)?;
    let frame = director.get(actor)?.frame;
    let flash = gunner_chain_flash(frame);
    Some(GunnerChainPlan {
        flash,
        damage: GUNNER_CHAIN_DAMAGE,
        spread: GUNNER_CHAIN_SPREAD,
        speed: GUNNER_CHAIN_SPEED,
        range: GUNNER_CHAIN_RANGE,
        kick: 0.0,
    })
}
/// Executable gunner `gunner_jump_now` / `gunner_jump2_now`: velocity delta.
/// Forward is approximated from body yaw (`angleVectorsRule` forward);
/// the host must apply it through `add_velocity` (no fake hull write).
pub fn execute_gunner_jump(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    up: bool,
    host: &mut dyn Q2MonsterHost,
) -> [f64; 3] {
    let (fwd, upv) = gunner_jump(up);
    let yaw = host.body_yaw(actor).to_radians();
    let delta = [yaw.cos() * fwd, yaw.sin() * fwd, upv];
    host.add_velocity(actor, delta);
    delta
}
/// Executable gunner `gunner_jump_wait_land` (frame callback).
/// `monsterJumpFinished` also clamps a slow forward speed to 150
/// (rerelease); the absolute velocity write is applied as an
/// `add_velocity` delta over the current velocity.
pub fn execute_gunner_jump_wait_land(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (frame, jump_time, now) = match director.get(actor) {
        Some(m) => (m.frame, m.jump_time, host.now()),
        None => return,
    };
    if host.edition_rerelease() {
        let vel = host.velocity(actor);
        let yaw = host.body_yaw(actor).to_radians();
        // TS keys on the element-wise product length with the forward
        // vector (pitch stays host-bound; yaw-only here).
        let fwd = [yaw.cos(), yaw.sin()];
        let fwd_len = ((vel[0] * fwd[0]).powi(2) + (vel[1] * fwd[1]).powi(2)).sqrt();
        if fwd_len < 150.0 {
            let desired_z = vel[2];
            host.add_velocity(
                actor,
                [
                    fwd[0] * 150.0 - vel[0],
                    fwd[1] * 150.0 - vel[1],
                    desired_z - vel[2],
                ],
            );
        }
    }
    let grounded = host.is_grounded(actor);
    // `monsterJumpFinished`: jump clock expired (rerelease).
    let finished = jump_time < now;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = gunner_jump_wait_frame(frame, grounded, finished);
    }
}
/// Executable gunner `gunner_dead` (corpse): host remainder (toss/cancel/
/// schedule have no seam). Returns the corpse bounds for the host to apply.
pub const GUNNER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
/// Executable gunner `duck`: dodge handler; optional grenade shot plan.
/// When `duck` the director moves to `gunner_move_duck`; when shooting the
/// duck is cleared (matches TS `setDuck(false)`).
pub fn execute_gunner_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GunnerGrenadePlan> {
    let move_name = director.get(actor)?.current_move.name.clone();
    let jumping = gunner_jumping(&move_name);
    let shooting = gunner_shooting(&move_name);
    let (duck, fire) = gunner_duck(jumping, shooting, &move_name, host.random());
    if !duck {
        if shooting {
            director.set_duck(actor, false);
        }
        return None;
    }
    let plan = if fire {
        execute_gunner_grenade(director, actor, host)
    } else {
        None
    };
    director.set_move(actor, "gunner_move_duck");
    plan
}
/// Executable gunner `gunner_duck_down` (base callback via the spread):
/// skill-gated grenade shot, then duck with a 1s pause.
pub fn execute_gunner_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GunnerGrenadePlan> {
    let ducked = director.get(actor)?.ducked;
    let fire = gunner_duck_down(ducked, host.skill(), host.random())?;
    let plan = if fire {
        execute_gunner_grenade(director, actor, host)
    } else {
        None
    };
    director.set_duck(actor, true);
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.pause_time = now + 1.0;
    }
    plan
}
/// Executable gunner `gunner_duck_hold` (base callback via the spread).
pub fn execute_gunner_duck_hold(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (pause_time, now) = match director.get(actor) {
        Some(m) => (m.pause_time, host.now()),
        None => return,
    };
    if let Some(m) = director.get_mut(actor) {
        m.hold_frame = now < pause_time;
    }
}
/// Executable gunner `gunner_duck_up` (base callback via the spread).
pub fn execute_gunner_duck_up(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) {
    director.set_duck(actor, false);
}
/// Executable gunner `sidestep`: dodge handler.
pub fn execute_gunner_sidestep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> bool {
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    if !gunner_sidestep(false, false, &move_name) {
        return false;
    }
    if move_name != "gunner_move_run" {
        director.set_move(actor, "gunner_move_run");
    }
    true
}
/// Executable gunner `blocked`: platform/jump gate. Trace outcomes
/// (`blockedCheckPlatform`/`blockedCheckJump`) stay host-bound; the host
/// passes `platform_hit` and the jump result, the director applies the move.
pub fn execute_gunner_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    platform_hit: bool,
    jump_result: &str,
) -> bool {
    if platform_hit {
        return true;
    }
    if jump_result == "none" {
        return false;
    }
    if jump_result != "turn" {
        let has_enemy = director.get(actor).and_then(|m| m.enemy).is_some();
        if has_enemy {
            director.finish_dodge(actor);
            if let Some(mv) = gunner_blocked_move(jump_result) {
                director.set_move(actor, mv);
            }
        }
    }
    true
}

/// Decided guardian blaster shot (`guardian_fire_blaster`).
/// Enemy-eye aim, `fireBlaster` spawn and muzzleflash stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianBlasterPlan {
    pub flash: i32,
    pub damage: f64,
    pub speed: f64,
    pub effects: f64,
    pub redirect: bool,
}
/// Decided guardian kick (`guardian_kick`): melee miss stamps `meleeTime`.
/// The `fireHit` trace/damage stays host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianKickPlan {
    pub offset: [f64; 3],
    pub damage: f64,
    pub kick: f64,
}
/// Decided guardian laser (`guardian_laser_fire` / `guardian_fire_update`).
/// Beam create/schedule/trace/damage stay host-bound; the host must update
/// the beam think at 0.2s and free it via `beam_think`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianLaserPlan {
    pub damage: f64,
    pub offset: [f64; 3],
    pub secondary: bool,
}
/// Guardian spin-loop sound seam (`spinSound` loop start/stop).
/// The host `emit({ kind: "sound", loop })` has no trait seam; this plan
/// tells the host to start/stop `GUARDIAN_SPIN_LOOP`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianSpinPlan {
    pub playing: bool,
    pub path: &'static str,
}
/// Guardian gib/explosion remainder (`guardian_dead` / `BossExplode`).
/// Host spawns 3x explosion1-big effects, 2x sm_meat, 4x sm_metal,
/// 12x guardian gib1-6 + gib7 and the `boss_exploder` think chain;
/// the director only records the gibbed flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianDeadPlan {
    pub explosions: i32,
    pub meat: i32,
    pub metal: i32,
    pub guarded: i32,
}

/// Executable guardian `guardian_footstep` (sound only).
pub fn execute_guardian_footstep(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GUARDIAN_FOOTSTEP_SOUND);
}
/// Executable guardian `guardian_atk1_charge`: spin start + charge sound.
/// Loop start has no seam; returned as a plan for the host to emit.
pub fn execute_guardian_atk1_charge(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> GuardianSpinPlan {
    host.emit_sound(actor, GUARDIAN_SPIN_CHARGE);
    GuardianSpinPlan {
        playing: true,
        path: GUARDIAN_SPIN_LOOP,
    }
}
/// Executable guardian `guardian_atk1_finish`: spin stop + `atk1_out`.
pub fn execute_guardian_atk1_finish(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> GuardianSpinPlan {
    director.set_move(actor, "guardian_atk1_out");
    GuardianSpinPlan {
        playing: false,
        path: GUARDIAN_SPIN_LOOP,
    }
}
/// Executable guardian `guardian_atk2` / `guardian_atk2_out` (move callbacks).
pub fn execute_guardian_atk2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "guardian_move_atk2_fire");
    Some("guardian_move_atk2_fire")
}
/// Executable guardian `guardian_atk2_out`.
pub fn execute_guardian_atk2_out(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "guardian_move_atk2_out");
    Some("guardian_move_atk2_out")
}
/// Executable guardian `guardian_fire_blaster` (frame callback).
/// Host remainder: enemy-eye jitter, `fireBlaster` spawn, muzzleflash.
/// Director remainder: `nextFrame = atk1_spin5` on the spin-loop reset.
pub fn execute_guardian_fire_blaster(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GuardianBlasterPlan> {
    let (frame, timestamp) = {
        let m = director.get(actor)?;
        (m.frame, m.timestamp)
    };
    let now = host.now();
    // TS returns early when there is no enemy eye.
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    let alive = host.health(enemy) > 0.0;
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let redirect = guardian_blaster_redirect(frame, timestamp, now, alive, visible);
    if redirect {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = frame_of(GUARDIAN_FRAME_MAP, "atk1_spin5");
        }
    }
    let (damage, speed, _effects) = GUARDIAN_BLASTER_SHOT;
    Some(GuardianBlasterPlan {
        flash: GUARDIAN_BLASTER_FLASH,
        damage,
        speed,
        effects: if frame % 4 == 0 { 64.0 } else { 0.0 },
        redirect,
    })
}
/// Executable guardian `guardian_laser_fire` (frame callback).
/// Host remainder: `fireMonsterBeam` create + `updateMonsterBeam` trace.
pub fn execute_guardian_laser_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> GuardianLaserPlan {
    host.emit_sound(actor, GUARDIAN_LASER_SOUND);
    let frame = director.get(actor).map(|m| m.frame).unwrap_or(0);
    GuardianLaserPlan {
        damage: GUARDIAN_LASER_DAMAGE,
        offset: guardian_laser_offset(frame),
        secondary: frame & 1 != 0,
    }
}
/// Executable guardian `guardian_kick` (frame callback).
/// `canDamage`/`fireHit` stay host-bound; the miss stamps `meleeTime`.
pub fn execute_guardian_kick(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    hit: bool,
) -> GuardianKickPlan {
    if !hit {
        let now = host.now();
        if let Some(m) = director.get_mut(actor) {
            m.melee_time = guardian_kick_stamp(now);
        }
    }
    let (damage, kick) = GUARDIAN_KICK_SHOT;
    GuardianKickPlan {
        offset: [80.0, 0.0, -80.0],
        damage,
        kick,
    }
}
/// Executable guardian `guardian_dead` (death end callback).
/// The `q2:explosion1-big` effects stay host-bound (no emit seam);
/// gib models stay host-bound (counts/options only, like berserk).
pub fn execute_guardian_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> GuardianDeadPlan {
    // 2x sm_meat + 4x sm_metal + 12x guardian gib1-6 + gib7, all at
    // the TS `throwGib` damage/scale 125 (models host-bound).
    let origin = host.origin(actor);
    let (bmin, bmax) = host.bounds(actor);
    let vel = host.velocity(actor);
    let rerelease = host.edition_rerelease();
    let def = GibOptions::default();
    let metal = GibOptions {
        metallic: true,
        ..def
    };
    let head = GibOptions {
        metallic: true,
        head: true,
        ..def
    };
    for i in 0..19 {
        let options = if i < 2 {
            def
        } else if i < 18 {
            metal
        } else {
            head
        };
        if let Ok(p) = gib_spawn_plan(
            origin,
            bmin,
            bmax,
            vel,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            GUARDIAN_GIB_DAMAGE,
            options,
            rerelease,
            [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
            host.random(),
            [host.random(), host.random(), host.random()],
            host.random(),
        ) {
            host.spawn_gib(&p);
        }
    }
    if let Some(m) = director.get_mut(actor) {
        m.gibbed = true;
    }
    GuardianDeadPlan {
        explosions: 3,
        meat: 2,
        metal: 4,
        guarded: 13,
    }
}
/// Executable guardian `guardian_fire_update` beam think.
/// Host remainder: beam origin/move, movedir normalize, `updateMonsterBeam`
/// trace and beam emit (no seam; never faked).
pub fn execute_guardian_fire_update(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<[f64; 3]> {
    director.get(actor).and_then(|m| m.enemy)?;
    let frame = director.get(actor)?.frame;
    let _ = trace_clear(director, actor, &*host, 0x46004003);
    Some(guardian_laser_offset(frame))
}
/// Executable guardian spin loop plan (`spinSound`).
pub fn execute_guardian_spin(_director: &mut Q2MonsterDirector, playing: bool) -> GuardianSpinPlan {
    GuardianSpinPlan {
        playing,
        path: GUARDIAN_SPIN_LOOP,
    }
}

/// Decided shambler claw (`sham_smash10` / `ShamClaw`).
/// `runAi(charge)` and the `fireHit` trace stay host-bound; the host must
/// apply the charge step and the hit check before the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShamblerClawPlan {
    pub smash: bool,
    pub charge: f64,
    pub offset: [f64; 3],
    pub damage: f64,
    pub kick: f64,
}
/// Decided shambler cast bolt (`ShamblerCastLightning`).
/// The trace, bolt create/schedule and `fireBullet` stay host-bound;
/// the plan carries the offset scan result plus the bullet spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShamblerCastPlan {
    pub offset: [f64; 3],
    pub life: f64,
    pub damage: f64,
    pub spread: f64,
    pub kick: f64,
}
/// Decided shambler lightning frame (`shambler_lightning_update`).
/// Beam create/move/emit stay host-bound; `clear` means the frame window
/// ended and the host must hide/remove the beam (`clearBeam`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShamblerLightningPlan {
    pub clear: bool,
    pub left: Option<[f64; 3]>,
    pub right: Option<[f64; 3]>,
}

/// Executable shambler `sight` / `idle` sounds.
pub fn execute_shambler_sight(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, SHAMBLER_SIGHT_SOUND);
}
/// Executable shambler `idle` sound.
pub fn execute_shambler_idle(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, SHAMBLER_IDLE_SOUND);
}
/// Executable shambler `attack` (ranged lightning move).
pub fn execute_shambler_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, shambler_ranged_move());
    Some(shambler_ranged_move())
}
/// Executable shambler `shambler_maybe_idle` (frame callback).
pub fn execute_shambler_maybe_idle(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    if shambler_maybe_idle(host.random()) {
        host.emit_sound(actor, SHAMBLER_IDLE_SOUND);
    }
}
/// Executable shambler `shambler_windup`: sound + beam-create remainder.
/// Host must create `shambler_lightning` (model/renderflags/owner) and run
/// the first `lightningUpdate` (beam move + emit stay host-bound).
pub fn execute_shambler_windup(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> ShamblerLightningPlan {
    host.emit_sound(actor, SHAMBLER_WINDUP_SOUND);
    // First lightning frame applies immediately in TS; approximate with
    // the first hand pair (host does the projection).
    ShamblerLightningPlan {
        clear: false,
        left: Some(SHAMBLER_LEFT_HAND[0]),
        right: Some(SHAMBLER_RIGHT_HAND[0]),
    }
}
/// Executable shambler `shambler_lightning_update` (frame callback).
/// Hand projection (`projectFlash`) and beam writes stay host-bound.
pub fn execute_shambler_lightning_update(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> ShamblerLightningPlan {
    let frame = match director.get(actor) {
        Some(m) => m.frame,
        None => {
            return ShamblerLightningPlan {
                clear: true,
                left: None,
                right: None,
            }
        }
    };
    let idx = frame - frame_of(SHAMBLER_FRAME_MAP, "magic01");
    // TS: a negative index hits `leftHand[negative] === undefined`, a no-op
    // (only `frame >= leftHand.length` clears the beam).
    if idx < 0 {
        return ShamblerLightningPlan {
            clear: false,
            left: None,
            right: None,
        };
    }
    if (idx as usize) >= SHAMBLER_LEFT_HAND.len() {
        return ShamblerLightningPlan {
            clear: true,
            left: None,
            right: None,
        };
    }
    ShamblerLightningPlan {
        clear: false,
        left: Some(SHAMBLER_LEFT_HAND[idx as usize]),
        right: Some(SHAMBLER_RIGHT_HAND[idx as usize]),
    }
}
/// Executable shambler `ShamblerSaveLoc`: stamps enemy eye, skips to
/// `magic09`, plays boom and updates the lightning frame. The
/// `entity.pos1 = eye` write has no seam; the host remainder owns it.
pub fn execute_shambler_save_loc(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<ShamblerLightningPlan> {
    director.get(actor).and_then(|m| m.enemy)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame_of(SHAMBLER_FRAME_MAP, "magic09");
    }
    host.emit_sound(actor, SHAMBLER_SAVE_SOUND);
    Some(execute_shambler_lightning_update(director, actor, host))
}
/// Executable shambler `ShamblerCastLightning`: offset scan + bolt plan.
/// Host remainder: muzzle projection, the 8192-unit trace, bolt
/// create/schedule/emit, predicted direction and `fireBullet` spawn.
pub fn execute_shambler_cast_lightning(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<ShamblerCastPlan> {
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    // Offset scan: first candidate (`z = 48 - i*4`) with a clear shot
    // wins; with none clear the cast falls back to `z = 48`.
    let origin = host.origin(actor);
    let target = host.origin(enemy);
    let mut clear_index: Option<usize> = None;
    for i in 0..8 {
        let from = [origin[0], origin[1], origin[2] + 48.0 - (i as f64) * 4.0];
        if host.trace_visible(from, target, actor, 0x46004003).fraction >= 0.5 {
            clear_index = Some(i);
            break;
        }
    }
    let offset = shambler_cast_offset(clear_index);
    Some(ShamblerCastPlan {
        offset,
        life: SHAMBLER_BOLT_LIFETIME,
        damage: shambler_cast_damage(host.random()),
        spread: SHAMBLER_CAST_SPREAD,
        kick: SHAMBLER_CAST_KICK,
    })
}
/// Executable shambler `shambler_melee1` / `shambler_melee2` sounds.
pub fn execute_shambler_melee1(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, SHAMBLER_MELEE1_SOUND);
}
/// Executable shambler `shambler_melee2` sound.
pub fn execute_shambler_melee2(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, SHAMBLER_MELEE2_SOUND);
}
/// Executable shambler claw (`sham_smash10` / `ShamClaw`).
/// `runAi(charge)` + `canDamage` + `fireHit` stay host-bound; the host
/// reports `hit` so the smack sound decision is exact.
pub fn execute_shambler_claw(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    smash: bool,
    hit: bool,
) -> Option<ShamblerClawPlan> {
    director.get(actor).and_then(|m| m.enemy)?;
    if hit {
        host.emit_sound(actor, SHAMBLER_SMACK_SOUND);
    }
    let (bmin, _) = host.bounds(actor);
    Some(ShamblerClawPlan {
        smash,
        charge: shambler_claw_charge(smash),
        offset: shambler_claw_offset(bmin[0]),
        damage: shambler_claw_damage(smash, host.random()),
        kick: shambler_claw_kick(smash),
    })
}
/// Executable shambler `sham_swingl9` / `sham_swingr9`: charge + chain.
pub fn execute_shambler_swing(
    director: &mut Q2MonsterDirector,
    actor: u32,
    from_left: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    // Charge steps (`runAi`) stay host-bound; only the chain move is
    // decided here (host applies the slide step separately).
    let distance = distance_to_enemy(director, actor, &*host)?;
    if shambler_swing_chain(distance, host.random()) {
        let mv = shambler_swing_followup(from_left);
        director.set_move(actor, mv);
        return Some(mv);
    }
    None
}
/// Executable shambler `shambler_shrink` bounds max-z (host applies hull).
/// The TS also ORs `serverFlags |= 2`; `Q2MonsterHost` exposes only the
/// `server_flags()` read and no flag setter, so the host must OR bit 2
/// when applying the hull change (no seam; never faked).
pub fn execute_shambler_shrink(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> f64 {
    SHAMBLER_SHRINK_MAX_Z
}
/// Executable shambler `shambler_dead`: corpse bounds (host applies hull).
/// `corpse` toss/cancel/schedule stay host-bound.
pub fn execute_shambler_dead(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> ([f64; 3], [f64; 3]) {
    SHAMBLER_DEAD_BOUNDS
}
/// Executable shambler `clearBeam` (die/end cleanup): host remainder.
/// The host must hide (`visible: false`) and remove `beam`/`beam2`
/// (no beam seam; never faked). The plan records the beam width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShamblerClearBeamPlan {
    pub width: f64,
}
/// `clearBeam` plan (see above); the director has no beam state to mutate.
pub fn execute_shambler_clear_beam() -> ShamblerClearBeamPlan {
    ShamblerClearBeamPlan {
        width: SHAMBLER_BEAM_WIDTH,
    }
}
/// Executable shambler `shambler_bolt_free` think: host hides/removes the
/// bolt (no seam). Returns the hide width for the host emit.
pub fn execute_shambler_free_bolt() -> f64 {
    SHAMBLER_BEAM_WIDTH
}
