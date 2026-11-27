// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack hover/daedalus kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/hover.ts`
//! (`createRogueHoverDefinitions`: `hover_attack` / `hover_reattack` /
//! `hover_fire_blaster` / `hover_dying` / `hover_dead` plus the
//! daedalus power-armor variant).
//!
//! HOST REMAINDER (documented, not faked): shots, muzzle projection,
//! `fireBlaster/fireBlaster2`, `monsterFlash`, sounds, `throwGib`,
//! motion/ground reads, corpse handling and the power-armor inventory
//! stay host-bound. Every decision below (attack chances, sliding
//! moves, blaster weapon choice, dying rolls, dead-think timing,
//! pain/die moves, corpse bounds) is real TS logic over explicit
//! inputs.

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Hover species stats (base hover; daedalus overrides below).
pub const HOVER_HEALTH: f64 = 240.0;
pub const HOVER_GIB: f64 = -100.0;
pub const HOVER_MASS: f64 = 150.0;
pub const HOVER_MODEL: &str = "models/monsters/hover/tris.md2";
pub const HOVER_CLASSNAME: &str = "monster_hover";
pub const HOVER_KIND: &str = "hover";
pub const HOVER_INITIAL_MOVE: &str = "hover_move_stand";
/// Hover bounds (min/max).
pub const HOVER_BOUNDS: ([f64; 3], [f64; 3]) = ([-24.0, -24.0, -24.0], [24.0, 24.0, 32.0]);
/// Hover blaster flash (`shot(62)`).
pub const HOVER_BLASTER_FLASH: i32 = 62;
/// Daedalus blaster flash (`145`).
pub const HOVER_DAEDALUS_FLASH: i32 = 145;
/// Blaster effects: second-tick frame (`attak104`) gets 64, else 0.
pub const HOVER_BLASTER_EFFECTS: i32 = 64;
/// Blaster fire parameters (`1, 1000`).
pub const HOVER_BLASTER_DAMAGE: i32 = 1;
pub const HOVER_BLASTER_SPEED: i32 = 1000;
/// Daedalus mass override and blaster gate (`>= 200` fires Blaster2).
pub const DAEDALUS_MASS: f64 = 225.0;
pub const HOVER_BLASTER2_MASS: f64 = 200.0;
/// `path()`: below 225 hover sounds, above daedalus sounds.
pub const HOVER_PATH_MASS: f64 = 225.0;
/// Hover sliding bonus when heavier than 150.
pub const HOVER_SLIDE_BONUS_MASS: f64 = 150.0;

/// Sound path prefix by mass (`monsterMass < 225`).
pub fn hover_path(mass: f64, suffix: &str) -> String {
    if mass < HOVER_PATH_MASS {
        format!("hover/hov{suffix}.wav")
    } else {
        format!("daedalus/daed{suffix}.wav")
    }
}

/// Daedalus species overrides.
pub const DAEDALUS_CLASSNAME: &str = "monster_daedalus";
pub const DAEDALUS_KIND: &str = "daedalus";
pub const DAEDALUS_HEALTH: f64 = 450.0;
pub const DAEDALUS_YAW_SPEED: f64 = 25.0;
/// Daedalus power armor (`monsterPowerArmor(context, "screen", 100)`).
pub const DAEDALUS_ARMOR_KIND: &str = "screen";
pub const DAEDALUS_ARMOR_CELLS: i64 = 100;
/// Daedalus idle loop sound.
pub const DAEDALUS_IDLE_SOUND: &str = "daedalus/daedidle1.wav";
/// Daedalus spawn skin.
pub const DAEDALUS_SKIN: i32 = 2;

/// `hover_attack` chance (`skill 0 ? 0 : 1 - 0.5 / skill`, plus 0.1
/// above mass 150).
pub fn hover_attack_chance(skill: i32, mass: f64) -> f64 {
    let base = if skill == 0 {
        0.0
    } else {
        1.0 - 0.5 / skill as f64
    };
    base + if mass > HOVER_SLIDE_BONUS_MASS {
        0.1
    } else {
        0.0
    }
}

/// `hover_attack` straight test (`random > chance` -> `attack1` straight).
pub fn hover_attack_straight(skill: i32, mass: f64, random: f64) -> bool {
    random > hover_attack_chance(skill, mass)
}

/// `hover_attack` move by branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverAttackMove {
    Straight,
    Sliding,
}

