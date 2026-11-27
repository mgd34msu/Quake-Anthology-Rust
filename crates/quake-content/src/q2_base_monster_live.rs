// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic base monster live execution layer. Port of the think,
//! stand/walk/run/attack/pain/die/sight closures and frame callbacks in
//! `src/content/q2/base/monsters/*.ts` over the pure kernels in
//! [`crate::q2_base_monsters`] and the frame tables in
//! [`crate::q2_base_frames`]. Definitions in
//! [`crate::q2_base_monster_defs`] are descriptor strings; this module makes
//! them runnable by building live callback tables whose stand/walk/run/
//! attack/pain/die/sight entries call the plan layer plus the director host
//! trait (`Q2MonsterHost`), mirroring `q2_missionpack_live_ai` frame
//! execution.

use crate::q2_base_frames::{
    base_move, FLOAT_FRAME_MAP, FLYER_FRAME_MAP, GUNNER_FRAME_MAP, HOVER_FRAME_MAP,
    INSANE_FRAME_MAP, MEDIC_FRAME_MAP, MUTANT_FRAME_MAP, PARASITE_FRAME_MAP,
};
use crate::q2_base_monster_defs::{q2_classic_base_monster_definitions, Q2BaseMonsterDefinition};
use crate::q2_base_monsters as plan;
use crate::q2_foundation::Q2MonsterDefinition as FoundationDef;
use crate::q2_monster_director::{AttackState, MonsterLive, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::{Action, Q2Move};

// ---------------------------------------------------------------------------
// Named think tables (TS `callbacks` keys per species), re-exported so the
// host scheduler can route think/touch/use without guessing.
// ---------------------------------------------------------------------------

pub const BERSERK_THINK: &[&str] = &[
    "berserk_run",
    "berserk_fidget",
    "berserk_attack_spike",
    "berserk_attack_club",
    "berserk_strike",
    "berserk_dead",
];
pub const BRAIN_THINK: &[&str] = &[
    "brain_run",
    "brain_duck_down",
    "brain_duck_hold",
    "brain_duck_up",
    "brain_hit_right",
    "brain_hit_left",
    "brain_chest_open",
    "brain_tentacle_attack",
    "brain_chest_closed",
    "brain_dead",
];
pub const CHICK_THINK: &[&str] = &[
    "chick_run",
    "chick_dead",
    "ChickMoan",
    "chick_fidget",
    "chick_duck_down",
    "chick_duck_hold",
    "chick_duck_up",
    "ChickRocket",
    "ChickSlash",
    "chick_rerocket",
    "chick_reslash",
];
pub const FLOATER_THINK: &[&str] = &[
    "floater_run",
    "floater_dead",
    "floater_fire_blaster",
    "floater_wham",
    "floater_zap",
];
pub const FLYER_THINK: &[&str] = &[
    "flyer_run",
    "flyer_fireleft",
    "flyer_fireright",
    "flyer_slash_left",
    "flyer_slash_right",
    "flyer_check_melee",
    "flyer_setstart",
    "flyer_nextmove",
];
pub const GLADIATOR_THINK: &[&str] = &[
    "gladiator_run",
    "gladiator_dead",
    "GaldiatorMelee",
    "GladiatorGun",
];
pub const GUNNER_THINK: &[&str] = &[
    "gunner_run",
    "gunner_dead",
    "gunner_fidget",
    "gunner_duck_down",
    "gunner_duck_hold",
    "gunner_duck_up",
    "GunnerGrenade",
    "GunnerFire",
    "gunner_refire_chain",
];
pub const HOVER_THINK: &[&str] = &[
    "hover_run",
    "hover_reattack",
    "hover_fire_blaster",
    "hover_dead",
];
pub const INSANE_THINK: &[&str] = &[
    "insane_stand",
    "insane_walk",
    "insane_run",
    "insane_dead",
    "insane_scream",
    "insane_cross",
    "insane_checkdown",
    "insane_checkup",
];
pub const MEDIC_THINK: &[&str] = &[
    "medic_idle",
    "medic_run",
    "medic_dead",
    "medic_duck_down",
    "medic_duck_hold",
    "medic_duck_up",
    "medic_hook_retract",
    "medic_continue",
    "medic_fire_blaster",
    "medic_cable_attack",
];
pub const MUTANT_THINK: &[&str] = &[
    "mutant_run",
    "mutant_idle_loop",
    "mutant_step",
    "mutant_hit_left",
    "mutant_hit_right",
    "mutant_check_refire",
    "mutant_jump_takeoff",
    "mutant_check_landing",
    "mutant_dead",
];
pub const PARASITE_THINK: &[&str] = &[
    "parasite_run",
    "parasite_start_run",
    "parasite_dead",
    "parasite_refidget",
    "parasite_drain_attack",
];
pub const TANK_THINK: &[&str] = &[
    "tank_run",
    "tank_dead",
    "tank_poststrike",
    "tank_reattack_blaster",
    "tank_refire_rocket",
    "TankBlaster",
    "TankRocket",
    "TankMachineGun",
];
pub const SUPERTANK_THINK: &[&str] = &[
    "supertank_run",
    "supertank_dead",
    "supertank_reattack1",
    "supertankRocket",
    "supertankMachineGun",
];
pub const BOSS2_THINK: &[&str] = &[
    "boss2_run",
    "boss2_dead",
    "boss2_reattack_mg",
    "Boss2MachineGun",
    "Boss2Rocket",
];
pub const JORG_THINK: &[&str] = &[
    "jorg_run",
    "jorg_dead",
    "jorg_reattack1",
    "jorgBFG",
    "jorg_firebullet",
];
pub const MAKRON_THINK: &[&str] = &[
    "makron_run",
    "makron_dead",
    "makron_taunt",
    "makronBFG",
    "MakronSaveloc",
    "MakronRailgun",
    "MakronHyperblaster",
];
pub const ACTOR_THINK: &[&str] = &["actor_run", "actor_dead", "actor_fire"];

// ---------------------------------------------------------------------------
// Registration / live-species helpers (mirrors missionpack live AI)
// ---------------------------------------------------------------------------

/// All base live classnames in `q2ClassicBaseMonsterDefinitions` order.
pub fn base_live_classnames() -> Vec<&'static str> {
    q2_classic_base_monster_definitions()
        .into_iter()
        .map(|d| d.classname as &'static str)
        .collect()
}

/// Whether `classname` is one of the 20 base live species.
pub fn is_live_species(classname: &str) -> bool {
    base_live_classnames().contains(&classname)
}

/// Executable registration rows: `(classname, kind, initial_move)`.
/// The host registers these as foundation definitions and installs the
/// live dispatch tables (`stand/walk/run/attack/pain/die/sight` below)
/// as the runnable body for each `Q2MonsterDefinition`.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    q2_classic_base_monster_definitions()
        .into_iter()
        .map(|d| (d.classname, d.kind, d.initial_move))
        .collect()
}

