// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease berserk kernels. Pure core of
//! `src/content/q2/rerelease/monsters/berserk.ts`. AI wiring, trace, and
//! damage delivery stay host-bound.

/// Berserk species stats.
pub const BERSERK_HEALTH: f64 = 240.0;
pub const BERSERK_GIB: f64 = -60.0;
pub const BERSERK_MASS: f64 = 250.0;
pub const BERSERK_SCALE: f64 = 1.0;
pub const BERSERK_MODEL: &str = "models/monsters/berserk/tris.md2";
pub const BERSERK_CLASSNAME: &str = "monster_berserk";
pub const BERSERK_KIND: &str = "berserk";
pub const BERSERK_INITIAL_MOVE: &str = "berserk_move_stand";

/// Slam damage/kick/radius.
pub const SLAM_DAMAGE: f64 = 8.0;
pub const SLAM_KICK: f64 = 300.0;
pub const SLAM_RADIUS: f64 = 165.0;
/// Slam falloff: `min(1, 1 - distance / radius)`.
pub fn slam_amount(distance: f64, radius: f64) -> f64 {
    (1.0 - distance / radius).min(1.0)
}
/// Slam damage applies `max(1, damage * amount^2)` truncated.
pub fn slam_damage(damage: f64, amount: f64) -> f64 {
    (damage * amount * amount).max(1.0).trunc()
}
/// Slam victim pop-up floor (z 270) and wall-trace mask (3).
pub const SLAM_POP: f64 = 270.0;
pub const SLAM_MASK: i32 = 3;

/// High-gravity multiplier: falling 2.25x, rising 5.25x, scaled by 800/gravity.
pub fn high_gravity(falling: bool, gravity: f64) -> f64 {
    let base = if falling { 2.25 } else { 5.25 };
    base * (800.0 / gravity)
}

/// Melee within 80 units.
pub const MELEE_RANGE: f64 = 80.0;
/// Strike jump beyond 150 units, 50% chance, 5s cooldown.
pub const STRIKE_RANGE: f64 = 150.0;
pub const STRIKE_CHANCE: f64 = 0.5;
pub const STRIKE_COOLDOWN: f64 = 5.0;
/// Run attack within 500 units.
pub const RUN_ATTACK_RANGE: f64 = 500.0;
/// Pain choice: damage <= 50 or 50% chance -> pain1, else pain2.
pub fn pain_choice(damage: f64, random: f64) -> bool {
    damage <= 50.0 || random < 0.5
}
/// Pain window (3s).
pub const PAIN_WINDOW: f64 = 3.0;

// ---------------------------------------------------------------------------
// Live execution layer: think/attack/pain/die state machines over the
// director host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `berserk.ts`. Pure `dispatch_*` kernels are callable without a host;
// `execute_*` functions draw host randomness/reads, consult them, then
// apply the result through the director/host seam. World trace, `fire*`
// weapon calls, damage delivery and gib spawning stay host-bound.
// ---------------------------------------------------------------------------