pub fn hover_attack_move(straight: bool) -> &'static str {
    if straight {
        "hover_move_attack1"
    } else {
        "hover_move_attack2"
    }
}

/// `hover_reattack` move by attack state when the enemy is alive,
/// visible and `random <= 0.6` (unexpected states diag + end attack).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverReattack {
    Attack1,
    Attack2,
    EndAttack,
}

pub fn hover_reattack(alive: bool, visible: bool, random: f64, state: &str) -> HoverReattack {
    if alive && visible && random <= 0.6 {
        match state {
            "straight" => return HoverReattack::Attack1,
            "sliding" => return HoverReattack::Attack2,
            _ => return HoverReattack::EndAttack,
        }
    }
    HoverReattack::EndAttack
}

/// `hover_reattack` move name.
pub fn hover_reattack_move(outcome: HoverReattack) -> &'static str {
    match outcome {
        HoverReattack::Attack1 => "hover_move_attack1",
        HoverReattack::Attack2 => "hover_move_attack2",
        HoverReattack::EndAttack => "hover_move_end_attack",
    }
}

// --- `hover_fire_blaster` ---

/// Blaster weapon by mass (`>= 200` -> Blaster2 with effects 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverWeapon {
    Blaster,
    Blaster2,
}

/// `hover_fire_blaster` weapon + flash + effects selection.
pub fn hover_fire_blaster(mass: f64, frame_is_attak104: bool) -> (HoverWeapon, i32, i32) {
    if mass >= HOVER_BLASTER2_MASS {
        (HoverWeapon::Blaster2, HOVER_DAEDALUS_FLASH, 8)
    } else {
        (
            HoverWeapon::Blaster,
            HOVER_BLASTER_FLASH,
            if frame_is_attak104 {
                HOVER_BLASTER_EFFECTS
            } else {
                0
            },
        )
    }
}

/// `hoverFrame.attak104` frame number for the effects gate.
pub const HOVER_ATAK104_FRAME: i64 = 200;

// --- `hover_dying` / `hover_deadthink` / `hover_dead` ---

/// Corpse bounds (`hover_dead`).
pub const HOVER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
/// Corpse linger (`timestamp = now + 15`).
pub const HOVER_CORPSE_LINGER: f64 = 15.0;
/// Dead-think schedule (0.1).
pub const HOVER_DEAD_SCHEDULE: f64 = 0.1;
/// Dying gib damage (120).
pub const HOVER_DYING_DAMAGE: f64 = 120.0;
/// `hover_dying` outcome (grounded -> deadthink; else rerelease rolls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverDying {
    /// `ground !== null`: run the deadthink now.
    DeadThink,
    /// `rereleaseRandom().integer(2) !== 0`: nothing this tick.
    Skip,
    /// Second roll: plain explosion + gib (organic meat or metal).
    Explode { organic: bool },
}

/// `hover_dying`: grounded short-circuits; `roll1` is the outer
/// `integer(2)` (0 continues), `roll2` the organic `integer(2)`
/// (0 = metal, nonzero = meat).
pub fn hover_dying(grounded: bool, roll1: i64, roll2: i64) -> HoverDying {
    if grounded {
        return HoverDying::DeadThink;
    }
    if roll1 != 0 {
        return HoverDying::Skip;
    }
    HoverDying::Explode {
        organic: roll2 != 0,
    }
}

/// `hover_dying` gib model + metallic flag for the organic roll.
pub fn hover_dying_gib(organic: bool) -> (&'static str, bool) {
    if organic {
        ("models/objects/gibs/sm_meat/tris.md2", false)
    } else {
        ("models/objects/gibs/sm_metal/tris.md2", true)
    }
}

/// `hoverDeadThink` gate: airborne with time left reschedules 0.1.
pub fn hover_dead_reschedule(grounded: bool, now: f64, timestamp: f64) -> bool {
    !grounded && now < timestamp
}

// --- `pain` / `die` / `blocked` ---

/// `pain`: skin ORs 1 below half health.
pub fn hover_pain_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    if health < max_health / 2.0 {
        skin | 1
    } else {
        skin
    }
}

/// `pain` window (`painTime + 3`).
pub const HOVER_PAIN_WINDOW: f64 = 3.0;
/// `pain` first-sound chance (`damage <= 25 ? 0.5 : 0.45 - 0.1 * skill`).
pub fn hover_pain_first_chance(damage: f64, skill: i32) -> f64 {
    if damage <= 25.0 {
        0.5
    } else {
        0.45 - 0.1 * skill as f64
    }
}

