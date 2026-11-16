// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease tank kernels. Pure core of
//! `src/content/q2/rerelease/monsters/tank.ts` over the base tank definition.
//! AI wiring, trace, and weapons stay host-bound.

/// Base tank species stats.
pub const TANK_HEALTH: f64 = 750.0;
pub const TANK_GIB: f64 = -200.0;
pub const TANK_MASS: f64 = 500.0;
pub const TANK_SCALE: f64 = 1.0;
pub const TANK_MODEL: &str = "models/monsters/tank/tris.md2";
pub const TANK_CLASSNAME: &str = "monster_tank";
pub const TANK_KIND: &str = "tank";
/// Tank commander override.
pub const COMMANDER_HEALTH: f64 = 1000.0;
pub const COMMANDER_GIB: f64 = -225.0;
pub const COMMANDER_CLASSNAME: &str = "monster_tank_commander";
/// Tank commander mass under spawnflags bit 8.
pub const COMMANDER_MASS: f64 = 750.0;
/// Blind fire delay tiers: <1 sure, <7.5 0.4, else 0.1.
pub fn blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}
/// Blind aim side offsets (0, -20, 20) and trace mask.
pub const BLIND_SIDES: [f64; 3] = [0.0, -20.0, 20.0];
pub const BLIND_MASK: i32 = 0x46004003;
/// Blind aim clear fraction (0.5).
pub const BLIND_FRACTION: f64 = 0.5;
/// Attack ranges: close chain 250, chain tiers 125.
pub const CHAIN_RANGE: f64 = 250.0;
pub const CHAIN_CLOSE: f64 = 125.0;
/// Machinegun damage per bullet (fireBullet args 20/4/300/500/0).
pub const MG_DAMAGE: f64 = 20.0;
pub const MG_SPREAD: f64 = 4.0;
pub const MG_SPEED: f64 = 300.0;
pub const MG_RANGE: f64 = 500.0;
/// Machinegun sweep: 8 degrees per frame.
pub const MG_SWEEP: f64 = 8.0;
/// Pain thresholds: <=10 ignored (non-chainfist), <=30 pain1, <=60 pain2, else pain3.
pub const PAIN_SMALL: f64 = 10.0;
pub const PAIN_MID: f64 = 30.0;
pub const PAIN_LARGE: f64 = 60.0;
/// Pain kind: 0 ignore, 1 pain1, 2 pain2, 3 pain3.
pub fn pain_kind(chainfist: bool, damage: f64, in_window: bool) -> i32 {
    if (!chainfist && damage <= PAIN_SMALL) || in_window {
        0
    } else if damage <= PAIN_MID {
        1
    } else if damage <= PAIN_LARGE {
        2
    } else {
        3
    }
}
/// Tank stand figure: think 0.1s, scale default 1.5, bounds +/-32/64.
pub const STAND_THINK: f64 = 0.1;
pub const STAND_SCALE: f64 = 1.5;
pub const STAND_BOUNDS_XY: f64 = 32.0;
pub const STAND_BOUNDS_Z_LOW: f64 = -16.0;
pub const STAND_BOUNDS_Z_HIGH: f64 = 64.0;

// ---------------------------------------------------------------------------
// Live execution layer: think/attack/pain/die state machines over the
// director host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `tank.ts` (incl. commander + `tank_stand` module). Pure `dispatch_*`
// kernels are callable without a host; `execute_*` functions draw host
// randomness/reads, consult them, then apply the result through the
// director/host seam. World trace, `fire*` weapon calls, muzzleflash
// projection and gib spawning stay host-bound.
// ---------------------------------------------------------------------------

