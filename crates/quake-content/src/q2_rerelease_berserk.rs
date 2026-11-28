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

use crate::q2_gibs::GibOptions;
use crate::q2_live_callbacks::gib_spawn_plan;
use crate::q2_monster_director::{project_flash, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_common::{
    check_gib, native_ai_yaw, native_forward, predict_aim, AimHost, AimTrace, EnemyBody,
    LastAttackCause,
};
use crate::q2_rerelease_frames::{rerelease_move, BERSERK_FRAME_MAP};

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
/// Berserk sight sound (`sight`).
pub const BERSERK_SIGHT_SOUND: &str = "berserk/sight.wav";
/// Berserk search sound (`search`).
pub const BERSERK_SEARCH_SOUND: &str = "berserk/bersrch1.wav";
/// Berserk corpse hull (`berserk_dead` via the shared `corpse`):
/// min(-16,-16,-24) max(16,16,-8).
pub const BERSERK_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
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
/// Berserk club hit damage base (15 + floor(rand*6)) and kick (400).
/// TS `berserk_attack_club` offset y is the body's `bounds.min.x` at
/// fire time; the live layer builds it from `host.bounds`.
pub const BERSERK_CLUB_DAMAGE_BASE: f64 = 15.0;
pub const BERSERK_CLUB_KICK: f64 = 400.0;
/// Berserk spike hit damage base (5 + floor(rand*6)) and kick (80).
pub const BERSERK_SPIKE_DAMAGE_BASE: f64 = 5.0;
pub const BERSERK_SPIKE_KICK: f64 = 80.0;
/// Berserk slam effect name (`game.host.emit` `q2:berserk-slam`).
/// `execute_berserk_slam` emits it through the host `emit_effect`
/// seam at the trace end (direction +z, count 1, color 0), so the
/// trace end is no longer reported only via the victims' `point`
/// inputs and the returned plan.
pub const BERSERK_SLAM_EFFECT: &str = "q2:berserk-slam";
/// Berserk jump-takeoff speed factor (distance * 1.95) and z impulse.
pub const BERSERK_TAKEOFF_FACTOR: f64 = 1.95;
pub const BERSERK_TAKEOFF_Z: f64 = 450.0;
/// Berserk jump impulses (`berserk_jump_now` / `jump2_now`).
pub const BERSERK_JUMP_FORWARD: f64 = 100.0;
pub const BERSERK_JUMP_UP: f64 = 300.0;
pub const BERSERK_JUMP2_FORWARD: f64 = 150.0;
pub const BERSERK_JUMP2_UP: f64 = 400.0;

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
        return Some(berserk_melee(random));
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
/// `direction`/`point` mirror TS `slamRadiusDamage` exactly:
/// direction is `normalize(target.origin - point)` and the damage
/// point is the trace end with `z = min.z` of the victim's hull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlamVictim {
    pub actor: u32,
    pub amount: f64,
    pub damage: f64,
    pub kick: f64,
    pub direction: [f64; 3],
    pub point: [f64; 3],
    /// True when the victim is a player (the `vz` pop to >= 270 is
    /// applied in `execute_berserk_slam`; this flag rides the
    /// damage-delivery row).
    pub is_player: bool,
}