use crate::q2_monster_director::{Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::{BERSERK_FRAME_MAP, rerelease_move};

/// Berserk named callbacks.
pub const BERSERK_THINK: &[&str] = &[
    "berserk_stand",
    "berserk_run",
    "berserk_dead",
    "berserk_fidget",
    "berserk_swing",
    "berserk_attack_spike",
    "berserk_attack_club",
    "berserk_run_attack_speed",
    "berserk_run_swing",
    "berserk_high_gravity",
    "berserk_jump_takeoff",
    "berserk_check_landing",
    "berserk_shrink",
    "berserk_jump_now",
    "berserk_jump2_now",
    "berserk_jump_wait_land",
    "berserk_jump_touch",
];

/// Look up one named frame in the berserk frame map.
fn berserk_frame(name: &str) -> i32 {
    BERSERK_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Berserk pain sound.
pub const BERSERK_PAIN_SOUND: &str = "berserk/berpain2.wav";
/// Berserk death sound.
pub const BERSERK_DEATH_SOUND: &str = "berserk/berdeth2.wav";
/// Berserk strike-jump sound.
pub const BERSERK_JUMP_SOUND: &str = "berserk/jump.wav";
/// Berserk fidget sound.
pub const BERSERK_FIDGET_SOUND: &str = "berserk/beridle1.wav";
/// Berserk swing sound.
pub const BERSERK_SWING_SOUND: &str = "berserk/attack.wav";
/// Berserk pain window (3s).
pub const BERSERK_PAIN_WINDOW: f64 = 3.0;
/// Berserk spike shot spec (offset/damage/kick).
pub const BERSERK_SPIKE_SHOT: ([f64; 3], f64, f64) = ([80.0, 0.0, -24.0], 5.0, 80.0);
/// Berserk spike hit cooldown (1.2s).
pub const BERSERK_SPIKE_STAMP: f64 = 1.2;
/// Berserk club hit cooldown (2.5s).
pub const BERSERK_CLUB_STAMP: f64 = 2.5;
/// Berserk run-swing cooldown (0.6s).
pub const BERSERK_RUN_SWING_STAMP: f64 = 0.6;
/// Berserk strike cooldown (5s).
pub const BERSERK_STRIKE_STAMP: f64 = 5.0;
/// Berserk duck window (0.05).
pub const BERSERK_DUCK_CHANCE: f64 = 0.05;
/// Berserk fidget window (0.15).
pub const BERSERK_FIDGET_CHANCE: f64 = 0.15;
/// Berserk slam ground-trace start offset.
pub const BERSERK_SLAM_OFFSET: [f64; 3] = [20.0, -14.3, -21.0];
/// Berserk slam player pop-up (z 270).
pub const BERSERK_PLAYER_POP: f64 = 270.0;

/// Berserk `run`.
pub fn berserk_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "berserk_move_stand"
    } else {
        "berserk_move_run1"
    }
}

/// Berserk jumping gate.
pub fn berserk_jumping(move_name: &str) -> bool {
    matches!(
        move_name,
        "berserk_move_jump" | "berserk_move_jump2" | "berserk_move_attack_strike"
    )
}

/// Berserk `melee`: spike/club by coin flip.
pub fn berserk_melee(random: f64) -> &'static str {
    if random < 0.5 {
        "berserk_move_attack_spike"
    } else {
        "berserk_move_attack_club"
    }
}

/// Berserk `attack`: melee <80, else strike jump beyond 150, else run-attack.
pub fn berserk_attack(
    distance: f64,
    melee_ready: bool,
    has_flag8: bool,
    timestamp: f64,
    now: f64,
    random: f64,
    move_name: &str,
) -> Option<&'static str> {
    if melee_ready && distance < MELEE_RANGE {
        return Some("berserk_move_attack_spike");
    }
    if !has_flag8 && timestamp < now && random < STRIKE_CHANCE && distance > STRIKE_RANGE {
        return Some("berserk_move_attack_strike");
    }
    if move_name == "berserk_move_run1" && distance <= RUN_ATTACK_RANGE {
        return Some("berserk_move_run_attack1");
    }
    None
}

/// Berserk pain gate (kernel `berserk_pain1` equivalent).
pub fn berserk_pain_gate(damage: f64, random: f64) -> bool {
    crate::q2_monster_ai::berserk_pain1(damage, random)
}

/// Berserk pain move by damage/coin.
pub fn berserk_pain_move(damage: f64, random: f64) -> &'static str {
    if pain_choice(damage, random) {
        "berserk_move_pain1"
    } else {
        "berserk_move_pain2"
    }
}

/// Berserk `die` move: damage >= 50 death1 else death2.
pub fn berserk_die_move(damage: f64) -> &'static str {
    if damage >= 50.0 {
        "berserk_move_death1"
    } else {
        "berserk_move_death2"
    }
}