use crate::q2_monster_director::{AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::TANK_FRAME_MAP;

/// Tank named callbacks (base callbacks + rerelease overrides + stand module).
pub const TANK_THINK: &[&str] = &[
    "tank_blind_check",
    "tank_dead",
    "tank_shrink",
    "tank_reattack_blaster",
    "tank_refire_rocket",
    "TankBlaster",
    "TankRocket",
    "TankMachineGun",
    "rerelease.tank_stand.Think_TankStand",
];

/// Look up one named frame in the tank frame map.
fn tank_frame(name: &str) -> i32 {
    TANK_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Tank machinegun flash id (`4 + frame - attak406`).
pub fn tank_machinegun_flash(frame: i32) -> i32 {
    4 + frame - tank_frame("attak406")
}

/// Tank blaster flash id (1/2/3 by frame attak110/attak113).
pub fn tank_blaster_flash(frame: i32) -> i32 {
    if frame == tank_frame("attak110") {
        1
    } else if frame == tank_frame("attak113") {
        2
    } else {
        3
    }
}

/// Tank rocket flash id (23/24/25 by frame attak324/attak327).
pub fn tank_rocket_flash(frame: i32) -> i32 {
    if frame == tank_frame("attak324") {
        23
    } else if frame == tank_frame("attak327") {
        24
    } else {
        25
    }
}

/// Tank machinegun shot spec (fireBullet args 20/4/300/500/0).
pub const TANK_MG_SHOT: (f64, f64, f64, f64, f64) = (20.0, 4.0, 300.0, 500.0, 0.0);
/// Tank rocket shot spec.
pub const TANK_ROCKET_SHOT: (f64, f64, f64, f64) = (50.0, 650.0, 70.0, 50.0);
/// Tank blaster shot spec.
pub const TANK_BLASTER_SHOT: (f64, f64, f64) = (30.0, 800.0, 8.0);
/// Tank pain sound (commander count ticks vs base).
pub fn tank_pain_sound(commander: bool) -> &'static str {
    if commander {
        "tank/pain.wav"
    } else {
        "tank/tnkpain2.wav"
    }
}
/// Tank death sound / gib sound.
pub const TANK_DEATH_SOUND: &str = "tank/death.wav";
pub const TANK_GIB_SOUND: &str = "misc/udeath.wav";
/// Tank pain window (3s).
pub const TANK_PAIN_WINDOW: f64 = 3.0;
/// Tank rocket pain stamp (5s).
pub const TANK_ROCKET_PAIN_STAMP: f64 = 5.0;
/// Tank pain gate (chainfist-aware, pre frame-window check).
pub fn tank_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    if !chainfist && damage <= PAIN_SMALL {
        return false;
    }
    if !chainfist && damage <= PAIN_MID && random > 0.2 {
        return false;
    }
    true
}
/// Tank pain frame block (chain/rocket/blaster bands).
pub fn tank_pain_frame_blocked(frame: i32) -> bool {
    (frame >= tank_frame("attak301") && frame <= tank_frame("attak330"))
        || (frame >= tank_frame("attak101") && frame <= tank_frame("attak116"))
}
/// Tank `pain` move by damage band.
pub fn tank_pain(damage: f64) -> Option<&'static str> {
    match pain_kind(true, damage, false) {
        1 => Some("tank_move_pain1"),
        2 => Some("tank_move_pain2"),
        3 => Some("tank_move_pain3"),
        _ => None,
    }
}
/// Tank `run`.
pub fn tank_run(stand_ground: bool, current_move: &str) -> &'static str {
    crate::q2_base_monsters::tank_run_move(stand_ground, current_move)
}
/// Tank `brutal`: enemy is a player.
pub fn tank_brutal(has_enemy: bool, is_player: bool) -> bool {
    has_enemy && is_player
}
/// Tank counter-strike gate: target at or below zero health.
pub fn tank_strike(enemy_health: f64) -> bool {
    enemy_health <= 0.0
}
/// Tank non-blind `attack`: within-250 chain vs far chain/rocket/blast.
pub fn tank_attack(
    range: f64,
    choice: f64,
    machinegun: bool,
    rocket: bool,
    blaster: bool,
) -> Option<&'static str> {
    if range <= 250.0 {
        if machinegun && choice < if range <= CHAIN_CLOSE { 0.5 } else { 0.25 } {
            return Some("tank_move_attack_chain");
        }
    } else {
        if machinegun && choice < 0.33 {
            return Some("tank_move_attack_chain");
        }
        if rocket && choice < 0.66 {
            return Some("tank_move_attack_pre_rocket");
        }
    }
    if blaster {
        return Some("tank_move_attack_blast");
    }
    None
}
/// Tank blind `attack`: tiered chance, rocket/blaster pick on success.
pub fn tank_blind_attack(
    blind_delay: f64,
    choice: f64,
    target_empty: bool,
    clear_rocket: bool,
    clear_blaster: bool,
    random: f64,
) -> Option<&'static str> {
    let chance = blind_chance(blind_delay);
    if target_empty || choice > chance {
        return None;
    }
    if !clear_rocket && !clear_blaster {
        return None;
    }
    let use_rocket = if clear_rocket && clear_blaster {
        random < 0.5
    } else {
        clear_rocket
    };
    Some(if use_rocket {
        "tank_move_attack_fire_rocket"
    } else {
        "tank_move_attack_blast"
    })
}
/// Tank `die`: gib or already dead yields no move.
pub fn tank_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("tank_move_death")
    }
}
/// Tank `reattack_blaster` (no skill gate, manual-steer flush).
pub fn tank_reattack_blaster(
    manual_steering: bool,
    visible: bool,
    alive: bool,
    random: f64,
) -> &'static str {
    if manual_steering {
        return "tank_move_attack_post_blast";
    }
    if visible && alive && random <= 0.6 {
        "tank_move_reattack_blast"
    } else {
        "tank_move_attack_post_blast"
    }
}
/// Tank `refire_rocket` (no skill gate, manual-steer flush).
pub fn tank_refire_rocket(
    manual_steering: bool,
    visible: bool,
    alive: bool,
    random: f64,
) -> &'static str {
    if manual_steering {
        return "tank_move_attack_post_rocket";
    }
    if alive && visible && random <= 0.4 {
        "tank_move_attack_fire_rocket"
    } else {
        "tank_move_attack_post_rocket"
    }
}
/// Tank stand think: frame advance with show + 0.1s reschedule (pure law).
pub fn tank_stand_next_frame(frame: i32) -> i32 {
    if frame == tank_frame("stand30") {
        tank_frame("stand01")
    } else {
        frame + 1
    }
}
/// Tank stand reschedule delay (0.1s).
pub const TANK_STAND_THINK: f64 = 0.1;

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_tank", "tank_reattack_blaster", "tank_move_stand"),
        (
            "monster_tank_commander",
            "tank_reattack_blaster",
            "tank_move_stand",
        ),
    ]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