/// Berserk slam plan over the host's nearby set at a trace end.
/// Each victim row is `(actor, health, origin, bounds_min, bounds_max,
/// is_player)`. Distance uses the closest point on the victim hull
/// (`clamp(origin, min, max)`), not the center, per TS
/// `slamRadiusDamage`; the damage `point` carries across victims
/// (each hit's hull floor becomes the next victim's `point.z`).
/// Combat gates (`canTakeDamage`/`canDamage`) stay host-bound; here
/// victims are filtered by health > 0.
pub fn berserk_slam_plan(
    origin: [f64; 3],
    victims: &[(u32, f64, [f64; 3], [f64; 3], [f64; 3], bool)],
    exclude: u32,
) -> Vec<SlamVictim> {
    let mut out = Vec::new();
    // TS `slamRadiusDamage` carries `point` across victims:
    // `point = { ...point, z: min.z }` after each damage call, so the
    // next victim's distance/direction use the previous victim's
    // hull floor. Skipped victims leave `point` unchanged.
    let mut point = origin;
    for (actor, health, center, bounds_min, bounds_max, is_player) in victims {
        if *actor == exclude || *health <= 0.0 {
            continue;
        }
        let min = [
            center[0] + bounds_min[0],
            center[1] + bounds_min[1],
            center[2] + bounds_min[2],
        ];
        let max = [
            center[0] + bounds_max[0],
            center[1] + bounds_max[1],
            center[2] + bounds_max[2],
        ];
        let closest = [
            point[0].clamp(min[0], max[0]),
            point[1].clamp(min[1], max[1]),
            point[2].clamp(min[2], max[2]),
        ];
        let dx = closest[0] - point[0];
        let dy = closest[1] - point[1];
        let dz = closest[2] - point[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let amount = slam_amount(dist, SLAM_RADIUS);
        if amount <= 0.0 {
            continue;
        }
        let dir = [
            center[0] - point[0],
            center[1] - point[1],
            center[2] - point[2],
        ];
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let direction = if len == 0.0 {
            [0.0, 0.0, 0.0]
        } else {
            [dir[0] / len, dir[1] / len, dir[2] / len]
        };
        point[2] = min[2];
        out.push(SlamVictim {
            actor: *actor,
            amount,
            damage: slam_damage(SLAM_DAMAGE, amount),
            kick: (SLAM_KICK * amount * amount).trunc(),
            direction,
            point,
            is_player: *is_player,
        });
    }
    out
}

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![("monster_berserk", "berserk_run", BERSERK_INITIAL_MOVE)]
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
        // TS returns `undefined` here: no move change, just the reset.
        return None;
    }
    director.finish_dodge(actor);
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
    // TS `attack` delegates the melee band to `melee()` (run-attack
    // exit aware); the strike/run-attack decisions stay here. The
    // strike roll only draws when the melee band was not taken
    // (TS short-circuits `random() < 0.5` behind the other gates).
    if melee_time <= now && distance < MELEE_RANGE {
        return execute_berserk_melee(director, actor, host);
    }
    let mv = berserk_attack(
        distance,
        false,
        (spawnflags & 8) != 0,
        timestamp,
        now,
        host.random(),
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
/// `chainfist` is caller-owned (`chainfist(context)`: q2 cause with
/// means 40; same convention as the gunner pain/tank die gates).
pub fn execute_berserk_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (move_name, pain_time, now) = {
        let m = director.get(actor)?;
        (m.current_move.name.clone(), m.pain_time, host.now())
    };
    if berserk_jumping(&move_name) || now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + BERSERK_PAIN_WINDOW;
    }
    host.emit_sound(actor, BERSERK_PAIN_SOUND);
    // TS `pain`: sound/painTime apply before the `reactsToPain` gate
    // (`!ducked && !combatPoint && (skill < 3 || chainfist)`).
    let (ducked, combat_point) = {
        let m = director.get(actor)?;
        (m.ducked, m.combat_point)
    };
    if !crate::q2_rerelease_common::reacts_to_pain(ducked, combat_point, host.skill(), chainfist) {
        return None;
    }
    director.finish_dodge(actor);
    let mv = berserk_pain_move(damage, host.random());
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable berserk `die`: gib or death1/death2 by damage.
/// `cause` is caller-owned (`entity.lastAttack?.cause`; the
/// `checkGib` means-20 clause reads it, same as the tank die gate).
pub fn execute_berserk_die(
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
        host.set_skin(actor, 0);
        // TS gib counts: 2 bone + 3 sm_meat + 1 gear + 4 skinned parts
        // (chest/hammer/thigh/head). Models stay host-bound;
        // `gib_spawn_plan` carries the counts/options via the host.
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions::default();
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
        for _ in 0..3 {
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
            GibOptions {
                metallic: true,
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
        for part in ["chest", "hammer", "thigh", "head"] {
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
                    upright: part == "hammer",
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
    host.emit_sound(actor, BERSERK_DEATH_SOUND);
    let mv = berserk_die_move(damage);
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable berserk `berserk_dead` (corpse): stamps the corpse hull.
/// Host remainder: `corpse` flag, `serverFlags |= 2`, toss motion,
/// cancel and the 0.1s `monster_dead_think` schedule have no seam.
pub fn execute_berserk_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> ([f64; 3], [f64; 3]) {
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = BERSERK_CORPSE_BOUNDS.0;
        m.bounds_max = BERSERK_CORPSE_BOUNDS.1;
        m.dead = true;
    }
    BERSERK_CORPSE_BOUNDS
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
    // `projectFlash` yaw approximation (pitch/roll zero; the host only
    // exposes the body yaw, matching the sibling flash starts).
    let end = project_flash(origin, host.body_yaw(actor), BERSERK_SLAM_OFFSET);
    let trace_end = host.trace_ground(origin, end, actor, SLAM_MASK).end;
    // TS `slam` effect leg: `game.host.emit({ kind: "effect", effect:
    // "q2:berserk-slam", origin: trace.end, direction: {x:0,y:0,z:1},
    // count: 1, color: 0 })` rides the `emit_effect` seam.
    host.emit_effect(actor, BERSERK_SLAM_EFFECT, trace_end, [0.0, 0.0, 1.0], 1, 0);
    // TS `slam` motion leg: `game.move(entity, { velocity: zero })`
    // rides the `set_velocity` seam. `entity.gravity = 1` and
    // `flags |= 1 << 23` have no seam and stay host-bound.
    host.set_velocity(actor, [0.0, 0.0, 0.0]);
    // `slamRadiusDamage` scans `nearby(berserk origin, radius * 2)` —
    // the attacker's origin, not the trace end.
    let near = host.nearby(origin, SLAM_RADIUS * 2.0);
    let mut rows = Vec::new();
    for id in &near {
        let h = host.health(*id);
        let is_player = host.is_player(*id);
        if is_player && !host.is_grounded(*id) {
            continue;
        }
        let (bmin, bmax) = host.bounds(*id);
        rows.push((*id, h, host.origin(*id), bmin, bmax, is_player));
        // Player pop-up leg (`vz = max(270, vz)`, owned bodies only
        // per TS `resolveOwned`); the plan's `is_player` flag stays
        // for the host's damage delivery, which lands after this.
        if is_player && host.owner_of(*id).is_some() {
            let v = host.velocity(*id);
            host.set_velocity(*id, [v[0], v[1], v[2].max(BERSERK_PLAYER_POP)]);
        }
    }
    // Host remainder: `gravity = 1` + `flags |= 1 << 23` (no seam),
    // damage delivery (with the `canTakeDamage`/`canDamage` combat
    // gates). The effect emit rides the `emit_effect` seam above.
    berserk_slam_plan(trace_end, &rows, actor)
}

/// Executable berserk `berserk_high_gravity` (frame callback): returns the
/// gravity multiplier the host must apply (entity gravity write is
/// host-bound; the trait has no gravity seam).
pub fn execute_berserk_high_gravity(actor: u32, gravity: f64, host: &mut dyn Q2MonsterHost) -> f64 {
    let falling = host.velocity(actor)[2] < 0.0;
    high_gravity(falling, gravity)
}

/// Berserk `berserk_jump_wait_land` frame step.
pub fn berserk_jump_wait_frame(frame: i32, grounded: bool, jump_finished: bool) -> i32 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

/// Executable berserk `berserk_jump_wait_land` (frame callback).
/// `next_frame` is always stamped (`frame + (grounded || finished)`).
/// The rerelease slow-forward nudge to 150 (`monsterJumpFinished`)
/// has no velocity-set seam; the host applies it.
pub fn execute_berserk_jump_wait_land(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (frame, jump_time, now) = match director.get(actor) {
        Some(m) => (m.frame, m.jump_time, host.now()),
        None => return,
    };
    let grounded = host.is_grounded(actor);
    // `monsterJumpFinished`: jump clock expired (rerelease).
    let finished = jump_time < now;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = berserk_jump_wait_frame(frame, grounded, finished);
    }
}

/// Executable berserk `berserk_fidget` (frame callback).
pub fn execute_berserk_fidget(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand_ground, has_enemy) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.enemy.is_some())
    };
    if stand_ground || has_enemy || host.random() > BERSERK_FIDGET_CHANCE {
        return None;
    }
    director.set_move(actor, "berserk_move_stand_fidget");
    host.emit_sound(actor, BERSERK_FIDGET_SOUND);
    Some("berserk_move_stand_fidget")
}