/// `pain` move (`first ? (light ? pain3 : pain1) : pain2`).
pub fn hover_pain_move(damage: f64, first: bool) -> &'static str {
    if first {
        if damage <= 25.0 {
            "hover_move_pain3"
        } else {
            "hover_move_pain1"
        }
    } else {
        "hover_move_pain2"
    }
}

/// `die` death sound (`random < 0.5 ? deth1 : deth2`, via `path`).
pub fn hover_death_suffix(random: f64) -> &'static str {
    if random < 0.5 {
        "deth1"
    } else {
        "deth2"
    }
}

/// `die` gib check (`standardGib(2, 2, sm_meat)`): gibbed/standard
/// path returns early; the dead check returns undefined.
pub const HOVER_DIE_GIB_COUNT: i32 = 2;
pub const HOVER_DIE_GIB_DAMAGE: i32 = 2;
pub const HOVER_DIE_MOVE: &str = "hover_move_death1";
/// `blocked`: rogue blocked-shot chance.
pub fn hover_blocked_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// `sight` / `search` suffixes.
pub const HOVER_SIGHT_SUFFIX: &str = "sght1";
pub fn hover_search_suffix(random: f64) -> &'static str {
    if random < 0.5 {
        "srch1"
    } else {
        "srch2"
    }
}

// ---------------------------------------------------------------------------
// Live `createRogueHoverDefinitions` layer (`hover.ts`).
//
// Reuse (not duplicated, per the port rule; see `covered`):
// - attack lane/lefty law is `q2_missionpack_live_ai::flyer_hover_attack`
//   for `is_hover = true` (same chance, straight/sliding, moves, lefty
//   flip); this file adds the hover-specific executor that draws in TS
//   order and writes the director lane, plus the reattack diagnostic the
//   generic frame dispatch omits;
// - `rogueBlockedCheckShot` is `q2_missionpack_rogue::rogue_blocked_check_shot`
//   over `hover_blocked_chance`; hover never takes the parasite leg;
// - monster power-armor inventory is `q2_species_live::{PowerArmorHost,
//   PowerArmorStore, monster_power_armor, restore_monster_power_armor}`;
//   the daedalus `initialize`/`restore` specs below feed those seams;
// - sight/search/pain/die generic dispatchers live in
//   `q2_missionpack_live_ai::{sight_dispatch, search_dispatch,
//   pain_dispatch, die_dispatch}`; the executors below use the exact
//   `hover_path`/pain/death kernels so the heavy-pain move
//   (`first ? (light ? pain3 : pain1) : pain2`) and `srch2` stay right.
// HOST REMAINDER (documented, not faked): `entity.effects` / armor clear,
// `game.show`, `game.move`/`game.motion` hull writes, `game.schedule`,
// `game.remove`, explosion effects (`q2:explosion1` /
// `q2:plain-explosion`), `throwGib`/`throwHead` spawns, `fireBlaster` /
// `fireBlaster2` projectile creation and loop-sound channel shaping stay
// host-bound. Executors draw host randomness, consume the kernels above,
// and apply director state plus the `Q2MonsterHost` seams; every other
// effect is returned as a plan for the host.
// ---------------------------------------------------------------------------

use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_monster_director::{
    project_flash, AttackState, Locomotion, Q2MonsterDirector, Q2MonsterHost, SpawnOutcome,
};

/// Rogue hover named callbacks (`hoverDefinition.callbacks` + `hover_dying`).
pub const ROGUE_HOVER_THINK: &[&str] = &[
    "hover_run",
    "hover_attack",
    "hover_reattack",
    "hover_fire_blaster",
    "hover_dying",
    "hover_dead",
];
/// Rogue dead-think source callback (`sourceCallbacks.think`).
pub const ROGUE_HOVER_DEADTHINK_CALLBACK: &str = "q2:rogue/hover_deadthink";
/// Dead-think effect (`q2:explosion1`) and dying effect.
pub const HOVER_EXPLOSION_EFFECT: &str = "q2:explosion1";
/// `hover_dying` plain-explosion effect.
pub const HOVER_PLAIN_EXPLOSION_EFFECT: &str = "q2:plain-explosion";
/// `die` gib sound (`standardGib`).
pub const HOVER_UDEATH_SOUND: &str = "misc/udeath.wav";