fn live_state(director: &Q2MonsterDirector, actor: u32) -> Option<(String, String, i32, i32)> {
    director
        .get(actor)
        .map(|m| (m.classname.clone(), m.kind.clone(), m.spawnflags, m.frame))
}

fn distance_and_delta(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<(f64, f64, u32)> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let origin = host.origin(actor);
    let e_origin = host.origin(enemy);
    let dx = e_origin[0] - origin[0];
    let dy = e_origin[1] - origin[1];
    let dz = e_origin[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    Some((distance, dz, enemy))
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

/// Executable tank `run`: plan move + brutal stamp.
pub fn execute_tank_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand_ground, current, has_enemy, enemy_is_player) = {
        let m = director.get(actor)?;
        let is_player = m.enemy.map(|e| host.is_player(e)).unwrap_or(false);
        (
            m.stand_ground,
            m.current_move.name.clone(),
            m.enemy.is_some(),
            is_player,
        )
    };
    if let Some(m) = director.get_mut(actor) {
        m.brutal = tank_brutal(has_enemy, enemy_is_player);
    }
    let mv = tank_run(stand_ground, &current);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable tank `attack`: strike, blind, or ranged routing.
pub fn execute_tank_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (_, _, _, _) = live_state(director, actor)?;
    let (range, _, enemy) = distance_and_delta(director, actor, &*host)?;
    if tank_strike(host.health(enemy)) {
        if let Some(m) = director.get_mut(actor) {
            m.brutal = false;
        }
        director.set_move(actor, "tank_move_attack_strike");
        return Some("tank_move_attack_strike");
    }
    let blind = director.get(actor)?.attack_state == AttackState::Blind;
    if blind {
        let (delay, target) = {
            let m = director.get(actor)?;
            (m.blind_delay, m.blind_target)
        };
        let choice = host.random();
        let bump = 5.2 + host.random() * 3.0;
        if let Some(m) = director.get_mut(actor) {
            m.blind_delay += bump;
        }
        let clear_rocket = trace_clear(director, actor, &*host, 0x46004003);
        let clear_blaster = trace_clear(director, actor, &*host, 0x46004003);
        let random = host.random();
        let mv = tank_blind_attack(delay, choice, target == [0.0, 0.0, 0.0], clear_rocket, clear_blaster, random)?;
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
            m.attack_finished = host.now() + 3.0 + host.random() * 2.0;
            m.pain_time = host.now() + TANK_ROCKET_PAIN_STAMP;
        }
        director.set_move(actor, mv);
        return Some(mv);
    }
    let choice = host.random();
    let machinegun = host.classname(enemy) != "tesla_mine"
        && trace_clear(director, actor, &*host, 0x46004003);
    let rocket = trace_clear(director, actor, &*host, 0x46004003);
    let blaster = trace_clear(director, actor, &*host, 0x46004003);
    let mv = tank_attack(range, choice, machinegun, rocket, blaster)?;
    if mv == "tank_move_attack_pre_rocket" {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = host.now() + TANK_ROCKET_PAIN_STAMP;
        }
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable tank `pain`: skin stamp, gates, sound, move, timer.
#[allow(clippy::too_many_arguments)]
pub fn execute_tank_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    commander: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (frame, health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (
            m.frame,
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
        )
    };
    host.set_skin(actor, if health < max_health / 2.0 { 1 } else { 0 });
    if (!chainfist && damage <= PAIN_SMALL) || now < pain_time {
        return None;
    }
    let random = host.random();
    if !tank_pain_gate(chainfist, damage, random) {
        return None;
    }
    if !chainfist && tank_pain_frame_blocked(frame) {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + TANK_PAIN_WINDOW;
        m.manual_steering = false;
    }
    host.emit_sound(actor, tank_pain_sound(commander));
    let mv = tank_pain(damage)?;
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable tank `die`: gib or death move.
pub fn execute_tank_die(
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
        host.emit_sound(actor, TANK_GIB_SOUND);
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, TANK_DEATH_SOUND);
    let mv = tank_die_move(false, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable tank `tank_reattack_blaster` (frame callback).
pub fn execute_tank_reattack_blaster(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let (manual, enemy, alive) = {
        match director.get(actor) {
            Some(m) => (
                m.manual_steering,
                m.enemy,
                true,
            ),
            None => (false, None, false),
        }
    };
    if manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        director.set_move(actor, "tank_move_attack_post_blast");
        return "tank_move_attack_post_blast";
    }
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let alive_target = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false) && alive;
    let mv = tank_reattack_blaster(false, visible, alive_target, host.random());
    director.set_move(actor, mv);
    mv
}