/// Executable berserk `berserk_swing` (frame callback).
pub fn execute_berserk_swing(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, BERSERK_SWING_SOUND);
}

/// Executable berserk `sight` (`sight` sound).
pub fn execute_berserk_sight(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, BERSERK_SIGHT_SOUND);
}

/// Executable berserk `search` (`search` sound).
pub fn execute_berserk_search(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, BERSERK_SEARCH_SOUND);
}

/// Rerelease berserk spike damage (`5 + floor(rand*6)`).
pub fn berserk_spike_damage_rerelease(random: f64) -> i32 {
    5 + (random * 6.0).floor() as i32
}

/// Rerelease berserk club damage (`15 + floor(rand*6)`).
pub fn berserk_club_damage_rerelease(random: f64) -> i32 {
    15 + (random * 6.0).floor() as i32
}

/// One berserk melee `fireHit` plan (host fires via the weapons
/// provider; on a miss the caller stamps `melee_time` through
/// [`berserk_hit_miss_stamp`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkHitPlan {
    pub offset: [f64; 3],
    pub damage: f64,
    pub kick: f64,
    /// Melee `melee_time` offset on a miss (spike 1.2 / club 2.5).
    pub miss_stamp: f64,
}

/// Executable berserk `berserk_attack_spike` (frame callback).
pub fn execute_berserk_attack_spike(host: &mut dyn Q2MonsterHost) -> BerserkHitPlan {
    BerserkHitPlan {
        offset: BERSERK_SPIKE_SHOT.0,
        damage: berserk_spike_damage_rerelease(host.random()) as f64,
        kick: BERSERK_SPIKE_SHOT.2,
        miss_stamp: BERSERK_SPIKE_STAMP,
    }
}