/// Convert one descriptor definition into the director's foundation
/// definition. Bounds, health, mass and locomotion are carried verbatim;
/// `has_melee`/`has_ranged` are derived from the ranged flag and melee
/// slot (matching TS `Definition`).
pub fn to_foundation(def: &Q2BaseMonsterDefinition) -> FoundationDef {
    FoundationDef {
        classname: def.classname,
        kind: def.kind,
        model: def.model,
        health: def.health,
        gib_health: def.gib_health,
        #[allow(dead_code)]
        mass: def.mass,
        bounds_min: def.bounds_min,
        bounds_max: def.bounds_max,
        scale: def.scale,
        initial_move: def.initial_move,
        has_melee: def.melee.is_some() || !def.has_ranged_attack,
        has_ranged: def.has_ranged_attack,
        blind_fire: def.blind_fire,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

/// Register all base definitions into a director (duplicate-safe: skips
/// already-registered classnames). Returns the registered classnames.
pub fn register_base_monsters(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in q2_classic_base_monster_definitions() {
        let found = to_foundation(&def);
        // Director rejects duplicates; ignore ours if the foundation
        // provider already registered the same classname.
        let _ = director.register(found);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Pure dispatch over the plan layer (callable without a host)
// ---------------------------------------------------------------------------

/// Live `stand` pure dispatch (`Definition.stand`).
pub fn dispatch_stand(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    rand: f64,
    now: f64,
) -> plan::StandPlan {
    plan::stand_plan(classname, kind, spawnflags, rand, now)
}

/// Live `walk` pure dispatch (`Definition.walk`).
pub fn dispatch_walk(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> plan::WalkPlan {
    plan::walk_plan(classname, kind, spawnflags, frame, rand)
}

/// Live `run` pure dispatch (`Definition.run`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_run(
    classname: &str,
    kind: &str,
    stand_ground: bool,
    current_move: &str,
    now: f64,
    pain_time: f64,
    has_enemy: bool,
    has_move_target: bool,
    enemy_is_player: bool,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> plan::RunPlan {
    plan::run_plan(
        classname,
        kind,
        stand_ground,
        current_move,
        now,
        pain_time,
        has_enemy,
        has_move_target,
        enemy_is_player,
        spawnflags,
        frame,
        rand,
    )
}

/// Live `attack` pure dispatch (`Definition.attack`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_attack(
    classname: &str,
    kind: &str,
    melee: bool,
    distance: f64,
    rand: f64,
    medic: bool,
    enemy_health: f64,
    spawnflags: i32,
) -> plan::AttackPlan {
    plan::attack_plan(
        classname,
        kind,
        melee,
        distance,
        rand,
        medic,
        enemy_health,
        spawnflags,
    )
}

/// Live `pain` pure dispatch (`Definition.pain`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain(
    classname: &str,
    kind: &str,
    damage: f64,
    rand: f64,
    rand2: f64,
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    skill: i32,
    frame: i32,
    velocity_z: f64,
    spawnflags: i32,
) -> plan::PainPlan {
    plan::pain_plan(
        classname, kind, damage, rand, rand2, health, max_health, now, pain_time, skill, frame,
        velocity_z, spawnflags,
    )
}

/// Live `die` pure dispatch (`Definition.die`).
pub fn dispatch_die(
    classname: &str,
    kind: &str,
    health: f64,
    gib_health: f64,
    damage: f64,
    rand: f64,
    frame: i32,
    spawnflags: i32,
) -> plan::DiePlan {
    plan::die_plan(
        classname, kind, health, gib_health, damage, rand, frame, spawnflags,
    )
}

/// Live `sight` pure dispatch (`Definition.sight`).
pub fn dispatch_sight(classname: &str, kind: &str) -> plan::SightPlan {
    plan::sight_plan(classname, kind)
}

// ---------------------------------------------------------------------------
// Host-bound live execution (director + host trait), mirroring
// `q2_missionpack_live_ai` think handlers. Each function is a runnable
// definition body: it draws host randomness, consults the plan layer for
// the move/sound, then applies the result through the director/host seam.
// ---------------------------------------------------------------------------

fn live_state(director: &Q2MonsterDirector, actor: u32) -> Option<(String, String, i32)> {
    director
        .get(actor)
        .map(|m| (m.classname.clone(), m.kind.clone(), m.spawnflags))
}

/// Executable `stand`: plan move + insane standGround + actor frame.
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags) = live_state(director, actor)?;
    let rand = host.random();
    let now = host.now();
    let plan = dispatch_stand(&classname, &kind, spawnflags, rand, now);
    director.set_move(actor, plan.move_name);
    if plan.set_stand_ground {
        if let Some(m) = director.get_mut(actor) {
            m.stand_ground = true;
        }
    }
    if let Some(frame) = plan.frame {
        if let Some(m) = director.get_mut(actor) {
            m.frame = frame;
        }
    }
    Some(plan.move_name)
}

/// Executable `walk`: plan move.
pub fn execute_walk(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags, frame) = {
        let m = director.get(actor)?;
        (m.classname.clone(), m.kind.clone(), m.spawnflags, m.frame)
    };
    let rand = host.random();
    let plan = dispatch_walk(&classname, &kind, spawnflags, frame, rand);
    director.set_move(actor, plan.move_name);
    Some(plan.move_name)
}

/// Executable `run`: plan move + tank brutal stamp.
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (
        classname,
        kind,
        stand_ground,
        current,
        spawnflags,
        frame,
        now,
        pain_time,
        has_enemy,
        has_target,
        enemy_is_player,
    ) = {
        let m = director.get(actor)?;
        let enemy_is_player = m.enemy.map(|e| host.is_player(e)).unwrap_or(false);
        (
            m.classname.clone(),
            m.kind.clone(),
            m.stand_ground,
            m.current_move.name.clone(),
            m.spawnflags,
            m.frame,
            host.now(),
            m.pain_time,
            m.enemy.is_some(),
            m.move_target.is_some(),
            enemy_is_player,
        )
    };
    let rand = host.random();
    let plan = dispatch_run(
        &classname,
        &kind,
        stand_ground,
        &current,
        now,
        pain_time,
        has_enemy,
        has_target,
        enemy_is_player,
        spawnflags,
        frame,
        rand,
    );
    if let Some(brutal) = plan.set_brutal {
        if let Some(m) = director.get_mut(actor) {
            m.brutal = brutal;
        }
    }
    // Medic `run` first tries to acquire a patient (`acquire(ctx, true)`);
    // on success TS `foundTarget` hunts, whose `run` re-entry lands on the
    // same stand/run move applied below.
    if kind == "medic" {
        let is_medic = director.get(actor).map(|m| m.medic).unwrap_or(false);
        if !is_medic {
            let _ = medic_acquire(director, actor, host, true);
        }
    }
    director.set_move(actor, plan.move_name);
    Some(plan.move_name)
}

/// Live combat inputs for `attack` (distance / melee / medic / health).
struct AttackInputs {
    distance: f64,
    melee: bool,
    medic: bool,
    enemy_health: f64,
}

fn attack_inputs(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<AttackInputs> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let origin = host.origin(actor);
    let e_origin = host.origin(enemy);
    let dx = e_origin[0] - origin[0];
    let dy = e_origin[1] - origin[1];
    let dz = e_origin[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    Some(AttackInputs {
        distance,
        melee: distance < plan::BOSS_MELEE,
        medic: m.medic,
        enemy_health: host.health(enemy),
    })
}

/// Executable `attack`: plan move + sound + pause/pain/blind stamps.
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    execute_attack_mode(director, actor, host, None)
}

/// Executable `melee` (`Definition.melee` where distinct from `attack`:
/// berserk/brain share the attack closure; chick/floater/flyer/gladiator/
/// mutant select their melee move through the same plan).
pub fn execute_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    execute_attack_mode(director, actor, host, Some(true))
}

fn execute_attack_mode(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    melee_override: Option<bool>,
) -> Option<&'static str> {
    let (classname, kind, spawnflags) = live_state(director, actor)?;
    let inputs = attack_inputs(director, actor, &*host)?;
    let rand = host.random();
    let plan = dispatch_attack(
        &classname,
        &kind,
        melee_override.unwrap_or(inputs.melee),
        inputs.distance,
        rand,
        inputs.medic,
        inputs.enemy_health,
        spawnflags,
    );
    if let Some(sound) = plan.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(loop_sound) = plan.loop_sound {
        host.emit_sound(actor, loop_sound);
    }
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
    }
    if let Some(pause) = plan.pause_seconds {
        if let Some(m) = director.get_mut(actor) {
            m.pause_time = host.now() + pause;
        }
    }
    if let Some(stamp) = plan.pain_stamp_seconds {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = host.now() + stamp;
        }
    }
    if plan.blind_fire {
        if let Some(m) = director.get_mut(actor) {
            m.attack_state = AttackState::Blind;
        }
    }
    if plan.clear_brutal {
        if let Some(m) = director.get_mut(actor) {
            m.brutal = false;
        }
    }
    plan.move_name
}

/// Executable `pain`: plan move + sound + pain/skin stamps.
pub fn execute_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags, frame, velocity_z, health, max_health, pain_time, now, skill) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            m.spawnflags,
            m.frame,
            host.velocity(actor)[2],
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            host.skill(),
        )
    };
    let rand = host.random();
    let rand2 = host.random();
    let plan = dispatch_pain(
        &classname, &kind, damage, rand, rand2, health, max_health, now, pain_time, skill, frame,
        velocity_z, spawnflags,
    );
    if plan.skin {
        if let Some(m) = director.get_mut(actor) {
            // TS `damagedSkin` stamps skin|=1; the director carries health
            // so the host skin seam is the visible effect.
            host.set_skin(actor, 1);
            let _ = m;
        }
    }
    if plan.update_pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = now + 3.0;
        }
    }
    if let Some(sound) = plan.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
        Some(mv)
    } else {
        None
    }
}

/// Executable `die`: plan gib/explode/move + sound + death stamps.
pub fn execute_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    // GIB / explode are host-owned; the plan selects the move/sound and the
    // death stamps the director carries.
    let (classname, kind, health, gib_health, frame, spawnflags) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            host.health(actor),
            m.gib_health,
            m.frame,
            m.spawnflags,
        )
    };
    let rand = host.random();
    let plan = dispatch_die(
        &classname, &kind, health, gib_health, damage, rand, frame, spawnflags,
    );
    if let Some(sound) = plan.sound {
        host.emit_sound(actor, sound);
    }
    if plan.explode {
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    if plan.gib {
        // Standard gibs via director helpers; origin/velocity from host.
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rand3 = [host.random(), host.random(), host.random()];
        let plans = crate::q2_monster_director::die_gib_plans(
            &classname,
            &kind,
            origin,
            bmin,
            bmax,
            vel,
            damage,
            host.edition_rerelease(),
            rand3,
        );
        for p in plans {
            host.spawn_gib(&p);
        }
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
    }
    if let Some(can) = plan.can_take_damage {
        let _ = can; // host trait seam `set_can_damage` is the visible effect
        host.set_can_damage(actor, can);
    }
    if plan.zero_count {
        host.set_count(actor, 0);
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    plan.move_name
}

/// Executable `sight`: sound or makron move (plan-selected).
pub fn execute_sight(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind) = {
        let m = director.get(actor)?;
        (m.classname.clone(), m.kind.clone())
    };
    let _ = host;
    match dispatch_sight(&classname, &kind) {
        plan::SightPlan::Sound(sound) => {
            host.emit_sound(actor, sound);
            None
        }
        plan::SightPlan::Move(mv) => {
            director.set_move(actor, mv);
            Some(mv)
        }
        plan::SightPlan::None => None,
    }
}