/// One `createRogueHoverDefinitions` row (`{ ...hoverDefinition, ... }`).
/// Daedalus inherits everything except classname/kind/health/mass (and
/// the `initialize`/`afterSpawn` hooks); gib/bounds/moves are shared.
pub fn hover_definition(classname: &str) -> Option<Q2MonsterDefinition> {
    match classname {
        HOVER_CLASSNAME => Some(Q2MonsterDefinition {
            classname: HOVER_CLASSNAME,
            kind: HOVER_KIND,
            model: HOVER_MODEL,
            health: HOVER_HEALTH,
            gib_health: HOVER_GIB,
            mass: HOVER_MASS,
            bounds_min: HOVER_BOUNDS.0,
            bounds_max: HOVER_BOUNDS.1,
            scale: 1.0,
            initial_move: HOVER_INITIAL_MOVE,
            has_melee: false,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: Some("rogue"),
        }),
        DAEDALUS_CLASSNAME => Some(Q2MonsterDefinition {
            classname: DAEDALUS_CLASSNAME,
            kind: DAEDALUS_KIND,
            model: HOVER_MODEL,
            health: DAEDALUS_HEALTH,
            gib_health: HOVER_GIB,
            mass: DAEDALUS_MASS,
            bounds_min: HOVER_BOUNDS.0,
            bounds_max: HOVER_BOUNDS.1,
            scale: 1.0,
            initial_move: HOVER_INITIAL_MOVE,
            has_melee: false,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: Some("rogue"),
        }),
        _ => None,
    }
}

/// Both `createRogueHoverDefinitions` rows, in TS order (hover, daedalus).
pub fn hover_definitions() -> Vec<Q2MonsterDefinition> {
    [HOVER_CLASSNAME, DAEDALUS_CLASSNAME]
        .into_iter()
        .filter_map(hover_definition)
        .collect()
}

/// Live registration rows: `(classname, think seed, initial move)`.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (HOVER_CLASSNAME, "hover_run", HOVER_INITIAL_MOVE),
        (DAEDALUS_CLASSNAME, "hover_run", HOVER_INITIAL_MOVE),
    ]
}

/// Whether `classname` is a rogue hover species.
pub fn is_live(classname: &str) -> bool {
    matches!(classname, HOVER_CLASSNAME | DAEDALUS_CLASSNAME)
}

/// Think callback names for the host scheduler.
pub fn think_callbacks() -> Vec<&'static str> {
    ROGUE_HOVER_THINK.to_vec()
}

/// Register the hover definitions into a director (duplicate-safe).
/// Register before [`spawn_hover`].
pub fn register_hover(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in hover_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Register the hover classnames into a `Q2Foundation`.
pub fn register_hover_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Daedalus `initialize` spec: power armor plus idle loop sound.
/// The armor grant is host-bound
/// (`q2_species_live::monster_power_armor` with kind/cells/capacity);
/// the loop sound ships through [`execute_initialize`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DaedalusInitialize {
    pub armor_kind: &'static str,
    pub armor_cells: i64,
    pub loop_sound: &'static str,
}

/// `initialize` spec for a classname (`None` off the rogue hover family).
pub fn daedalus_initialize_spec(classname: &str) -> Option<DaedalusInitialize> {
    if classname == DAEDALUS_CLASSNAME {
        Some(DaedalusInitialize {
            armor_kind: DAEDALUS_ARMOR_KIND,
            armor_cells: DAEDALUS_ARMOR_CELLS,
            loop_sound: DAEDALUS_IDLE_SOUND,
        })
    } else {
        None
    }
}

/// Executable `initialize`: daedalus yaw + fly locomotion + loop
/// sound (power-armor inventory grant stays host-bound via
/// `PowerArmorHost`); base hover keeps its `hovidle1` loop and fly
/// locomotion (both TS definitions inherit `locomotion: "fly"`;
/// the director keyed on kind misses `daedalus`, so stamp it here).
pub fn execute_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    classname: &str,
    host: &mut dyn Q2MonsterHost,
) {
    let mass = director.get(actor).map(|m| m.mass).unwrap_or(0.0);
    if classname == DAEDALUS_CLASSNAME {
        if let Some(m) = director.get_mut(actor) {
            m.yaw_speed = DAEDALUS_YAW_SPEED;
            m.locomotion = Locomotion::Fly;
        }
        host.emit_sound(actor, DAEDALUS_IDLE_SOUND);
    } else if is_live(classname) || classname == HOVER_CLASSNAME {
        if let Some(m) = director.get_mut(actor) {
            m.locomotion = Locomotion::Fly;
        }
        host.emit_sound(actor, &hover_path(mass.max(HOVER_MASS), "idle1"));
    }
}