/// Executable berserk `berserk_attack_club` (frame callback).
/// Offset y is the body's `bounds.min.x` per TS.
pub fn execute_berserk_attack_club(actor: u32, host: &mut dyn Q2MonsterHost) -> BerserkHitPlan {
    let (bmin, _) = host.bounds(actor);
    BerserkHitPlan {
        offset: [80.0, bmin[0], -4.0],
        damage: berserk_club_damage_rerelease(host.random()) as f64,
        kick: BERSERK_CLUB_KICK,
        miss_stamp: BERSERK_CLUB_STAMP,
    }
}

/// Melee stamp on a `fireHit` miss (`now + 1.2` spike / `+ 2.5` club).
/// `None` on a hit. Mirrors TS `if (!fireHit(...)) meleeTime = ...`.
pub fn berserk_hit_miss_stamp(hit: bool, spike: bool, now: f64) -> Option<f64> {
    if hit {
        None
    } else if spike {
        Some(now + BERSERK_SPIKE_STAMP)
    } else {
        Some(now + BERSERK_CLUB_STAMP)
    }
}

/// Executable berserk `berserk_run_attack_speed` (frame callback).
pub fn execute_berserk_run_attack_speed(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (has_enemy, frame, distance) = {
        let m = match director.get(actor) {
            Some(m) => m,
            None => return,
        };
        let d = if m.enemy.is_some() {
            distance_to_enemy(director, actor, &*host)
        } else {
            None
        };
        (m.enemy.is_some(), m.frame, d)
    };
    if has_enemy && distance.map(|d| d < 80.0).unwrap_or(false) {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = frame + 6;
        }
        director.finish_dodge(actor);
    }
}

/// Executable berserk `berserk_run_swing` (frame callback).
pub fn execute_berserk_run_swing(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, BERSERK_SWING_SOUND);
    let now = host.now();
    let sliding = director
        .get(actor)
        .map(|m| m.attack_state == crate::q2_monster_director::AttackState::Sliding)
        .unwrap_or(false);
    if let Some(m) = director.get_mut(actor) {
        m.melee_time = now + BERSERK_RUN_SWING_STAMP;
    }
    if sliding {
        director.finish_dodge(actor);
    }
}

/// `AimHost` adapter over `Q2MonsterHost` for the shared
/// `q2_rerelease_common::predict_aim` kernel (same shape as the tank
/// aim host; `ignore: null` maps to 0, the world actor).
struct BerserkAimHost<'a> {
    host: &'a (dyn Q2MonsterHost + 'a),
    self_actor: u32,
    enemy: u32,
}

impl AimHost for BerserkAimHost<'_> {
    fn trace(&self, start: [f64; 3], end: [f64; 3], ignore: Option<u32>, mask: i32) -> AimTrace {
        let trace = self
            .host
            .trace_visible(start, end, ignore.unwrap_or(0), mask);
        AimTrace {
            fraction: trace.fraction,
            hit_actor: trace.hit_actor,
            hit_is_actor: trace.hit_actor.is_some(),
        }
    }
    fn attack_mask(&self) -> i32 {
        crate::q2_fields_masks::attack_trace_mask(self.host.edition_rerelease())
    }
    fn self_actor(&self) -> Option<u32> {
        Some(self.self_actor)
    }
    fn enemy_actor(&self) -> Option<u32> {
        Some(self.enemy)
    }
}