/// Medic patient scan + acquire (`medic.ts` `patient`/`acquire`): nearby
/// dead, unowned, non-good-guy monsters with server flag 4, no pending
/// think and a clear sight trace; the highest max-health wins. Stamps
/// `old_enemy` (when preserving), `enemy` and the medic flag; the TS
/// `target.owner` write and `foundTarget` hunt stay with the caller/host.
pub fn medic_acquire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
    preserve_enemy: bool,
) -> Option<u32> {
    let origin = host.origin(actor);
    let eye = [origin[0], origin[1], origin[2] + host.view_height(actor)];
    let mut candidates: Vec<u32> = Vec::new();
    let mut healths: Vec<f64> = Vec::new();
    for cand in host.nearby(origin, crate::q2_monster_ai::MEDIC_SENSE_RADIUS) {
        if cand == actor || host.server_flags(cand) & 4 == 0 {
            continue;
        }
        if director.get(cand).map(|m| m.good_guy).unwrap_or(false) {
            continue;
        }
        if host.owner_of(cand).is_some() || host.health(cand) > 0.0 || host.pending_think(cand) {
            continue;
        }
        let trace = host.trace_visible(eye, exec_eye(host, cand), actor, 1 | 2 | 8 | 16);
        if trace.fraction != 1.0 && trace.hit_actor != Some(cand) {
            continue;
        }
        candidates.push(cand);
        healths.push(host.max_health_of(cand));
    }
    let pick = plan::medic_pick_patient(&healths)?;
    let target = candidates[pick];
    if let Some(m) = director.get_mut(actor) {
        if preserve_enemy {
            m.old_enemy = m.enemy;
        }
        m.enemy = Some(target);
        m.medic = true;
    }
    Some(target)
}

/// Executable `search` (`Definition.search`): species search sound; the
/// medic also acquires a patient when it kept no old enemy. Returns the
/// emitted sound path.
pub fn execute_search(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (kind, old_enemy) = {
        let m = director.get(actor)?;
        (m.kind.clone(), m.old_enemy)
    };
    let sound: Option<&'static str> = match kind.as_str() {
        "berserk" => Some("berserk/bersrch1.wav"),
        "brain" => Some("brain/brnsrch1.wav"),
        "boss2" => {
            if host.random() < 0.5 {
                Some("bosshovr/bhvunqv1.wav")
            } else {
                None
            }
        }
        "gladiator" => Some("gladiator/gldsrch1.wav"),
        "gunner" => Some("gunner/gunsrch1.wav"),
        "hover" => Some(if host.random() < 0.5 {
            "hover/hovsrch1.wav"
        } else {
            "hover/hovsrch2.wav"
        }),
        "jorg" => {
            let r = host.random();
            Some(if r <= 0.3 {
                "boss3/bs3srch1.wav"
            } else if r <= 0.6 {
                "boss3/bs3srch2.wav"
            } else {
                "boss3/bs3srch3.wav"
            })
        }
        "medic" => Some("medic/medsrch1.wav"),
        "mutant" => Some("mutant/mutsrch1.wav"),
        "supertank" => Some(if host.random() < 0.5 {
            "bosstank/btkunqv1.wav"
        } else {
            "bosstank/btkunqv2.wav"
        }),
        _ => None,
    };
    if let Some(path) = sound {
        host.emit_sound(actor, path);
    }
    if kind == "medic"
        && old_enemy.is_none()
        && medic_acquire(director, actor, &*host, true).is_some()
    {
        director.hunt_target(actor, host);
    }
    sound
}

/// Executable `idle` (`Definition.idle`): species idle sound and/or move;
/// the medic sounds and acquires without preserving its enemy. Returns
/// the move entered, when the closure sets one.
pub fn execute_idle(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let kind = director.get(actor)?.kind.clone();
    match kind.as_str() {
        "brain" => {
            host.emit_sound(actor, "brain/brnlens1.wav");
            director.set_move(actor, "brain_move_idle");
            Some("brain_move_idle")
        }
        "floater" => {
            host.emit_sound(actor, "floater/fltidle1.wav");
            None
        }
        "flyer" => {
            host.emit_sound(actor, "flyer/flysrch1.wav");
            None
        }
        "gladiator" => {
            host.emit_sound(actor, "gladiator/gldidle1.wav");
            None
        }
        "medic" => {
            host.emit_sound(actor, "medic/idle.wav");
            if medic_acquire(director, actor, &*host, false).is_some() {
                director.hunt_target(actor, host);
            }
            None
        }
        "mutant" => {
            director.set_move(actor, "mutant_move_idle");
            host.emit_sound(actor, "mutant/mutidle1.wav");
            Some("mutant_move_idle")
        }
        "parasite" => {
            director.set_move(actor, "parasite_move_start_fidget");
            Some("parasite_move_start_fidget")
        }
        "tank" => {
            host.emit_sound(actor, "tank/tnkidle1.wav");
            None
        }
        _ => None,
    }
}

/// Executable `dodge` (`Definition.dodge` for brain/chick/gunner/medic):
/// a 0.25 gate adopts the attacker as enemy when none is set and enters
/// the species duck move; the brain also holds until `now + eta + 0.5`.
pub fn execute_dodge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: u32,
    eta: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let kind = director.get(actor)?.kind.clone();
    let mv: &'static str = match kind.as_str() {
        "brain" => {
            if !plan::brain_dodge(host.random()) {
                return None;
            }
            if let Some(m) = director.get_mut(actor) {
                m.pause_time = host.now() + eta + 0.5;
            }
            "brain_move_duck"
        }
        "chick" => {
            if !plan::chick_dodge(host.random()) {
                return None;
            }
            "chick_move_duck"
        }
        "gunner" => {
            if !plan::brain_dodge(host.random()) {
                return None;
            }
            "gunner_move_duck"
        }
        "medic" => {
            if !plan::brain_dodge(host.random()) {
                return None;
            }
            "medic_move_duck"
        }
        _ => return None,
    };
    if let Some(m) = director.get_mut(actor) {
        if m.enemy.is_none() {
            m.enemy = Some(attacker);
        }
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable `checkAttack` (`Definition.checkAttack`): the medic in
/// cable mode attacks at once; boss2/jorg/makron run `bossCheckAttack`
/// and the mutant its z-overlap gate through the director kernel, every
/// other species the default perception check. Returns the TS boolean.
pub fn execute_check_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let (kind, medic, enemy) = match director.get(actor) {
        Some(m) => (m.kind.clone(), m.medic, m.enemy),
        None => return false,
    };
    if kind == "medic" && medic {
        let _ = execute_attack(director, actor, host);
        return true;
    }
    let Some(e) = enemy else {
        return false;
    };
    let distance = exec_len(exec_sub(host.origin(e), host.origin(actor)));
    let state = director.check_attack(actor, distance, host);
    matches!(state, AttackState::Melee | AttackState::Missile)
}

/// Executable `*_dead` (`finishCorpse` and species variants): stamps the
/// corpse bounds on the live row. The hover arms its 15 s dead-think
/// deadline, the mutant runs `flyCheck`, and crossed insane keep their
/// bounds. Motion/link/cancel stay host-side. Returns false when the
/// actor is not a live base monster.
pub fn execute_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let (kind, spawnflags) = match director.get(actor) {
        Some(m) => (m.kind.clone(), m.spawnflags),
        None => return false,
    };
    let bounds: Option<([f64; 3], [f64; 3])> = match kind.as_str() {
        "boss2" => Some(([-56.0, -56.0, 0.0], [56.0, 56.0, 80.0])),
        "chick" => Some(([-16.0, -16.0, 0.0], [16.0, 16.0, 16.0])),
        "makron" | "supertank" => Some(([-60.0, -60.0, 0.0], [60.0, 60.0, 72.0])),
        "tank" => Some(([-16.0, -16.0, -16.0], [16.0, 16.0, 0.0])),
        "insane" if spawnflags & 8 != 0 => None,
        _ => Some((plan::CORPSE_BOUNDS_MIN, plan::CORPSE_BOUNDS_MAX)),
    };
    if let Some((bmin, bmax)) = bounds {
        if let Some(m) = director.get_mut(actor) {
            m.bounds_min = bmin;
            m.bounds_max = bmax;
            m.dead = true;
        }
    }
    match kind.as_str() {
        "hover" => {
            if let Some(m) = director.get_mut(actor) {
                m.timestamp = host.now() + crate::q2_monster_ai::HOVER_DEATH_LEAD;
            }
        }
        "mutant" => {
            let _ = director.fly_check(actor, host);
        }
        _ => {}
    }
    true
}

/// Hover corpse think (`hover_deadthink`): airborne corpses wait until
/// grounded or the deadline passes, then explode (effect + removal are
/// host-owned; the row is stamped dead/gibbed). Returns true when the
/// corpse exploded this call.
pub fn execute_hover_dead_think(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let timestamp = match director.get(actor) {
        Some(m) => m.timestamp,
        None => return false,
    };
    if !host.is_grounded(actor) && host.now() < timestamp {
        return false;
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
        m.gibbed = true;
    }
    true
}

/// Makron torso think frame (`makronTorsoThink`): `frame++`, wrapping at
/// 365 back to 346 (365 itself is never shown).
pub fn makron_torso_think_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next >= crate::q2_monster_ai::MAKRON_TORSO_LAST {
        crate::q2_monster_ai::MAKRON_TORSO_FIRST
    } else {
        next
    }
}

