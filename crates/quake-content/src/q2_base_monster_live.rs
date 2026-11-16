// NEEDS-LIB-REGISTRATION: add `pub mod q2_base_monster_live;` to lib.rs (orchestrator step).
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

use crate::q2_base_frames::base_move;
use crate::q2_base_monsters as plan;
use crate::q2_base_monster_defs::{
    Q2BaseMonsterDefinition, q2_classic_base_monster_definitions,
};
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
pub const FLOATER_THINK: &[&str] = &["floater_run", "floater_dead", "floater_fire_blaster", "floater_wham", "floater_zap"];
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
pub const GLADIATOR_THINK: &[&str] = &["gladiator_run", "gladiator_dead", "GaldiatorMelee", "GladiatorGun"];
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
pub const HOVER_THINK: &[&str] = &["hover_run", "hover_reattack", "hover_fire_blaster", "hover_dead"];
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
pub const SUPERTANK_THINK: &[&str] = &["supertank_run", "supertank_dead", "supertank_reattack1", "supertankRocket", "supertankMachineGun"];
pub const BOSS2_THINK: &[&str] = &["boss2_run", "boss2_dead", "boss2_reattack_mg", "Boss2MachineGun", "Boss2Rocket"];
pub const JORG_THINK: &[&str] = &["jorg_run", "jorg_dead", "jorg_reattack1", "jorgBFG", "jorg_firebullet"];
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
        .map(|d| (d.classname as &'static str))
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
        .map(|d| {
            (
                d.classname,
                d.kind,
                d.initial_move,
            )
        })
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
pub fn register_base_monsters(
    director: &mut Q2MonsterDirector,
) -> Result<Vec<String>, String> {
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
    plan::attack_plan(classname, kind, melee, distance, rand, medic, enemy_health, spawnflags)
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
        classname,
        kind,
        damage,
        rand,
        rand2,
        health,
        max_health,
        now,
        pain_time,
        skill,
        frame,
        velocity_z,
        spawnflags,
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
    plan::die_plan(classname, kind, health, gib_health, damage, rand, frame, spawnflags)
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
    let (classname, kind, stand_ground, current, spawnflags, frame, now, pain_time, has_enemy, has_target, enemy_is_player) = {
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
    let (classname, kind, spawnflags) = live_state(director, actor)?;
    let inputs = attack_inputs(director, actor, &*host)?;
    let rand = host.random();
    let plan = dispatch_attack(
        &classname,
        &kind,
        inputs.melee,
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
        &classname,
        &kind,
        damage,
        rand,
        rand2,
        health,
        max_health,
        now,
        pain_time,
        skill,
        frame,
        velocity_z,
        spawnflags,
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
    let plan = dispatch_die(&classname, &kind, health, gib_health, damage, rand, frame, spawnflags);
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
#[derive(Clone, Debug, PartialEq)]
pub struct ActionOutcome {
    pub next_move: Option<&'static str>,
    pub shots: Vec<ShotPlan>,
    pub sound: Option<&'static str>,
    pub next_frame: Option<i32>,
    pub note: Option<&'static str>,
}

impl Default for ActionOutcome {
    fn default() -> Self {
        ActionOutcome {
            next_move: None,
            shots: Vec::new(),
            sound: None,
            next_frame: None,
            note: None,
        }
    }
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
    [o[0], o[1], o[2] + if host.is_player(enemy) { host.view_height(enemy) } else { 22.0 }]
}

#[derive(Clone, Debug)]
struct ExecState {
    classname: String,
    kind: String,
    frame: i32,
    move_name: String,
    enemy: Option<u32>,
    mass: f64,
    spawnflags: i32,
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
    })
}

fn is_sound_action(action: &str) -> Option<&'static str> {
    if let Some(rest) = action.strip_prefix("sound:") {
        // Leak to static is not needed; return a static-ish view via
        // the plan's known sounds is not possible here. The caller
        // emits through the host seam using the owned string.
        let _ = rest;
        return None;
    }
    None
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
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 400.0, enemy: Some(e) });
            }
        }
        "berserk_attack_club" => {
            let dmg = crate::q2_monster_ai::berserk_club_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 400.0, enemy: Some(e) });
            }
        }
        "brain_hit_right" | "brain_hit_left" => {
            let dmg = crate::q2_monster_ai::brain_melee_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 300.0, enemy: Some(e) });
            }
        }
        "ChickSlash" => {
            let dmg = crate::q2_monster_ai::chick_slash_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 100.0, enemy: Some(e) });
            }
        }
        "flipper_bite" => {
            let dmg = crate::q2_monster_ai::FLIPPER_BITE_DAMAGE;
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "flyer_slash_left" | "flyer_slash_right" => {
            let dmg = crate::q2_monster_ai::FLYER_SLASH_DAMAGE;
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "GaldiatorMelee" => {
            let dmg = crate::q2_monster_ai::gladiator_melee_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "parasite_drain_attack" => {
            if let Some(e) = st.enemy {
                out.shots.push(ShotPlan { kind: "drain", start: host.origin(actor), direction: [1.0, 0.0, 0.0], damage: 0.0, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        // Ranged / projectile families -> beam/bullet/rocket plans.
        "ChickRocket" | "Boss2Rocket" | "TankRocket" | "supertankRocket" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "rocket", start, direction: dir, damage: 50.0, speed: 500.0, effects: 0, radius: 70.0, radius_damage: 50.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "GunnerFire" | "jorg_firebullet" | "TankBlaster" | "floater_fire_blaster" | "hover_fire_blaster" | "medic_fire_blaster" | "flyer_fireleft" | "flyer_fireright" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let effects = match action {
                    "floater_fire_blaster" => 64,
                    "hover_fire_blaster" => 64,
                    _ => 0,
                };
                let kind = if action == "GunnerFire" || action == "jorg_firebullet" { "bullet" } else { "blaster" };
                let dmg = if action == "TankBlaster" { 30.0 } else if action == "GunnerFire" { 3.0 } else { 15.0 };
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind, start, direction: dir, damage: dmg, speed: 1000.0, effects, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "jorgBFG" | "makronBFG" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "bfg", start, direction: dir, damage: 50.0, speed: 300.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "MakronHyperblaster" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "blaster", start, direction: dir, damage: 15.0, speed: 1000.0, effects: 8, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "MakronRailgun" | "GladiatorGun" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "rail", start, direction: dir, damage: 50.0, speed: 100.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "TankMachineGun" | "Boss2MachineGun" | "supertankMachineGun" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "bullet", start, direction: dir, damage: 6.0, speed: 900.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "actor_fire" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "bullet", start, direction: dir, damage: 3.0, speed: 500.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        // Move / sound families that are also descriptor moves.
        "boss2_attack_mg" => {
            director.set_move(actor, "boss2_move_attack_mg");
            out.next_move = Some("boss2_move_attack_mg");
        }
        "boss2_reattack_mg" => {
            let front = st.enemy.map(|e| {
                let (fwd, _) = exec_yaw_vectors(host.body_yaw(actor));
                let dir = exec_sub(host.origin(e), host.origin(actor));
                dir[0] * fwd[0] + dir[1] * fwd[1] + dir[2] * fwd[2] > 0.0
            }).unwrap_or(false);
            if front && host.random() <= 0.7 {
                director.set_move(actor, "boss2_move_attack_mg");
                out.next_move = Some("boss2_move_attack_mg");
            }
        }
        "jorg_reattack1" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() < 0.9 {
                director.set_move(actor, "jorg_move_start_attack1");
                out.next_move = Some("jorg_move_start_attack1");
            }
        }
        "tank_reattack_blaster" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if host.skill() >= 2 && visible && host.random() <= 0.6 {
                director.set_move(actor, "tank_move_attack_blaster");
                out.next_move = Some("tank_move_attack_blaster");
            }
        }
        "tank_refire_rocket" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if host.skill() >= 2 && visible && host.random() <= 0.4 {
                director.set_move(actor, "tank_move_attack_pre_rocket");
                out.next_move = Some("tank_move_attack_pre_rocket");
            }
        }
        "gunner_refire_chain" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() <= 0.5 {
                director.set_move(actor, "gunner_move_fire_chain");
                out.next_move = Some("gunner_move_fire_chain");
            }
        }
        "hover_reattack" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() <= 0.6 {
                director.set_move(actor, "hover_move_attack1");
                out.next_move = Some("hover_move_attack1");
            }
        }
        "chick_rerocket" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            let dist = st.enemy.map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor)))).unwrap_or(0.0);
            if host.health(actor) > 0.0 && visible && dist >= 80.0 && host.random() <= 0.6 {
                director.set_move(actor, "chick_move_attack1");
                out.next_move = Some("chick_move_attack1");
            }
        }
        "chick_reslash" => {
            let dist = st.enemy.map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor)))).unwrap_or(0.0);
            if host.health(actor) > 0.0 && dist < 80.0 && host.random() <= 0.9 {
                director.set_move(actor, "chick_move_slash");
                out.next_move = Some("chick_move_slash");
            }
        }
        "medic_continue" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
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
            let path = if r <= 0.3 { "makron/voice4.wav" } else if r <= 0.6 { "makron/voice3.wav" } else { "makron/voice.wav" };
            host.emit_sound(actor, path);
        }
        "BossExplode" | "boss_explode" => {
            out.note = Some("boss explosion think is host-scheduled");
        }
        "MakronToss" => {
            out.note = Some("makron toss spawns via host");
        }
        // Sounds that are bare callbacks (descriptor `sound:` equivalents).
        _ if action.ends_with("_step_left") || action.ends_with("_step_right") || action.ends_with("_swing") || action.contains("_step") => {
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

/// Runnable stand/walk/run dispatch for a director monster (host-bound).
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
        "attack" => execute_attack(director, actor, host).or_else(|| {
            // Ranged attack with no enemy keeps the move; report hold.
            None
        }),
        "sight" => return ThinkOutcome { next_move: execute_sight(director, actor, host), sound: None, hold_frame: false },
        _ => None,
    };
    ThinkOutcome { next_move: move_name, sound: None, hold_frame: false }
}

// Keep `MonsterLive` warning-free for re-export consumers.
pub type BaseLiveState = MonsterLive;