/// Berserk jump-takeoff plan (host applies the velocity/angles/touch
/// write; `ducked`/`attack_finished` are applied through the
/// director). The aim comes from the shared `predictedDirection`
/// kernel (eye false, offset 0, `speed = distance * 1.95`);
/// `gravity_mult` comes from [`execute_berserk_high_gravity`] with
/// the world-spawn `gravity` (TS `numberField(world.spawn,
/// "gravity", 800)`; the `spawn_field`/`world_actor` seams carry
/// the read, defaulting to 800).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkTakeoffPlan {
    pub speed: f64,
    pub yaw: f64,
    pub velocity: [f64; 3],
    pub gravity_mult: f64,
}

/// Executable berserk `berserk_jump_takeoff` (frame callback).
pub fn execute_berserk_jump_takeoff(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<BerserkTakeoffPlan> {
    let enemy = director.get(actor)?.enemy?;
    let self_origin = host.origin(actor);
    let enemy_origin = host.origin(enemy);
    let dx = self_origin[0] - enemy_origin[0];
    let dy = self_origin[1] - enemy_origin[1];
    let dz = self_origin[2] - enemy_origin[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let speed = dist * BERSERK_TAKEOFF_FACTOR;
    // `predictedDirection(context, origin, speed, false)`: eyeball-corrected
    // lead through the shared kernel. (`enemyBody` null cannot be
    // distinguished through the host seam; with an enemy id the body
    // reads always succeed, so the plan is always produced.)
    let body = EnemyBody {
        origin: enemy_origin,
        velocity: host.velocity(enemy),
        view_height: host.view_height(enemy),
    };
    let adapter = BerserkAimHost {
        host: &*host,
        self_actor: actor,
        enemy,
    };
    let aim = predict_aim(
        &adapter,
        Some(&body),
        Some(actor),
        self_origin,
        speed,
        false,
        0.0,
        host.edition_rerelease(),
    )?
    .direction;
    let yaw = native_ai_yaw(aim);
    // TS `angles = { ...body.angles, y: vectorToAnglesRule(direction,
    // "native-ai").y }` preserves the body pitch (x) for
    // `angleVectorsRule(angles, "native").forward`; roll does not
    // affect forward. The body pitch rides the `body_angles` seam
    // (default flat over `body_yaw`, so the yaw-only value is
    // unchanged unless a live host reports real pitch).
    let body_pitch = host.body_angles(actor)[0];
    let forward = native_forward(body_pitch, yaw);
    let velocity = [forward[0] * speed, forward[1] * speed, BERSERK_TAKEOFF_Z];
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.ducked = true;
        m.attack_finished = now + 3.0;
    }
    // Host remainder: `move` (origin.z + 1, velocity, yaw, ground null),
    // `touch = berserk_jump_touch`, and the high-gravity write.
    // TS `highGravity` reads the world-spawn `gravity` (800 when the
    // world is missing or the key is unset); the seams carry both.
    let gravity = host
        .spawn_field(host.world_actor(), "gravity")
        .unwrap_or(800.0);
    let gravity_mult = execute_berserk_high_gravity(actor, gravity, host);
    Some(BerserkTakeoffPlan {
        speed,
        yaw,
        velocity,
        gravity_mult,
    })
}

/// Berserk landing outcome (`berserk_check_landing`). `slam` is true
/// when the caller must run the slam + clear touch; otherwise
/// `next_frame` is the airborne redirect (slam3/slam5) or `None`
/// when grounded without a touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkLanding {
    pub slam: bool,
    pub next_frame: Option<i32>,
}

/// Executable berserk `berserk_check_landing` (frame callback).
/// High gravity is returned through
/// [`execute_berserk_high_gravity`]; the slam itself, the
/// `flags &= ~(1 << 23)` clear, and the touch clear stay host-bound.
pub fn execute_berserk_check_landing(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> BerserkLanding {
    if host.is_grounded(actor) {
        if let Some(m) = director.get_mut(actor) {
            m.attack_finished = 0.0;
            m.frame = berserk_frame("slam18");
        }
        director.set_duck(actor, false);
        return BerserkLanding {
            slam: true,
            next_frame: None,
        };
    }
    let now = host.now();
    let attack_finished = director
        .get(actor)
        .map(|m| m.attack_finished)
        .unwrap_or(0.0);
    let frame = if now > attack_finished {
        berserk_frame("slam3")
    } else {
        berserk_frame("slam5")
    };
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    BerserkLanding {
        slam: false,
        next_frame: Some(frame),
    }
}

/// Berserk shrink plan (`berserk_shrink`): host applies
/// `serverFlags |= 2` and zeroes the bounds `max.z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkShrinkPlan {
    pub server_flags_or: i32,
    pub bounds_max_z: f64,
}