// ---------------------------------------------------------------------------
// Frame-action execution (base `q2_base_frames` tables, director + host).
// Mirrors `q2_missionpack_live_ai` `execute_action`: `move:`/`sound:`
// prefixes are applied directly, custom callbacks become shot plans the
// host fires through its weapon seams.
// ---------------------------------------------------------------------------

/// Base frame-table stem for a classname (see `base_table_for`).
pub fn exec_table_for(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some("berserk"),
        "monster_brain" => Some("brain"),
        "monster_chick" => Some("chick"),
        "monster_flipper" => Some("flipper"),
        "monster_floater" => Some("float"),
        "monster_flyer" => Some("flyer"),
        "monster_gladiator" => Some("gladiator"),
        "monster_gunner" => Some("gunner"),
        "monster_hover" => Some("hover"),
        "monster_medic" => Some("medic"),
        "monster_mutant" => Some("mutant"),
        "monster_parasite" => Some("parasite"),
        "monster_supertank" => Some("supertank"),
        "monster_tank" | "monster_tank_commander" => Some("tank"),
        "monster_boss2" => Some("boss2"),
        "monster_jorg" => Some("boss31"),
        "monster_makron" => Some("boss32"),
        "misc_actor" => Some("actor"),
        "misc_insane" => Some("insane"),
        _ => None,
    }
}

/// Resolve a move to its generated frame table (base only).
pub fn exec_move(classname: &str, move_name: &str) -> Option<&'static Q2Move> {
    let table = exec_table_for(classname)?;
    base_move(table, move_name)
}

/// The frame `Action::Name` callbacks for one move frame, in order.
pub fn frame_actions(classname: &str, move_name: &str, frame: i32) -> Vec<&'static str> {
    let Some(m) = exec_move(classname, move_name) else {
        return Vec::new();
    };
    let idx = (frame - m.first).clamp(0, (m.frames.len() as i32 - 1).max(0)) as usize;
    match m.frames.get(idx) {
        Some(f) => f
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Name(n) => Some(*n),
                Action::NextFrame(_) => None,
            })
            .collect(),
        None => Vec::new(),
    }
}

/// One shot decided or fired by a base frame action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotPlan {
    pub kind: &'static str,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
    pub radius: f64,
    pub radius_damage: f64,
    pub kick: f64,
    pub enemy: Option<u32>,
}

impl ShotPlan {
    pub fn plan(kind: &'static str, start: [f64; 3], direction: [f64; 3]) -> Self {
        ShotPlan {
            kind,
            start,
            direction,
            damage: 0.0,
            speed: 0.0,
            effects: 0,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 0.0,
            enemy: None,
        }
    }
}

/// Result of executing one base frame action.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ActionOutcome {
    pub next_move: Option<&'static str>,
    pub shots: Vec<ShotPlan>,
    pub sound: Option<&'static str>,
    pub next_frame: Option<i32>,
    pub note: Option<&'static str>,
}

fn exec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn exec_len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn exec_normalize(a: [f64; 3]) -> [f64; 3] {
    let l = exec_len(a);
    if l < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}
fn exec_yaw_vectors(yaw_deg: f64) -> ([f64; 3], [f64; 3]) {
    let rad = yaw_deg.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    ([c, s, 0.0], [s, -c, 0.0])
}
fn exec_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
    let o = host.origin(enemy);
    [
        o[0],
        o[1],
        o[2] + if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        },
    ]
}

#[derive(Clone, Debug)]
struct ExecState {
    classname: String,
    #[allow(dead_code)]
    kind: String,
    #[allow(dead_code)]
    frame: i32,
    move_name: String,
    enemy: Option<u32>,
    #[allow(dead_code)]
    mass: f64,
    spawnflags: i32,
    stand_ground: bool,
    pause_time: f64,
    ducked: bool,
    attack_finished: f64,
}

fn exec_state(director: &Q2MonsterDirector, actor: u32) -> Option<ExecState> {
    director.get(actor).map(|m| ExecState {
        classname: m.classname.clone(),
        kind: m.kind.clone(),
        frame: m.frame,
        move_name: m.current_move.name.clone(),
        enemy: m.enemy,
        mass: m.mass,
        spawnflags: m.spawnflags,
        stand_ground: m.stand_ground,
        pause_time: m.pause_time,
        ducked: m.ducked,
        attack_finished: m.attack_finished,
    })
}

/// Model-frame index for a named frame in the species frame map
/// (`mutantFrame.stand155` etc. in the TS tables).
fn frame_index(classname: &str, name: &str) -> Option<i32> {
    let map: &[(&str, i32)] = match classname {
        "monster_floater" => FLOAT_FRAME_MAP,
        "monster_flyer" => FLYER_FRAME_MAP,
        "monster_gunner" => GUNNER_FRAME_MAP,
        "monster_hover" => HOVER_FRAME_MAP,
        "misc_insane" => INSANE_FRAME_MAP,
        "monster_medic" => MEDIC_FRAME_MAP,
        "monster_mutant" => MUTANT_FRAME_MAP,
        "monster_parasite" => PARASITE_FRAME_MAP,
        _ => return None,
    };
    map.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// TS `aliveEnemy`: an enemy body exists and its health is above zero.
fn exec_alive_enemy(st: &ExecState, host: &dyn Q2MonsterHost) -> bool {
    st.enemy.map(|e| host.health(e) > 0.0).unwrap_or(false)
}

/// TS `visible`: shot-mask trace from the actor reaches the enemy eye.
fn exec_visible_enemy(st: &ExecState, actor: u32, host: &dyn Q2MonsterHost) -> bool {
    st.enemy
        .map(|e| {
            host.trace_visible(host.origin(actor), exec_eye(host, e), actor, 1 | 2 | 8 | 16)
                .fraction
                == 1.0
        })
        .unwrap_or(false)
}

/// TS `targetDistance`: origin distance to the enemy (0 without one).
fn exec_enemy_distance(st: &ExecState, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
    st.enemy
        .map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor))))
        .unwrap_or(0.0)
}

/// Emit a TS `sound(...)` callback through the host and record it.
fn exec_sound(
    host: &mut dyn Q2MonsterHost,
    actor: u32,
    out: &mut ActionOutcome,
    path: &'static str,
) {
    host.emit_sound(actor, path);
    out.sound = Some(path);
}

/// Apply a TS `move(...)` / `context.setMove(name)` callback.
fn exec_set_move(
    director: &mut Q2MonsterDirector,
    actor: u32,
    out: &mut ActionOutcome,
    name: &'static str,
) {
    director.set_move(actor, name);
    out.next_move = Some(name);
}

/// Push a TS `fireHit` melee plan toward the enemy eye (no enemy, no hit).
fn exec_hit(
    host: &dyn Q2MonsterHost,
    actor: u32,
    st: &ExecState,
    out: &mut ActionOutcome,
    damage: f64,
    kick: f64,
) {
    if let Some(e) = st.enemy {
        let start = host.origin(actor);
        let dir = exec_normalize(exec_sub(exec_eye(host, e), start));
        out.shots.push(ShotPlan {
            kind: "hit",
            start,
            direction: dir,
            damage,
            speed: 0.0,
            effects: 0,
            radius: 0.0,
            radius_damage: 0.0,
            kick,
            enemy: Some(e),
        });
    }
}

/// Gunner `grenade` (`forwardShot` + `fireGrenade(50, 600, 2.5, 90)`):
/// straight along the body yaw from the origin.
fn exec_gunner_grenade(
    host: &dyn Q2MonsterHost,
    actor: u32,
    st: &ExecState,
    out: &mut ActionOutcome,
) {
    let (fwd, _) = exec_yaw_vectors(host.body_yaw(actor));
    out.shots.push(ShotPlan {
        kind: "grenade",
        start: host.origin(actor),
        direction: fwd,
        damage: 50.0,
        speed: 600.0,
        effects: 0,
        radius: 90.0,
        radius_damage: 50.0,
        kick: 0.0,
        enemy: st.enemy,
    });
}

/// TS `shot(context, flash, lead)` (`common.ts`): muzzle-projected
/// start plus the direction to the lead-predicted enemy eye
/// (`eye + velocity * lead`); `None` without an enemy. The flash
/// offset comes from the edition muzzle table, projected at the
/// body yaw (the yaw-only `project_flash`, as in
/// `soldier_fire_start`).
fn exec_shot(
    host: &dyn Q2MonsterHost,
    actor: u32,
    enemy: Option<u32>,
    flash: i32,
    lead: f64,
) -> Option<([f64; 3], [f64; 3])> {
    let e = enemy?;
    let offset =
        crate::q2_foundation_muzzle::muzzle_offset(host.edition_rerelease(), flash as usize)
            .map(|m| [m.0, m.1, m.2])
            .unwrap_or([0.0, 0.0, 0.0]);
    let start =
        crate::q2_monster_director::project_flash(host.origin(actor), host.body_yaw(actor), offset);
    let eye = exec_eye(host, e);
    let vel = host.velocity(e);
    let target = [
        eye[0] + vel[0] * lead,
        eye[1] + vel[1] * lead,
        eye[2] + vel[2] * lead,
    ];
    let direction = exec_normalize(exec_sub(target, start));
    Some((start, direction))
}

