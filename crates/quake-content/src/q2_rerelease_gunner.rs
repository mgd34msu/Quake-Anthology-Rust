// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease gunner/shambler/guardian kernels. Pure core of
//! `src/content/q2/rerelease/monsters/gunner.ts`, `shambler.ts`, and
//! `guardian.ts`. AI wiring, trace, and weapons stay host-bound.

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

use crate::q2_monster_director::{AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::GUARDIAN_FRAME_MAP;
use crate::q2_rerelease_frames::SHAMBLER_FRAME_MAP;

/// Rerelease gunner named callbacks.
pub const GUNNER_THINK: &[&str] = &[
    "gunner_run",
    "gunner_dead",
    "GunnerGrenade",
    "gunner_fidget",
    "gunner_shrink",
    "gunner_runandshoot",
    "gunner_blind_check",
    "GunnerFire",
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
/// Rerelease gunner `fidget`: only off stand ground and rare roll.
pub fn gunner_fidget(stand_ground: bool, random: f64) -> bool {
    !stand_ground && random <= 0.05
}
/// Rerelease gunner jump impulse (up flag).
pub fn gunner_jump(up: bool) -> (f64, f64) {
    if up {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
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

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_gunner", "gunner_run", GUNNER_INITIAL_MOVE),
        ("monster_shambler", "shambler_run", SHAMBLER_INITIAL_MOVE),
        (
            "monster_guardian",
            "guardian_run",
            GUARDIAN_INITIAL_MOVE,
        ),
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

/// Executable gunner `run`.
pub fn execute_gunner_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = gunner_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gunner `attack` (blind or non-blind).
pub fn execute_gunner_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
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
        let grenade_ready = trace_clear(director, actor, &*host, 0x46004003);
        let mv = gunner_blind_attack(
            blind_delay,
            choice,
            blind_target == [0.0, 0.0, 0.0],
            grenade_ready,
            host.random() < 0.5,
        )?;
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
            m.attack_finished = gunner_blind_stamp(now, host.random());
            m.timestamp = gunner_grenade_stamp(now, host.random());
        }
        director.set_move(actor, mv);
        return Some(mv);
    }
    let clear_chain = trace_clear(director, actor, &*host, 0x46004003);
    let grenade_ready = trace_clear(director, actor, &*host, 0x46004003);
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
pub fn execute_gunner_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now, move_name) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.current_move.name.clone(),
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
    let mv = gunner_pain(damage);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gunner `die`: gib or death move.
pub fn execute_gunner_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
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
    if now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + SHAMBLER_PAIN_WINDOW;
    }
    director.set_move(actor, "shambler_move_pain");
    Some("shambler_move_pain")
}

/// Executable shambler `die`: gib or death move.
pub fn execute_shambler_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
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
    director.set_move(actor, "guardian_move_pain1");
    Some("guardian_move_pain1")
}

/// Executable guardian `die` (unconditional death move, no gib branch).
pub fn execute_guardian_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, guardian_die_move());
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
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

#[cfg(test)]
mod gunner_tests {
    use super::*;

    #[test]
    fn gunner() {
        assert_eq!(GUNNER_HEALTH, 175.0);
        assert_eq!(GUNNER_GIB, -70.0);
        assert_eq!(GUNNER_MASS, 200.0);
        assert_eq!(GUNNER_SCALE, 1.15);
        assert_eq!(GUNNER_MODEL, "models/monsters/gunner/tris.md2");
        assert_eq!(GUNNER_CLASSNAME, "monster_gunner");
        assert_eq!(GUNNER_INITIAL_MOVE, "gunner_move_stand");
        assert_eq!(GUNNER_GRENADE_RANGE, 512.0);
        assert_eq!(GUNNER_GRENADE_Z, 64.0);
        assert_eq!(gunner_pain(5.0), "gunner_move_pain3");
        assert_eq!(gunner_pain(20.0), "gunner_move_pain2");
        assert_eq!(gunner_pain(50.0), "gunner_move_pain1");
        assert_eq!(GUNNER_GRENADE_CHANCE, 0.5);
        assert_eq!(GUNNER_FIDGET, 0.05);
        assert_eq!(SHAMBLER_HEALTH, 600.0);
        assert_eq!(SHAMBLER_GIB, -60.0);
        assert_eq!(SHAMBLER_SWING, 80.0);
        assert_eq!(SHAMBLER_SWING_CHANCE, 0.5);
        assert!(shambler_pain_ok(false, 40.0, 0.9));
        assert!(shambler_pain_ok(false, 20.0, 0.1));
        assert!(!shambler_pain_ok(false, 20.0, 0.9));
        assert!(shambler_pain_ok(true, 20.0, 0.9));
    }

    #[test]
    fn guardian() {
        assert_eq!(GUARDIAN_HEALTH, 2500.0);
        assert_eq!(GUARDIAN_GIB, -200.0);
        assert_eq!(GUARDIAN_MASS, 850.0);
        assert_eq!(GUARDIAN_SCALE, 1.0);
        assert_eq!(GUARDIAN_MODEL, "models/monsters/guardian/tris.md2");
        assert_eq!(GUARDIAN_CLASSNAME, "monster_guardian");
        assert_eq!(GUARDIAN_INITIAL_MOVE, "guardian_move_stand");
        assert!(guardian_pain_ok(false, 100.0, 0.9));
        assert!(guardian_pain_ok(false, 50.0, 0.1));
        assert!(!guardian_pain_ok(false, 50.0, 0.9));
        assert!(!guardian_pain_ok(false, 5.0, 0.0));
        assert!(guardian_pain_ok(true, 5.0, 0.9));
    }
}