/// Executable berserk `berserk_shrink` (frame callback).
pub fn execute_berserk_shrink() -> BerserkShrinkPlan {
    BerserkShrinkPlan {
        server_flags_or: 2,
        bounds_max_z: 0.0,
    }
}

/// Berserk jump impulse delta (`berserk_jump_now` / `jump2_now`):
/// `velocity += forward * F + up * U` (host applies the write).
/// Forward comes from the host body yaw (pitch zero); the exact
/// `angleVectorsRule(body.angles)` up axis stays host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkImpulsePlan {
    pub velocity_delta: [f64; 3],
}

/// Executable berserk `berserk_jump_now` (frame callback).
pub fn execute_berserk_jump_now(actor: u32, host: &mut dyn Q2MonsterHost) -> BerserkImpulsePlan {
    let forward = native_forward(0.0, host.body_yaw(actor));
    BerserkImpulsePlan {
        velocity_delta: [
            forward[0] * BERSERK_JUMP_FORWARD,
            forward[1] * BERSERK_JUMP_FORWARD,
            forward[2] * BERSERK_JUMP_FORWARD + BERSERK_JUMP_UP,
        ],
    }
}

/// Executable berserk `berserk_jump2_now` (frame callback).
pub fn execute_berserk_jump2_now(actor: u32, host: &mut dyn Q2MonsterHost) -> BerserkImpulsePlan {
    let forward = native_forward(0.0, host.body_yaw(actor));
    BerserkImpulsePlan {
        velocity_delta: [
            forward[0] * BERSERK_JUMP2_FORWARD,
            forward[1] * BERSERK_JUMP2_FORWARD,
            forward[2] * BERSERK_JUMP2_FORWARD + BERSERK_JUMP2_UP,
        ],
    }
}

/// Executable berserk `duck` (5% roll, jump/jump2 refuse).
pub fn execute_berserk_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    if host.random() >= BERSERK_DUCK_CHANCE {
        return false;
    }
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    if move_name == "berserk_move_jump" || move_name == "berserk_move_jump2" {
        return false;
    }
    director.set_move(actor, "berserk_move_duck2");
    true
}

/// Executable berserk `sidestep` (jumping/pain2 refuse, else run1).
pub fn execute_berserk_sidestep(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    if berserk_jumping(&move_name) || move_name == "berserk_move_pain2" {
        return false;
    }
    if move_name != "berserk_move_run1" {
        director.set_move(actor, "berserk_move_run1");
    }
    true
}

/// Executable berserk `blocked` (jump up/down when the host reports
/// a blocked jump, else a platform-use try). The exact
/// `blockedCheckJump`/`blockedCheckPlatform` traces stay host-bound
/// (`q2_rerelease_common` seams); the host's `blocked_check` bit
/// drives the up/down selection here.
pub fn execute_berserk_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    distance: f64,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    if !host.blocked_check(actor, distance) {
        return false;
    }
    let enemy = match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => e,
        None => return false,
    };
    let higher = host.origin(enemy)[2] > host.origin(actor)[2];
    director.set_move(
        actor,
        if higher {
            "berserk_move_jump2"
        } else {
            "berserk_move_jump"
        },
    );
    true
}

/// Berserk `berserk_jump_touch` plan: `frame = slam18` plus a slam
/// request when grounded; otherwise a no-op. The touch clear and
/// the slam itself stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerserkTouchPlan {
    pub slam: bool,
}

/// Executable berserk `berserk_jump_touch` (touch handler).
/// Health at/below zero clears the touch without a frame change.
pub fn execute_berserk_touch(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> BerserkTouchPlan {
    if host.health(actor) <= 0.0 {
        return BerserkTouchPlan { slam: false };
    }
    if !host.is_grounded(actor) {
        return BerserkTouchPlan { slam: false };
    }
    if let Some(m) = director.get_mut(actor) {
        m.frame = berserk_frame("slam18");
    }
    BerserkTouchPlan { slam: true }
}