/// Berserk run-attack frame: `r_att1 + frame - run1 + 1`.
pub fn berserk_run_attack_frame(frame: i32) -> i32 {
    let run1 = rerelease_move("berserk", "berserk_move_run1")
        .map(|m| m.first)
        .unwrap_or(0);
    berserk_frame("r_att1") + frame - run1 + 1
}

/// Berserk `melee` run-attack exit: frame >= r_att13 resets state.
pub fn berserk_melee_exits_run_attack(frame: i32) -> bool {
    frame >= berserk_frame("r_att13")
}

/// One berserk slam victim plan (host applies damage/pop-up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlamVictim {
    pub actor: u32,
    pub amount: f64,
    pub damage: f64,
    pub kick: f64,
}

/// Berserk slam plan over the host's nearby set at a trace end.
/// `canDamage` stays host-bound; here victims are filtered by health>0.
pub fn berserk_slam_plan(
    origin: [f64; 3],
    victims: &[(u32, f64, [f64; 3])],
    exclude: u32,
) -> Vec<SlamVictim> {
    let mut out = Vec::new();
    for (actor, health, center) in victims {
        if *actor == exclude || *health <= 0.0 {
            continue;
        }
        let dx = center[0] - origin[0];
        let dy = center[1] - origin[1];
        let dz = center[2] - origin[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let amount = slam_amount(dist, SLAM_RADIUS);
        if amount <= 0.0 {
            continue;
        }
        out.push(SlamVictim {
            actor: *actor,
            amount,
            damage: slam_damage(SLAM_DAMAGE, amount),
            kick: (SLAM_KICK * amount * amount).trunc(),
        });
    }
    out
}

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![(
        "monster_berserk",
        "berserk_run",
        BERSERK_INITIAL_MOVE,
    )]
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

/// Executable berserk `run`.
pub fn execute_berserk_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = berserk_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable berserk `melee`: run-attack frame exit, else spike/club.
pub fn execute_berserk_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (melee_time, now, move_name, frame) = {
        let m = director.get(actor)?;
        (
            m.melee_time,
            host.now(),
            m.current_move.name.clone(),
            m.frame,
        )
    };
    if melee_time > now {
        return None;
    }
    if move_name == "berserk_move_run_attack1" && berserk_melee_exits_run_attack(frame) {
        if let Some(m) = director.get_mut(actor) {
            m.attack_state = crate::q2_monster_director::AttackState::Straight;
            m.attack_finished = 0.0;
        }
        return Some("berserk_move_run_attack1");
    }
    let mv = berserk_melee(host.random());
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable berserk `attack`: melee / strike / run-attack.
pub fn execute_berserk_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let distance = distance_to_enemy(director, actor, &*host)?;
    let (melee_time, now, timestamp, spawnflags, move_name, frame) = {
        let m = director.get(actor)?;
        (
            m.melee_time,
            host.now(),
            m.timestamp,
            m.spawnflags,
            m.current_move.name.clone(),
            m.frame,
        )
    };
    let random = host.random();
    let mv = berserk_attack(
        distance,
        melee_time <= now,
        (spawnflags & 8) != 0,
        timestamp,
        now,
        random,
        &move_name,
    )?;
    if mv == "berserk_move_attack_strike" {
        if let Some(m) = director.get_mut(actor) {
            m.timestamp = now + BERSERK_STRIKE_STAMP;
        }
        host.emit_sound(actor, BERSERK_JUMP_SOUND);
    }
    if mv == "berserk_move_run_attack1" {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = berserk_run_attack_frame(frame);
        }
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable berserk `pain`: jump/window gates, sound, move, timer.
pub fn execute_berserk_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (move_name, pain_time, now) = {
        let m = director.get(actor)?;
        (
            m.current_move.name.clone(),
            m.pain_time,
            host.now(),
        )
    };
    if berserk_jumping(&move_name) || now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + BERSERK_PAIN_WINDOW;
    }
    host.emit_sound(actor, BERSERK_PAIN_SOUND);
    let mv = berserk_pain_move(damage, host.random());
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable berserk `die`: gib or death1/death2 by damage.
pub fn execute_berserk_die(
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
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, BERSERK_DEATH_SOUND);
    let mv = berserk_die_move(damage);
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable berserk `berserk_jump_touch` / slam: ground trace + victim
/// plans (sounds + damage/pop-up stay host-bound via the returned plans).
pub fn execute_berserk_slam(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Vec<SlamVictim> {
    host.emit_sound(actor, "mutant/thud1.wav");
    host.emit_sound(actor, "world/explod2.wav");
    let origin = host.origin(actor);
    let end = [
        origin[0] + BERSERK_SLAM_OFFSET[0],
        origin[1] + BERSERK_SLAM_OFFSET[1],
        origin[2] + BERSERK_SLAM_OFFSET[2],
    ];
    let trace_end = host.trace_ground(origin, end, actor, SLAM_MASK).end;
    let near = host.nearby(trace_end, SLAM_RADIUS * 2.0);
    let mut rows = Vec::new();
    for id in &near {
        let h = host.health(*id);
        if host.is_player(*id) && !host.is_grounded(*id) {
            continue;
        }
        rows.push((*id, h, host.origin(*id)));
    }
    berserk_slam_plan(trace_end, &rows, actor)
}

/// Executable berserk `berserk_high_gravity` (frame callback): returns the
/// gravity multiplier the host must apply (entity gravity write is
/// host-bound; the trait has no gravity seam).
pub fn execute_berserk_high_gravity(
    actor: u32,
    gravity: f64,
    host: &mut dyn Q2MonsterHost,
) -> f64 {
    let falling = host.velocity(actor)[2] < 0.0;
    high_gravity(falling, gravity)
}

/// Executable berserk `berserk_jump_wait_land` (frame callback).
pub fn execute_berserk_jump_wait_land(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let grounded = host.is_grounded(actor);
    if let Some(m) = director.get_mut(actor) {
        if grounded {
            m.next_frame = m.frame + 1;
        }
    }
    // Airborne-advance past attack end stays host-bound
    // (`monsterJumpFinished` is a host read).
}

#[cfg(test)]
mod berserk_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(BERSERK_HEALTH, 240.0);
        assert_eq!(BERSERK_GIB, -60.0);
        assert_eq!(BERSERK_MASS, 250.0);
        assert_eq!(BERSERK_SCALE, 1.0);
        assert_eq!(BERSERK_MODEL, "models/monsters/berserk/tris.md2");
        assert_eq!(BERSERK_CLASSNAME, "monster_berserk");
        assert_eq!(BERSERK_INITIAL_MOVE, "berserk_move_stand");
    }

    #[test]
    fn slam_and_attack() {
        assert_eq!(SLAM_DAMAGE, 8.0);
        assert_eq!(SLAM_KICK, 300.0);
        assert_eq!(SLAM_RADIUS, 165.0);
        assert_eq!(slam_amount(0.0, 165.0), 1.0);
        assert!((slam_amount(82.5, 165.0) - 0.5).abs() < 1e-9);
        assert_eq!(slam_damage(8.0, 1.0), 8.0);
        assert_eq!(slam_damage(8.0, 0.5), 2.0);
        assert_eq!(slam_damage(8.0, 0.1), 1.0);
        assert_eq!(SLAM_POP, 270.0);
        assert_eq!(SLAM_MASK, 3);
        assert_eq!(high_gravity(true, 800.0), 2.25);
        assert_eq!(high_gravity(false, 800.0), 5.25);
        assert_eq!(high_gravity(true, 400.0), 4.5);
        assert_eq!(MELEE_RANGE, 80.0);
        assert_eq!(STRIKE_RANGE, 150.0);
        assert_eq!(STRIKE_COOLDOWN, 5.0);
        assert_eq!(RUN_ATTACK_RANGE, 500.0);
        assert!(pain_choice(40.0, 0.9));
        assert!(pain_choice(100.0, 0.4));
        assert!(!pain_choice(100.0, 0.9));
        assert_eq!(PAIN_WINDOW, 3.0);
    }
}