/// Execute one named base frame action over the director + host trait.
/// `move:` sets the move, `sound:` emits the sound; other callbacks
/// produce host-remainder shot plans (hit/rocket/blaster/bullet/rail)
/// with speeds/damage matching the TS fire calls. Unknown actions keep
/// the move (note recorded).
pub fn execute_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    action: &str,
) -> ActionOutcome {
    let Some(st) = exec_state(director, actor) else {
        return ActionOutcome::default();
    };
    let mut out = ActionOutcome::default();
    // Descriptor prefixes (`move(name)` / `sound(path)` in TS).
    if let Some(mv) = action.strip_prefix("move:") {
        // Resolve through the real table when known; otherwise record.
        // The move name is already a static table entry when known, so
        // only the director seam needs the borrowed name.
        if let Some(ent) = exec_move(&st.classname, mv) {
            let _ = ent;
            let name = ent.name;
            director.set_move(actor, name);
            out.next_move = Some(name);
        } else {
            director.set_move(actor, mv);
            out.note = Some("base frame move");
            // mv borrows `action` (not static); record via note and keep
            // next_move None so the director's set_move already applied.
            out.note = Some("base frame move");
        }
        return out;
    }
    if let Some(path) = action.strip_prefix("sound:") {
        host.emit_sound(actor, path);
        out.sound = Some("sound");
        return out;
    }
    // Custom base callbacks.
    match action {
        // Melee hits -> hit plans (damage from q2_monster_ai).
        "berserk_attack_spike" => {
            let dmg = crate::q2_monster_ai::berserk_spike_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 400.0,
                    enemy: Some(e),
                });
            }
        }
        "berserk_attack_club" => {
            let dmg = crate::q2_monster_ai::berserk_club_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 400.0,
                    enemy: Some(e),
                });
            }
        }
        "brain_hit_right" | "brain_hit_left" => {
            let dmg = crate::q2_monster_ai::brain_melee_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                host.emit_sound(actor, "brain/melee3.wav");
                out.sound = Some("brain/melee3.wav");
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 40.0,
                    enemy: Some(e),
                });
            }
        }
        "ChickSlash" => {
            let dmg = crate::q2_monster_ai::chick_slash_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                host.emit_sound(actor, "chick/chkatck3.wav");
                out.sound = Some("chick/chkatck3.wav");
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 100.0,
                    enemy: Some(e),
                });
            }
        }
        "flipper_bite" => {
            let dmg = crate::q2_monster_ai::FLIPPER_BITE_DAMAGE;
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "flyer_slash_left" | "flyer_slash_right" => {
            let dmg = crate::q2_monster_ai::FLYER_SLASH_DAMAGE;
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                host.emit_sound(actor, "flyer/flyatck2.wav");
                out.sound = Some("flyer/flyatck2.wav");
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "GaldiatorMelee" => {
            let dmg = crate::q2_monster_ai::gladiator_melee_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                host.emit_sound(actor, "gladiator/melee2.wav");
                out.sound = Some("gladiator/melee2.wav");
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: dmg as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 300.0,
                    enemy: Some(e),
                });
            } else {
                host.emit_sound(actor, "gladiator/melee3.wav");
                out.sound = Some("gladiator/melee3.wav");
            }
        }
        "parasite_drain_attack" => {
            // TS `parasite_drain_attack`: reach (256 / 30 deg, origin or
            // top/bottom probe) plus a shot trace that must hit the enemy.
            if let Some(e) = st.enemy {
                let start = crate::q2_monster_director::project_flash(
                    host.origin(actor),
                    host.body_yaw(actor),
                    [24.0, 0.0, 6.0],
                );
                let end = host.origin(e);
                let (e_min, e_max) = host.bounds(e);
                let top = [end[0], end[1], end[2] + e_max[2] - 8.0];
                let bottom = [end[0], end[1], end[2] + e_min[2] + 8.0];
                let reachable = crate::q2_monster_ai::parasite_drain_reachable(start, end)
                    || crate::q2_monster_ai::parasite_drain_reachable(start, top)
                    || crate::q2_monster_ai::parasite_drain_reachable(start, bottom);
                if reachable
                    && host
                        .trace_visible(start, end, actor, 1 | 2 | 8 | 16)
                        .hit_actor
                        == Some(e)
                {
                    let first = frame_index(&st.classname, "drain03") == Some(st.frame);
                    if first {
                        host.emit_sound(e, "parasite/paratck2.wav");
                    } else if frame_index(&st.classname, "drain04") == Some(st.frame) {
                        exec_sound(host, actor, &mut out, "parasite/paratck3.wav");
                    }
                    out.shots.push(ShotPlan {
                        kind: "drain",
                        start,
                        direction: exec_normalize(exec_sub(end, start)),
                        damage: plan::parasite_drain_damage(first) as f64,
                        speed: 0.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        // Ranged / projectile families -> beam/bullet/rocket plans.
        "ChickRocket" | "TankRocket" | "supertankRocket" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "rocket",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 70.0,
                    radius_damage: 50.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "Boss2Rocket" => {
            // TS 4-barrel salvo (flashes 78-81), lead 0.
            for flash in [78, 79, 80, 81] {
                let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, flash, 0.0) else {
                    break;
                };
                host.emit_muzzleflash(actor, flash as usize, start, dir);
                out.shots.push(ShotPlan {
                    kind: "rocket",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 70.0,
                    radius_damage: 50.0,
                    kick: 0.0,
                    enemy: st.enemy,
                });
            }
        }
        "floater_fire_blaster" => {
            let effects = if st.frame == 34 || st.frame == 37 {
                64
            } else {
                0
            };
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, 82, 0.0) {
                host.emit_muzzleflash(actor, 82, start, dir);
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: 1.0,
                    speed: 1000.0,
                    effects,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: st.enemy,
                });
            }
        }
        "hover_fire_blaster" => {
            let effects = if st.frame == 200 { 64 } else { 0 };
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, 62, 0.0) {
                host.emit_muzzleflash(actor, 62, start, dir);
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: 1.0,
                    speed: 1000.0,
                    effects,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: st.enemy,
                });
            }
        }
        "flyer_fireleft" | "flyer_fireright" => {
            let flash = if action == "flyer_fireleft" { 58 } else { 59 };
            let effects = if st.frame == 82 || st.frame == 85 || st.frame == 88 {
                64
            } else {
                0
            };
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, flash, 0.0) {
                host.emit_muzzleflash(actor, flash as usize, start, dir);
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: 1.0,
                    speed: 1000.0,
                    effects,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: st.enemy,
                });
            }
        }
        "jorg_firebullet" => {
            for flash in [120, 126] {
                let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, flash, -0.2) else {
                    break;
                };
                host.emit_muzzleflash(actor, flash as usize, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 6.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 500.0,
                    kick: 4.0,
                    enemy: st.enemy,
                });
            }
        }
        "GunnerFire" => {
            let flash = 45 + (st.frame.clamp(0, 7) % 8);
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, flash, -0.2) {
                host.emit_muzzleflash(actor, flash as usize, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 3.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 500.0,
                    kick: 4.0,
                    enemy: st.enemy,
                });
            }
        }
        "TankBlaster" | "medic_fire_blaster" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dmg = if action == "TankBlaster" { 30.0 } else { 15.0 };
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: dmg,
                    speed: 1000.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "jorgBFG" => {
            host.emit_sound(actor, "boss3/bs3atck2.wav");
            out.sound = Some("boss3/bs3atck2.wav");
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, 132, 0.0) {
                host.emit_muzzleflash(actor, 132, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bfg",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 200.0,
                    radius_damage: 0.0,
                    kick: 100.0,
                    enemy: st.enemy,
                });
            }
        }
        "makronBFG" => {
            host.emit_sound(actor, "makron/bfg_fire.wav");
            out.sound = Some("makron/bfg_fire.wav");
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, 101, 0.0) {
                host.emit_muzzleflash(actor, 101, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bfg",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 300.0,
                    radius_damage: 0.0,
                    kick: 100.0,
                    enemy: st.enemy,
                });
            }
        }
        "MakronHyperblaster" => {
            let flash = (102 + (st.frame - 213).clamp(0, 16)) as usize;
            let offset =
                crate::q2_foundation_muzzle::muzzle_offset(host.edition_rerelease(), flash)
                    .map(|m| [m.0, m.1, m.2])
                    .unwrap_or([0.0, 0.0, 0.0]);
            let base_yaw = host.body_yaw(actor);
            let start =
                crate::q2_monster_director::project_flash(host.origin(actor), base_yaw, offset);
            let pitch_rad = if let Some(e) = st.enemy {
                let diff = exec_sub(exec_eye(&*host, e), start);
                let horiz = (diff[0] * diff[0] + diff[1] * diff[1]).sqrt();
                (-diff[2]).atan2(horiz)
            } else {
                0.0
            };
            let sweep_yaw = if st.frame <= 221 {
                base_yaw - 10.0 * (st.frame - 221) as f64
            } else {
                base_yaw + 10.0 * (st.frame - 229) as f64
            };
            let yaw_rad = sweep_yaw.to_radians();
            let dir = [
                pitch_rad.cos() * yaw_rad.cos(),
                pitch_rad.cos() * yaw_rad.sin(),
                -pitch_rad.sin(),
            ];
            host.emit_muzzleflash(actor, 102, start, dir);
            out.shots.push(ShotPlan {
                kind: "blaster",
                start,
                direction: dir,
                damage: 15.0,
                speed: 1000.0,
                effects: 8,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: st.enemy,
            });
        }
        "MakronRailgun" | "GladiatorGun" => {
            let flash = if action == "MakronRailgun" { 119 } else { 61 };
            let offset =
                crate::q2_foundation_muzzle::muzzle_offset(host.edition_rerelease(), flash)
                    .map(|m| [m.0, m.1, m.2])
                    .unwrap_or([0.0, 0.0, 0.0]);
            let start = crate::q2_monster_director::project_flash(
                host.origin(actor),
                host.body_yaw(actor),
                offset,
            );
            let saved = director
                .get(actor)
                .map(|m| m.last_sighting)
                .unwrap_or([0.0, 0.0, 0.0]);
            let has_saved = saved[0] != 0.0 || saved[1] != 0.0 || saved[2] != 0.0;
            let target = if has_saved {
                Some(saved)
            } else {
                st.enemy.map(|e| exec_eye(&*host, e))
            };
            if let Some(pos1) = target {
                let dir = exec_normalize(exec_sub(pos1, start));
                host.emit_muzzleflash(actor, flash, start, dir);
                out.shots.push(ShotPlan {
                    kind: "rail",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 100.0,
                    enemy: st.enemy,
                });
            }
        }
        "TankMachineGun" | "supertankMachineGun" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 6.0,
                    speed: 900.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "Boss2MachineGun" => {
            // TS dual barrels (flashes 73/133), lead -0.2, bullet 6/4
            // with classic spread 300/500 (`speed`/`radius_damage` carry
            // the horizontal/vertical spread for hitscan plans).
            for flash in [73, 133] {
                let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, flash, -0.2) else {
                    break;
                };
                host.emit_muzzleflash(actor, flash as usize, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 6.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 500.0,
                    kick: 4.0,
                    enemy: st.enemy,
                });
            }
        }
        "actor_fire" => {
            if let Some((start, dir)) = exec_shot(&*host, actor, st.enemy, 63, -0.2) {
                host.emit_muzzleflash(actor, 63, start, dir);
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 3.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 4.0,
                    enemy: st.enemy,
                });
            }
            if let Some(m) = director.get_mut(actor) {
                m.hold_frame = host.now() < st.pause_time;
            }
        }
        // Move / sound families that are also descriptor moves.
        "boss2_attack_mg" => {
            director.set_move(actor, "boss2_move_attack_mg");
            out.next_move = Some("boss2_move_attack_mg");
        }
        "boss2_reattack_mg" => {
            let front = st
                .enemy
                .map(|e| {
                    let (fwd, _) = exec_yaw_vectors(host.body_yaw(actor));
                    let dir = exec_sub(host.origin(e), host.origin(actor));
                    dir[0] * fwd[0] + dir[1] * fwd[1] + dir[2] * fwd[2] > 0.0
                })
                .unwrap_or(false);
            exec_set_move(
                director,
                actor,
                &mut out,
                if plan::boss2_reattack_mg(front, host.random()) {
                    "boss2_move_attack_mg"
                } else {
                    "boss2_move_attack_post_mg"
                },
            );
        }
        "jorg_reattack1" => {
            let visible = exec_visible_enemy(&st, actor, &*host);
            exec_set_move(
                director,
                actor,
                &mut out,
                if plan::jorg_reattack(visible, host.random()) {
                    "jorg_move_attack1"
                } else {
                    "jorg_move_end_attack1"
                },
            );
        }
        "tank_reattack_blaster" => {
            let go = plan::tank_reattack_blaster(
                host.skill(),
                exec_alive_enemy(&st, &*host),
                exec_visible_enemy(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "tank_move_reattack_blast"
                } else {
                    "tank_move_attack_post_blast"
                },
            );
        }
        "tank_refire_rocket" => {
            let go = plan::tank_refire_rocket(
                host.skill(),
                exec_alive_enemy(&st, &*host),
                exec_visible_enemy(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "tank_move_attack_fire_rocket"
                } else {
                    "tank_move_attack_post_rocket"
                },
            );
        }
        "gunner_refire_chain" => {
            let go = plan::gunner_refire_chain(
                exec_alive_enemy(&st, &*host),
                exec_visible_enemy(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "gunner_move_fire_chain"
                } else {
                    "gunner_move_endfire_chain"
                },
            );
        }
        "hover_reattack" => {
            let go = plan::hover_reattack(
                exec_alive_enemy(&st, &*host),
                exec_visible_enemy(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "hover_move_attack1"
                } else {
                    "hover_move_end_attack"
                },
            );
        }
        "supertank_reattack1" => {
            let go =
                plan::supertank_reattack(exec_visible_enemy(&st, actor, &*host), host.random());
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "supertank_move_attack1"
                } else {
                    "supertank_move_end_attack1"
                },
            );
        }
        "chick_rerocket" => {
            let go = plan::chick_rerocket(
                exec_alive_enemy(&st, &*host),
                exec_visible_enemy(&st, actor, &*host),
                exec_enemy_distance(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "chick_move_attack1"
                } else {
                    "chick_move_end_attack1"
                },
            );
        }
        "chick_reslash" => {
            let go = plan::chick_reslash(
                exec_alive_enemy(&st, &*host),
                exec_enemy_distance(&st, actor, &*host),
                host.random(),
            );
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "chick_move_slash"
                } else {
                    "chick_move_end_slash"
                },
            );
        }
        "medic_continue" => {
            let visible = st
                .enemy
                .map(|e| {
                    host.trace_visible(
                        host.origin(actor),
                        exec_eye(&*host, e),
                        actor,
                        1 | 2 | 8 | 16,
                    )
                    .fraction
                        == 1.0
                })
                .unwrap_or(false);
            if visible && host.random() <= 0.95 {
                director.set_move(actor, "medic_move_attackHyperBlaster");
                out.next_move = Some("medic_move_attackHyperBlaster");
            }
        }
        "MakronSaveloc" => {
            if let Some(e) = st.enemy {
                if let Some(m) = director.get_mut(actor) {
                    m.last_sighting = exec_eye(&*host, e);
                }
            }
        }
        "makron_taunt" => {
            let r = host.random();
            let path = if r <= 0.3 {
                "makron/voice4.wav"
            } else if r <= 0.6 {
                "makron/voice3.wav"
            } else {
                "makron/voice.wav"
            };
            host.emit_sound(actor, path);
        }
        "BossExplode" | "boss_explode" => {
            out.note = Some("boss explosion think is host-scheduled");
        }
        "MakronToss" => {
            // TS `makronToss`: create `monster_makron` at the Jorg origin;
            // the 0.8 s delayed `MakronSpawn` think stays host-scheduled.
            let _ = host.summon_monster(
                actor,
                "monster_makron",
                host.origin(actor),
                host.body_yaw(actor),
            );
            out.note = Some("makron toss spawns via host");
        }
        // Bare `sound(...)` callbacks (TS `common.ts` `sound`).
        "ChickReload" => exec_sound(host, actor, &mut out, "chick/chkatck5.wav"),
        "Chick_PreAttack1" => exec_sound(host, actor, &mut out, "chick/chkatck1.wav"),
        "TankStrike" => exec_sound(host, actor, &mut out, "tank/tnkatck5.wav"),
        "TreadSound" => exec_sound(host, actor, &mut out, "bosstank/btkengn1.wav"),
        "berserk_swing" => exec_sound(host, actor, &mut out, "berserk/attack.wav"),
        "brain_swing_right" => exec_sound(host, actor, &mut out, "brain/melee1.wav"),
        "brain_swing_left" => exec_sound(host, actor, &mut out, "brain/melee2.wav"),
        "flipper_preattack" => exec_sound(host, actor, &mut out, "flipper/flpatck1.wav"),
        "flyer_pop_blades" => exec_sound(host, actor, &mut out, "flyer/flyatck1.wav"),
        "gladiator_cleaver_swing" => exec_sound(host, actor, &mut out, "gladiator/melee1.wav"),
        "gunner_idlesound" => exec_sound(host, actor, &mut out, "gunner/gunidle1.wav"),
        "gunner_opengun" => exec_sound(host, actor, &mut out, "gunner/gunatck1.wav"),
        "insane_fist" => exec_sound(host, actor, &mut out, "insane/insane11.wav"),
        "insane_shake" => exec_sound(host, actor, &mut out, "insane/insane5.wav"),
        "insane_moan" => exec_sound(host, actor, &mut out, "insane/insane7.wav"),
        "jorg_idle" => exec_sound(host, actor, &mut out, "boss3/bs3idle1.wav"),
        "jorg_step_left" => exec_sound(host, actor, &mut out, "boss3/step1.wav"),
        "jorg_step_right" => exec_sound(host, actor, &mut out, "boss3/step2.wav"),
        "jorg_death_hit" => exec_sound(host, actor, &mut out, "boss3/d_hit.wav"),
        "makron_step_left" => exec_sound(host, actor, &mut out, "makron/step1.wav"),
        "makron_step_right" => exec_sound(host, actor, &mut out, "makron/step2.wav"),
        "makron_popup" => exec_sound(host, actor, &mut out, "makron/popup.wav"),
        "makron_hit" => exec_sound(host, actor, &mut out, "makron/bhit.wav"),
        "makron_brainsplorch" => exec_sound(host, actor, &mut out, "makron/brain1.wav"),
        "makron_prerailgun" => exec_sound(host, actor, &mut out, "makron/rail_up.wav"),
        "medic_hook_launch" => exec_sound(host, actor, &mut out, "medic/medatck2.wav"),
        "parasite_launch" => exec_sound(host, actor, &mut out, "parasite/paratck1.wav"),
        "parasite_reel_in" => exec_sound(host, actor, &mut out, "parasite/paratck4.wav"),
        "parasite_tap" => exec_sound(host, actor, &mut out, "parasite/paridle1.wav"),
        "parasite_scratch" => exec_sound(host, actor, &mut out, "parasite/paridle2.wav"),
        "parasite_search" => exec_sound(host, actor, &mut out, "parasite/parsrch1.wav"),
        "tank_footstep" => exec_sound(host, actor, &mut out, "tank/step.wav"),
        "tank_thud" => exec_sound(host, actor, &mut out, "tank/tnkdeth2.wav"),
        "tank_windup" => exec_sound(host, actor, &mut out, "tank/tnkatck4.wav"),
        "ChickMoan" => {
            let path = if host.random() < 0.5 {
                "chick/chkidle1.wav"
            } else {
                "chick/chkidle2.wav"
            };
            exec_sound(host, actor, &mut out, path);
        }
        "insane_scream" => {
            // TS picks recordAt([1,2,3,4,6,8,9,10], floor(rand*8)).
            let path = match ((host.random() * 8.0).floor() as i32).clamp(0, 7) {
                0 => "insane/insane1.wav",
                1 => "insane/insane2.wav",
                2 => "insane/insane3.wav",
                3 => "insane/insane4.wav",
                4 => "insane/insane6.wav",
                5 => "insane/insane8.wav",
                6 => "insane/insane9.wav",
                _ => "insane/insane10.wav",
            };
            exec_sound(host, actor, &mut out, path);
        }
        "mutant_step" => {
            // TS: n = (floor(rand*3)+1) % 3, sound `mutant/step${n+1}.wav`.
            let file = ((host.random() * 3.0).floor() as i32 + 1) % 3 + 1;
            let path = match file {
                1 => "mutant/step1.wav",
                2 => "mutant/step2.wav",
                _ => "mutant/step3.wav",
            };
            exec_sound(host, actor, &mut out, path);
        }
        // Bare `move(...)` callbacks (TS `common.ts` `move`).
        "chick_attack1" => exec_set_move(director, actor, &mut out, "chick_move_attack1"),
        "chick_slash" => exec_set_move(director, actor, &mut out, "chick_move_slash"),
        "flipper_run" => exec_set_move(director, actor, &mut out, "flipper_move_run_start"),
        "flipper_run_loop" => exec_set_move(director, actor, &mut out, "flipper_move_run_loop"),
        "flyer_loop_melee" => exec_set_move(director, actor, &mut out, "flyer_move_loop_melee"),
        "hover_attack" => exec_set_move(director, actor, &mut out, "hover_move_attack1"),
        "gunner_fire_chain" => exec_set_move(director, actor, &mut out, "gunner_move_fire_chain"),
        "tank_doattack_rocket" => {
            exec_set_move(director, actor, &mut out, "tank_move_attack_fire_rocket")
        }
        "jorg_attack1" => exec_set_move(director, actor, &mut out, "jorg_move_attack1"),
        "parasite_do_fidget" => exec_set_move(director, actor, &mut out, "parasite_move_fidget"),
        "parasite_walk" => exec_set_move(director, actor, &mut out, "parasite_move_walk"),
        "insane_onground" => exec_set_move(director, actor, &mut out, "insane_move_down"),
        "mutant_walk_loop" => exec_set_move(director, actor, &mut out, "mutant_move_walk"),
        "parasite_run" => {
            // The `run` helper (definition `run` is `parasite_start_run`).
            exec_set_move(
                director,
                actor,
                &mut out,
                if st.stand_ground {
                    "parasite_move_stand"
                } else {
                    "parasite_move_run"
                },
            );
        }
        "flyer_setstart" => {
            // Stores next="run" in TS (the only writer in base), then start.
            exec_set_move(director, actor, &mut out, "flyer_move_start");
        }
        "flyer_nextmove" => {
            // Base TS only ever stores "run" (see `flyer_setstart`).
            exec_set_move(director, actor, &mut out, "flyer_move_run");
        }
        // Definition stand/run/walk callbacks (`*_stand`/`*_run`/`*_walk`
        // entries and move `end` callbacks route to the same handlers).
        "actor_run" | "berserk_run" | "boss2_run" | "brain_run" | "chick_run" | "floater_run"
        | "flyer_run" | "gladiator_run" | "gunner_run" | "hover_run" | "insane_run"
        | "jorg_run" | "makron_run" | "medic_run" | "mutant_run" | "parasite_start_run"
        | "supertank_run" | "tank_run" => {
            out.next_move = execute_run(director, actor, host);
        }
        "berserk_stand" | "brain_stand" | "chick_stand" | "gunner_stand" | "insane_stand"
        | "mutant_stand" | "parasite_stand" | "tank_stand" => {
            out.next_move = execute_stand(director, actor, host);
        }
        "insane_walk" | "mutant_walk" | "tank_walk" => {
            out.next_move = execute_walk(director, actor, host);
        }
        // `finishCorpse` end callbacks (species bounds in `execute_dead`).
        "actor_dead" | "berserk_dead" | "boss2_dead" | "brain_dead" | "chick_dead"
        | "flipper_dead" | "floater_dead" | "gladiator_dead" | "gunner_dead" | "hover_dead"
        | "insane_dead" | "makron_dead" | "medic_dead" | "mutant_dead" | "parasite_dead"
        | "supertank_dead" | "tank_dead" => {
            let _ = execute_dead(director, actor, host);
        }
        "jorg_dead" => {
            // The original `jorg_dead` body is excluded by `#if 0`.
            out.note = Some("jorg dead (source empty)");
        }
        "berserk_strike" => {
            // The original callback is empty (unused source animation).
            out.note = Some("berserk strike (source empty)");
        }
        // Fidgets: stand-ground monsters never fidget.
        "berserk_fidget" => {
            if plan::berserk_fidget(st.stand_ground, host.random()) {
                exec_set_move(director, actor, &mut out, "berserk_move_stand_fidget");
                exec_sound(host, actor, &mut out, "berserk/beridle1.wav");
            }
        }
        "chick_fidget" => {
            if !st.stand_ground && host.random() <= plan::CHICK_FIDGET {
                exec_set_move(director, actor, &mut out, "chick_move_fidget");
            }
        }
        "gunner_fidget" => {
            if plan::gunner_fidget(st.stand_ground, host.random()) {
                exec_set_move(director, actor, &mut out, "gunner_move_fidget");
            }
        }
        "parasite_refidget" => {
            exec_set_move(
                director,
                actor,
                &mut out,
                if plan::parasite_refidget(host.random()) {
                    "parasite_move_fidget"
                } else {
                    "parasite_move_end_fidget"
                },
            );
        }
        // Species ducks (`setDuck` + one-second pause, brain has no pause;
        // gunner may lob a grenade first on skill >= 2).
        "brain_duck_down" => {
            if !st.ducked {
                director.set_duck(actor, true);
            }
        }
        "chick_duck_down" | "medic_duck_down" => {
            if !st.ducked {
                director.set_duck(actor, true);
                if let Some(m) = director.get_mut(actor) {
                    m.pause_time = host.now() + 1.0;
                }
            }
        }
        "gunner_duck_down" => {
            if !st.ducked {
                if host.skill() >= 2 && host.random() > 0.5 {
                    exec_gunner_grenade(&*host, actor, &st, &mut out);
                }
                director.set_duck(actor, true);
                if let Some(m) = director.get_mut(actor) {
                    m.pause_time = host.now() + 1.0;
                }
            }
        }
        "brain_duck_hold" | "chick_duck_hold" | "gunner_duck_hold" | "medic_duck_hold" => {
            if let Some(m) = director.get_mut(actor) {
                m.hold_frame = host.now() < st.pause_time;
            }
        }
        "brain_duck_up" | "chick_duck_up" | "gunner_duck_up" | "medic_duck_up" => {
            director.set_duck(actor, false);
        }
        "GunnerGrenade" => {
            exec_gunner_grenade(&*host, actor, &st, &mut out);
        }
        "brain_chest_open" => {
            // Power screen off (combat seam) + chest flag clear + sound.
            if let Some(m) = director.get_mut(actor) {
                m.spawnflags &= !65536;
            }
            exec_sound(host, actor, &mut out, "brain/brnatck1.wav");
        }
        "brain_tentacle_attack" => {
            let dmg = crate::q2_monster_ai::brain_tentacle_damage(host.random()) as f64;
            exec_hit(&*host, actor, &st, &mut out, dmg, -600.0);
            if st.enemy.is_some() && host.skill() > 0 {
                if let Some(m) = director.get_mut(actor) {
                    m.spawnflags |= 65536;
                }
            }
            exec_sound(host, actor, &mut out, "brain/brnatck3.wav");
        }
        "brain_chest_closed" => {
            // Power screen back on (combat seam); a landed tentacle
            // (flag 65536) immediately re-enters attack1.
            let landed = director
                .get(actor)
                .map(|m| m.spawnflags & 65536 != 0)
                .unwrap_or(false);
            if landed {
                if let Some(m) = director.get_mut(actor) {
                    m.spawnflags &= !65536;
                }
                exec_set_move(director, actor, &mut out, "brain_move_attack1");
            }
        }
        "floater_wham" => {
            exec_sound(host, actor, &mut out, "floater/fltatck3.wav");
            let dmg = crate::q2_monster_ai::floater_hit_damage(host.random()) as f64;
            exec_hit(&*host, actor, &st, &mut out, dmg, -50.0);
        }
        "floater_zap" => {
            // Direct damage tick in TS; carried as a hit plan here.
            if st.enemy.is_some() {
                exec_sound(host, actor, &mut out, "floater/fltatck2.wav");
                let dmg = crate::q2_monster_ai::floater_hit_damage(host.random()) as f64;
                exec_hit(&*host, actor, &st, &mut out, dmg, -10.0);
            }
        }
        "mutant_hit_left" | "mutant_hit_right" => {
            let dmg = crate::q2_monster_ai::mutant_hit_damage(host.random()) as f64;
            exec_hit(&*host, actor, &st, &mut out, dmg, 100.0);
        }
        "mutant_idle_loop" => {
            if host.random() < 0.75 {
                out.next_frame = frame_index(&st.classname, "stand155");
            }
        }
        "mutant_check_refire" => {
            let skill3 = host.skill() == 3;
            let roll = if skill3 { host.random() } else { 0.0 };
            if exec_alive_enemy(&st, &*host)
                && plan::mutant_refire(skill3, exec_enemy_distance(&st, actor, &*host), roll)
            {
                out.next_frame = frame_index(&st.classname, "attack09");
            }
        }
        "mutant_jump_takeoff" => {
            exec_sound(host, actor, &mut out, "mutant/mutsght1.wav");
            let (fwd, _) = exec_yaw_vectors(host.body_yaw(actor));
            let vel = host.velocity(actor);
            host.add_velocity(
                actor,
                [
                    vel[0] + fwd[0] * 600.0,
                    vel[1] + fwd[1] * 600.0,
                    vel[2] + 250.0,
                ],
            );
            director.set_duck(actor, true);
            if let Some(m) = director.get_mut(actor) {
                m.attack_finished = host.now() + 3.0;
            }
            out.note = Some("mutant jump touch is host-registered");
        }
        "mutant_check_landing" => {
            if host.is_grounded(actor) {
                exec_sound(host, actor, &mut out, "mutant/thud1.wav");
                director.set_duck(actor, false);
                if let Some(m) = director.get_mut(actor) {
                    m.attack_finished = 0.0;
                }
            } else {
                out.next_frame = plan::mutant_landing_frame(
                    false,
                    host.now(),
                    st.attack_finished,
                    frame_index(&st.classname, "attack02").unwrap_or(st.frame),
                    frame_index(&st.classname, "attack05").unwrap_or(st.frame),
                );
            }
        }
        "flyer_check_melee" => {
            let go =
                plan::flyer_check_melee(exec_enemy_distance(&st, actor, &*host), host.random());
            exec_set_move(
                director,
                actor,
                &mut out,
                if go {
                    "flyer_move_loop_melee"
                } else {
                    "flyer_move_end_melee"
                },
            );
        }
        "insane_cross" => {
            exec_set_move(
                director,
                actor,
                &mut out,
                plan::insane_cross_move(host.random()),
            );
        }
        "insane_checkdown" => {
            // Two TS draws: the 0.3 gate, then the up/down coin flip.
            if st.spawnflags & 32 == 0 && host.random() < 0.3 {
                exec_set_move(
                    director,
                    actor,
                    &mut out,
                    if host.random() < 0.5 {
                        "insane_move_uptodown"
                    } else {
                        "insane_move_jumpdown"
                    },
                );
            }
        }
        "insane_checkup" => {
            if plan::insane_checkup(st.spawnflags, host.random()) {
                exec_set_move(director, actor, &mut out, "insane_move_downtoup");
            }
        }
        "medic_hook_retract" => {
            exec_sound(host, actor, &mut out, "medic/medatck5.wav");
            out.note = Some("patient resurrecting flag is host-state");
        }
        "medic_idle" => {
            let _ = execute_idle(director, actor, host);
        }
        "medic_cable_attack" => {
            // TS `medic_cable_attack`: frame cable offset, 256/45-degree
            // reach and a shot trace to the patient; attack50 respawns it.
            if let Some(e) = st.enemy {
                let f42 = frame_index(&st.classname, "attack42").unwrap_or(st.frame);
                let slot = (st.frame - f42).clamp(0, 9) as usize;
                let offset = crate::q2_monster_ai::MEDIC_CABLE_OFFSETS[slot];
                let start = crate::q2_monster_director::project_flash(
                    host.origin(actor),
                    host.body_yaw(actor),
                    offset,
                );
                let target = host.origin(e);
                let delta = exec_sub(start, target);
                let pitch_vec = quake_contracts::math::Vec3 {
                    x: delta[0] as f32,
                    y: delta[1] as f32,
                    z: delta[2] as f32,
                };
                let mut pitch = quake_core::math::vector_to_angles_rule(
                    pitch_vec,
                    quake_core::math::VectorToAnglesRule::NativeAi,
                )
                .x as f64;
                if pitch < -180.0 {
                    pitch += 360.0;
                }
                if plan::medic_cable_reachable(exec_len(delta), pitch) {
                    let trace = host.trace_visible(start, target, actor, 1 | 2 | 8 | 16);
                    if trace.fraction == 1.0 || trace.hit_actor == Some(e) {
                        if frame_index(&st.classname, "attack43") == Some(st.frame) {
                            host.emit_sound(e, "medic/medatck3.wav");
                        } else if frame_index(&st.classname, "attack50") == Some(st.frame) {
                            let t_class = director
                                .get(e)
                                .map(|m| m.classname.clone())
                                .filter(|c| !c.is_empty())
                                .unwrap_or_else(|| host.classname(e));
                            let old_enemy = director.get(actor).and_then(|m| m.old_enemy);
                            let _ = director.respawn(host, e, &t_class, target, 0);
                            if let Some(old) = old_enemy {
                                if host.is_player(old) {
                                    if let Some(m) = director.get_mut(e) {
                                        m.enemy = Some(old);
                                    }
                                    director.hunt_target(e, host);
                                }
                            }
                        } else if frame_index(&st.classname, "attack44") == Some(st.frame) {
                            exec_sound(host, actor, &mut out, "medic/medatck4.wav");
                        }
                        out.shots.push(ShotPlan {
                            kind: "cable",
                            start,
                            direction: exec_normalize(exec_sub(target, start)),
                            damage: 0.0,
                            speed: 0.0,
                            effects: 0,
                            radius: 0.0,
                            radius_damage: 0.0,
                            kick: 0.0,
                            enemy: Some(e),
                        });
                    }
                }
            }
        }
        "tank_poststrike" => {
            if let Some(m) = director.get_mut(actor) {
                m.enemy = None;
            }
            out.next_move = execute_run(director, actor, host);
        }
        // Sounds that are bare callbacks (descriptor `sound:` equivalents).
        _ if action.ends_with("_step_left")
            || action.ends_with("_step_right")
            || action.ends_with("_swing")
            || action.contains("_step") =>
        {
            out.sound = Some("step");
        }
        _ => {
            // Host remainder for duck/fidget/cross etc: keep move.
            out.note = Some("base frame action");
        }
    }
    out
}