/// Executable `afterSpawn`: daedalus `skin = 2` (`game.show` stays
/// host-bound). Base hover keeps the spawn skin.
pub fn execute_after_spawn(
    director: &mut Q2MonsterDirector,
    actor: u32,
    classname: &str,
    host: &mut dyn Q2MonsterHost,
) {
    if classname != DAEDALUS_CLASSNAME {
        let _ = director;
        return;
    }
    host.set_skin(actor, DAEDALUS_SKIN);
}

/// Spawn + `initialize`/`afterSpawn` (register first via
/// [`register_hover`]). Unknown classnames fail closed.
pub fn spawn_hover(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    actor: u32,
    classname: &str,
    origin: Vec3,
    spawnflags: i32,
) -> Result<SpawnOutcome, String> {
    if !is_live(classname) {
        return Err(format!("Q2 monster is not registered: {classname}"));
    }
    let outcome = director.spawn(host, actor, classname, origin, spawnflags, false)?;
    if matches!(outcome, SpawnOutcome::Live(_)) {
        execute_initialize(director, actor, classname, host);
        execute_after_spawn(director, actor, classname, host);
    }
    Ok(outcome)
}

/// Executable `sight`: `path("sght1")` through the mass gate.
pub fn execute_hover_sight(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> String {
    let mass = director.get(actor).map(|m| m.mass).unwrap_or(0.0);
    let sound = hover_path(mass, HOVER_SIGHT_SUFFIX);
    host.emit_sound(actor, &sound);
    sound
}

/// Executable `search`: `path(random < 0.5 ? "srch1" : "srch2")`.
pub fn execute_hover_search(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> String {
    let mass = director.get(actor).map(|m| m.mass).unwrap_or(0.0);
    let suffix = hover_search_suffix(host.random());
    let sound = hover_path(mass, suffix);
    host.emit_sound(actor, &sound);
    sound
}

/// Executable `pain`: skin first and unconditionally, then the cooldown
/// window, `painTime + 3` stamp, skill-3 gate, sound and move. The
/// `first` draw happens only for a taken pain (TS `&&` order).
pub fn execute_hover_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, mass, now, skill) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            m.mass,
            host.now(),
            host.skill(),
        )
    };
    let skin = hover_pain_skin(skin, health, max_health);
    host.set_skin(actor, skin);
    if now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + HOVER_PAIN_WINDOW;
    }
    if skill == 3 {
        return None;
    }
    let first = host.random() < hover_pain_first_chance(damage, skill);
    let suffix = if first { "pain1" } else { "pain2" };
    host.emit_sound(actor, &hover_path(mass, suffix));
    let mv = hover_pain_move(damage, first);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable `die`: `effects = 0` and the armor clear stay host-bound;
/// the `standardGib(2, 2, sm_meat) || dead` gate and `beginDeath`
/// (death sound, `dead = true`, `canTakeDamage`, death move) run here.
/// Gibbed/standard-path cases paint `misc/udeath.wav` and stamp
/// `dead/gibbed`; the bone/meat/head spawns stay host-bound (the host
/// builds them from the hover gib models).
pub fn execute_hover_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead, mass) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead, m.mass)
    };
    let gibbed = health <= gib_health;
    if gibbed || dead {
        if gibbed {
            host.emit_sound(actor, HOVER_UDEATH_SOUND);
            if let Some(m) = director.get_mut(actor) {
                m.dead = true;
                m.gibbed = true;
            }
        }
        return None;
    }
    let sound = hover_path(mass, hover_death_suffix(host.random()));
    host.emit_sound(actor, &sound);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    director.set_move(actor, HOVER_DIE_MOVE);
    Some(HOVER_DIE_MOVE)
}

// --- Live `hover_attack` / `hover_reattack` / `hover_fire_blaster` ---