/// Executable tank `tank_refire_rocket` (frame callback).
pub fn execute_tank_refire_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let manual = director.get(actor).map(|m| m.manual_steering).unwrap_or(false);
    if manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        director.set_move(actor, "tank_move_attack_post_rocket");
        return "tank_move_attack_post_rocket";
    }
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive_target = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    let mv = tank_refire_rocket(false, visible, alive_target, host.random());
    director.set_move(actor, mv);
    mv
}

#[cfg(test)]
mod tank_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(TANK_HEALTH, 750.0);
        assert_eq!(TANK_GIB, -200.0);
        assert_eq!(TANK_MASS, 500.0);
        assert_eq!(TANK_SCALE, 1.0);
        assert_eq!(TANK_MODEL, "models/monsters/tank/tris.md2");
        assert_eq!(TANK_CLASSNAME, "monster_tank");
        assert_eq!(COMMANDER_HEALTH, 1000.0);
        assert_eq!(COMMANDER_GIB, -225.0);
        assert_eq!(COMMANDER_CLASSNAME, "monster_tank_commander");
        assert_eq!(COMMANDER_MASS, 750.0);
        assert_eq!(blind_chance(0.5), 1.0);
        assert_eq!(blind_chance(5.0), 0.4);
        assert_eq!(blind_chance(10.0), 0.1);
        assert_eq!(BLIND_SIDES, [0.0, -20.0, 20.0]);
        assert_eq!(BLIND_MASK, 0x46004003);
        assert_eq!(BLIND_FRACTION, 0.5);
        assert_eq!(CHAIN_RANGE, 250.0);
        assert_eq!(CHAIN_CLOSE, 125.0);
        assert_eq!(MG_DAMAGE, 20.0);
        assert_eq!(MG_SPREAD, 4.0);
        assert_eq!(MG_SPEED, 300.0);
        assert_eq!(MG_RANGE, 500.0);
        assert_eq!(MG_SWEEP, 8.0);
    }

    #[test]
    fn pain() {
        assert_eq!(pain_kind(false, 5.0, false), 0);
        assert_eq!(pain_kind(false, 20.0, false), 1);
        assert_eq!(pain_kind(false, 45.0, false), 2);
        assert_eq!(pain_kind(false, 100.0, false), 3);
        assert_eq!(pain_kind(false, 100.0, true), 0);
        assert_eq!(pain_kind(true, 5.0, false), 1);
        assert_eq!(STAND_THINK, 0.1);
        assert_eq!(STAND_SCALE, 1.5);
        assert_eq!(STAND_BOUNDS_XY, 32.0);
        assert_eq!(STAND_BOUNDS_Z_LOW, -16.0);
        assert_eq!(STAND_BOUNDS_Z_HIGH, 64.0);
    }
}