/// Execute a move's end callback (same as `execute_action`).
pub fn execute_end(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    end: &str,
) -> ActionOutcome {
    execute_action(director, actor, host, end)
}

/// Execute every frame action of the monster's current move frame.
pub fn execute_current_frame(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Vec<ActionOutcome> {
    let Some(st) = exec_state(director, actor) else {
        return Vec::new();
    };
    if !is_live_species(&st.classname) {
        return Vec::new();
    }
    let actions = frame_actions(&st.classname, &st.move_name, st.frame);
    actions
        .into_iter()
        .map(|a| execute_action(director, actor, host, a))
        .collect()
}

// ---------------------------------------------------------------------------
// Director think integration: runnable `Q2MonsterDefinition` execution.
// These call the plan layer and apply through the director, so the
// descriptor `Q2BaseMonsterDefinition` is no longer just strings.
// ---------------------------------------------------------------------------

/// One think dispatch result (move + optional sound + hold frame).
#[derive(Clone, Debug, PartialEq)]
pub struct ThinkOutcome {
    pub next_move: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub hold_frame: bool,
}

/// Runnable stand/walk/run/attack/melee/idle/search/sight dispatch for a
/// director monster (host-bound).
pub fn think_dispatch(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    mode: &str,
) -> ThinkOutcome {
    let move_name = match mode {
        "stand" => execute_stand(director, actor, host),
        "walk" => execute_walk(director, actor, host),
        "run" => execute_run(director, actor, host),
        "attack" => execute_attack(director, actor, host).or({
            // Ranged attack with no enemy keeps the move; report hold.
            None
        }),
        "melee" => execute_melee(director, actor, host),
        "idle" => execute_idle(director, actor, host),
        "search" => {
            return ThinkOutcome {
                next_move: None,
                sound: execute_search(director, actor, host),
                hold_frame: false,
            }
        }
        "sight" => {
            return ThinkOutcome {
                next_move: execute_sight(director, actor, host),
                sound: None,
                hold_frame: false,
            }
        }
        _ => None,
    };
    ThinkOutcome {
        next_move: move_name,
        sound: None,
        hold_frame: false,
    }
}

// Keep `MonsterLive` warning-free for re-export consumers.
pub type BaseLiveState = MonsterLive;