fn hover_eye(host: &dyn Q2MonsterHost, enemy: u32) -> Vec3 {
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

fn hover_alive(director: &Q2MonsterDirector, actor: u32, host: &dyn Q2MonsterHost) -> bool {
    director
        .get(actor)
        .and_then(|m| m.enemy)
        .map(|e| host.health(e) > 0.0)
        .unwrap_or(false)
}

/// TS `visible(context)` evaluated for the hover/daedalus LOS gates:
/// self eye (`origin + viewHeight`) to enemy eye, rogue acceptance
/// (`fraction == 1 || hit == enemy`). The `1|2|8|16` mask is the
/// engine `trace_visible` convention (TS `MASK_OPAQUE` is `1|8|16`).
fn hover_visible(director: &Q2MonsterDirector, actor: u32, host: &dyn Q2MonsterHost) -> bool {
    let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
        return false;
    };
    let origin = host.origin(actor);
    let from = [origin[0], origin[1], origin[2] + host.view_height(actor)];
    let trace = host.trace_visible(from, hover_eye(host, enemy), actor, 1 | 2 | 8 | 16);
    trace.fraction == 1.0 || trace.hit_actor == Some(enemy)
}

fn hover_normalize(v: Vec3) -> Vec3 {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

fn lane_word(lane: AttackState) -> &'static str {
    match lane {
        AttackState::Straight => "straight",
        AttackState::Sliding => "sliding",
        AttackState::Melee => "melee",
        AttackState::Missile => "missile",
        AttackState::Blind => "blind",
    }
}

/// Executable `hover_attack`: straight vs sliding by `hover_attack_chance`;
/// the lefty draw happens only off the straight leg (TS order).
pub fn execute_hover_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (skill, mass, lefty) = {
        let m = director.get(actor)?;
        (host.skill(), m.mass, m.lefty)
    };
    let random = host.random();
    let straight = hover_attack_straight(skill, mass, random);
    let (move_name, lane, next_lefty) = if straight {
        (hover_attack_move(true), AttackState::Straight, lefty)
    } else {
        let random2 = host.random();
        let next = if random2 <= 0.5 { !lefty } else { lefty };
        (hover_attack_move(false), AttackState::Sliding, next)
    };
    if let Some(m) = director.get_mut(actor) {
        m.attack_state = lane;
        m.lefty = next_lefty;
    }
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `hover_reattack`: the `alive && visible && random <= 0.6`
/// gate routes by `attackState`; unexpected lanes diagnostic and fall
/// through to `hover_move_end_attack`.
pub fn execute_hover_reattack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let alive = hover_alive(director, actor, &*host);
    let visible = hover_visible(director, actor, &*host);
    let mut lane = AttackState::Straight;
    let mut reattack = false;
    if alive && visible {
        let random = host.random();
        if random <= 0.6 {
            reattack = true;
            lane = director
                .get(actor)
                .map(|m| m.attack_state)
                .unwrap_or(AttackState::Straight);
        }
    }
    if reattack {
        match lane {
            AttackState::Straight => {
                director.set_move(actor, "hover_move_attack1");
                return "hover_move_attack1";
            }
            AttackState::Sliding => {
                director.set_move(actor, "hover_move_attack2");
                return "hover_move_attack2";
            }
            other => {
                host.diagnostic(&format!(
                    "hover_reattack: unexpected state {}",
                    lane_word(other)
                ));
            }
        }
    }
    director.set_move(actor, "hover_move_end_attack");
    "hover_move_end_attack"
}

/// One `hover_fire_blaster` shot (host fires the projectile from this
/// plan and shows the muzzle flash; `shot(62)` start/direction math and
/// the weapon/flash/effects selection run here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverFire {
    pub weapon: HoverWeapon,
    pub flash: i32,
    pub effects: i32,
    pub start: Vec3,
    pub direction: Vec3,
    pub damage: f64,
    pub speed: f64,
}

/// Executable `hover_fire_blaster`: `shot(62)` (no enemy -> no fire),
/// then blaster vs blaster2 by mass with the `attak104` effects gate.
/// The projectile creation (`fireBlaster`/`fireBlaster2`) stays
/// host-bound; the `monsterFlash` emit runs through the host seam.
pub fn execute_hover_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<HoverFire> {
    let enemy = director.get(actor)?.enemy?;
    let mass = director.get(actor)?.mass;
    let frame = director.get(actor)?.frame;
    let origin = host.origin(actor);
    let eye = hover_eye(&*host, enemy);
    let start = match muzzle_offset(host.edition_rerelease(), HOVER_BLASTER_FLASH as usize) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    };
    let direction = hover_normalize([eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]]);
    let on_attack104 = frame as i64 == HOVER_ATAK104_FRAME;
    let (weapon, flash, effects) = hover_fire_blaster(mass, on_attack104);
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(HoverFire {
        weapon,
        flash,
        effects,
        start,
        direction,
        damage: HOVER_BLASTER_DAMAGE as f64,
        speed: HOVER_BLASTER_SPEED as f64,
    })
}

/// Executable `blocked`: rogue blocked-shot chance over the tesla check.
/// Hover never takes the parasite leg of `rogueBlockedCheckShot`;
/// the forced `attack()` is `execute_hover_attack` under the blocked flag.
pub fn execute_hover_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let chance = hover_blocked_chance(host.skill());
    let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
        return false;
    };
    if !host.is_player(enemy) {
        return false;
    }
    if host.random() < chance {
        return false;
    }
    if !hover_visible(director, actor, &*host) {
        return false;
    }
    let tesla = if host.edition_rerelease() {
        "tesla_mine"
    } else {
        "tesla"
    };
    if host.classname(enemy).as_str() != tesla {
        return false;
    }
    if let Some(m) = director.get_mut(actor) {
        m.blocked = true;
    }
    let _ = execute_hover_attack(director, actor, host);
    if let Some(m) = director.get_mut(actor) {
        m.blocked = false;
    }
    true
}

// --- Live `hover_dying` / `hover_dead` / deadthink ---

/// `hover_deadthink` corpse explode plan (effect + removal are
/// host-bound; the director row is stamped `dead`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverDeadThink {
    pub effect: &'static str,
    pub remove: bool,
}

/// `hover_dying` explode plan (`q2:plain-explosion` + gib).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverDyingPlan {
    pub effect: &'static str,
    pub gib_model: &'static str,
    pub gib_damage: f64,
    pub metallic: bool,
}

/// `hoverDeadThink`: airborne corpses wait until grounded or the
/// `timestamp` deadline passes; then explode (effect + removal are
/// host-owned). Returns the explode plan to fire now, or `None` to
/// reschedule the 0.1 s deadthink.
pub fn execute_hover_deadthink(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<HoverDeadThink> {
    let timestamp = director.get(actor)?.timestamp;
    if hover_dead_reschedule(host.is_grounded(actor), host.now(), timestamp) {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    Some(HoverDeadThink {
        effect: HOVER_EXPLOSION_EFFECT,
        remove: true,
    })
}

/// Executable `hover_dead`: corpse bounds, 15 s linger stamp. The
/// `toss` motion and the 0.1 s deadthink schedule stay host-bound.
/// Returns the linger deadline it stamped.
pub fn execute_hover_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<f64> {
    {
        let m = director.get_mut(actor)?;
        m.bounds_min = HOVER_CORPSE_BOUNDS.0;
        m.bounds_max = HOVER_CORPSE_BOUNDS.1;
        m.dead = true;
        m.timestamp = host.now() + HOVER_CORPSE_LINGER;
    }
    director.get(actor).map(|m| m.timestamp)
}

/// Executable `hover_dying`: grounded runs the deadthink now; else the
/// outer `integer(2)` coin skips, and the inner coin picks the gib.
/// `DeadThink` means [`execute_hover_deadthink`] already stamped the
/// explode; `Explode` carries the plain-explosion + gib plan the host
/// fires (effect emit and `throwGib` stay host-bound).
pub fn execute_hover_dying(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> HoverDying {
    let grounded = host.is_grounded(actor);
    if grounded {
        let _ = execute_hover_deadthink(director, actor, host);
        return HoverDying::DeadThink;
    }
    let roll1 = if host.random() < 0.5 { 0 } else { 1 };
    if roll1 != 0 {
        return HoverDying::Skip;
    }
    let roll2 = if host.random() < 0.5 { 0 } else { 1 };
    HoverDying::Explode {
        organic: roll2 != 0,
    }
}

/// `hover_dying` explode plan for the organic roll (`None` off Explode).
pub fn hover_dying_plan(outcome: HoverDying) -> Option<HoverDyingPlan> {
    match outcome {
        HoverDying::Explode { organic } => {
            let (model, metallic) = hover_dying_gib(organic);
            Some(HoverDyingPlan {
                effect: HOVER_PLAIN_EXPLOSION_EFFECT,
                gib_model: model,
                gib_damage: HOVER_DYING_DAMAGE,
                metallic,
            })
        }
        _ => None,
    }
}
