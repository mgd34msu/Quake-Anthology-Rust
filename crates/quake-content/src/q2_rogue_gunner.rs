// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue gunner tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-gunner.ts`
//! (`createRogueGunnerDefinition`): flash/move tables from
//! `tables/rogue-gunner.ts` and grenade targeting rules.

/// Rogue gunner grenade flash frame.
pub const GRENADE_FLASH: i64 = 53;

/// Grenade burst decisions by frame.
pub fn gunner_grenade_burst(frame: i64) -> i32 {
    match frame {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 3,
    }
}

/// Grenade check minimum distance.
pub const GRENADE_MIN_DISTANCE: f64 = 100.0;

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// Head height when aiming high.
pub fn head_height(view_height: f64) -> f64 {
    view_height.max(22.0)
}

// ---------------------------------------------------------------------------
// Full `rogue-gunner.ts` fire/duck/jump behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): grenade/aim traces, muzzle
// projection, `fireGrenade/fireBullet`, `monsterFlash`, the `duckDown`
// grenade coin and the actual jump velocity application stay
// host-bound. Every decision below (grenade index/flash/aim/cover,
// duck/sidestep gates, jump velocities, attack/pain/blocked moves) is
// real TS logic over explicit inputs.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Frame that `grenade()` reads for its burst index.
pub const GUNNER_GRENADE_FRAMES: [i64; 3] = [112, 115, 118]; // attak105/108/111
/// Grenade aim lift range (`distance > 512`, `|z| < 64`).
pub const GUNNER_AIM_RANGE: f64 = 512.0;
pub const GUNNER_AIM_BAND: f64 = 64.0;
/// Grenade aim pitch band (`-0.5..0.4` on the normalized aim z).
pub const GUNNER_PITCH_MIN: f64 = -0.5;
pub const GUNNER_PITCH_MAX: f64 = 0.4;
/// Grenade fire parameters (`fireGrenade(50, 600, 2.5, 90, ...)`).
pub const GUNNER_GRENADE_DAMAGE: f64 = 50.0;
pub const GUNNER_GRENADE_SPEED: f64 = 600.0;
pub const GUNNER_GRENADE_RADIUS: f64 = 2.5;
pub const GUNNER_GRENADE_RADIUS_DAMAGE: f64 = 90.0;
/// Chaingun fire parameters (`fireBullet(3, 4, 300, 500, 0)`).
pub const GUNNER_CHAIN: (i32, i32, i32, i32, i32) = (3, 4, 300, 500, 0);
/// Chain flash base (`45 + frame - attak216`).
pub const GUNNER_CHAIN_FLASH_BASE: i32 = 45;
/// Chain frame base (`attak216`).
pub const GUNNER_CHAIN_FRAME_BASE: i64 = 144;
/// Jump/drop for `blockedCheckJump(192, 40)`.
pub const GUNNER_JUMP_DROP: f64 = 192.0;
pub const GUNNER_JUMP_HEIGHT: f64 = 40.0;

/// `grenade()` burst index from the current frame.
pub fn gunner_grenade_index(frame: i64) -> i32 {
    if frame == GUNNER_GRENADE_FRAMES[0] {
        0
    } else if frame == GUNNER_GRENADE_FRAMES[1] {
        1
    } else if frame == GUNNER_GRENADE_FRAMES[2] {
        2
    } else {
        3
    }
}

/// Grenade flash for a burst index (`53 + index`).
pub fn gunner_grenade_flash(index: i32) -> i32 {
    (GRENADE_FLASH as i32) + index
}

/// `grenadeCheck` height gate: manual steering compares
/// `origin.z + viewHeight < blindTarget.z`; aimed compares
/// `origin.z + bounds.max.z <= enemy.origin.z + enemy.bounds.min.z`.
pub fn gunner_grenade_height_gate(
    manual: bool,
    own_top: f64,
    view_top: f64,
    target: f64,
    enemy_min: f64,
) -> bool {
    if manual {
        view_top >= target
    } else {
        own_top > enemy_min
    }
}

/// `grenadeCheck` distance gate (`length(...) < 100` fails).
pub fn gunner_grenade_distance_ok(distance: f64) -> bool {
    distance >= GRENADE_MIN_DISTANCE
}

/// `grenadeCheck` trace accept (`fraction == 1` or hit the enemy).
pub fn gunner_grenade_trace_ok(fraction: f64, hits_enemy: bool) -> bool {
    fraction == 1.0 || hits_enemy
}

/// `grenade()` aim lift: `distance > 512` and `|z| < 64` adds
/// `distance - 512` to the aim z.
pub fn gunner_grenade_aim_lift(distance: f64, aim_z: f64) -> f64 {
    if distance > GUNNER_AIM_RANGE && aim_z.abs() < GUNNER_AIM_BAND {
        aim_z + distance - GUNNER_AIM_RANGE
    } else {
        aim_z
    }
}

/// `grenade()` pitch clamp on the normalized aim z.
pub fn gunner_grenade_pitch(normalized_z: f64) -> f64 {
    normalized_z.clamp(GUNNER_PITCH_MIN, GUNNER_PITCH_MAX)
}

/// Right-coefficient for a burst index (`0.02 + index * 0.03`).
pub fn gunner_grenade_right_coeff(index: i32) -> f64 {
    0.02 + index as f64 * 0.03
}

/// `GunnerFire` flash (`45 + frame - attak216`).
pub fn gunner_chain_flash(frame: i64) -> i32 {
    GUNNER_CHAIN_FLASH_BASE + (frame - GUNNER_CHAIN_FRAME_BASE) as i32
}

/// `duckDown` grenade coin (`skill >= 2 && random > 0.5`).
pub fn gunner_duck_grenade(skill: i32, random: f64) -> bool {
    skill >= 2 && random > 0.5
}

/// `jumping`: current move is a gunner jump.
pub fn gunner_is_jumping(move_name: &str) -> bool {
    move_name == "gunner_move_jump" || move_name == "gunner_move_jump2"
}

/// `shooting`: chain/fire-chain/grenade-attack moves.
pub fn gunner_is_shooting(move_name: &str) -> bool {
    matches!(
        move_name,
        "gunner_move_attack_chain" | "gunner_move_fire_chain" | "gunner_move_attack_grenade"
    )
}

/// Duck outcome for the dodge callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunnerDuck {
    pub move_name: &'static str,
    pub next_frame: i64,
}

/// `duck`: jumping is a no-op; shooting above skill 0 unducks;
/// otherwise duck with `duckWait = now + eta + (skill 0 ? 1 : 0.1*(3-skill))`.
pub fn gunner_duck(now: f64, eta: f64, skill: i32, move_name: &str) -> Option<(GunnerDuck, f64)> {
    if gunner_is_jumping(move_name) {
        return None;
    }
    if gunner_is_shooting(move_name) && skill != 0 {
        return None;
    }
    let wait = now
        + eta
        + if skill == 0 {
            1.0
        } else {
            0.1 * (3.0 - skill as f64)
        };
    Some((
        GunnerDuck {
            move_name: "gunner_move_duck",
            next_frame: 201,
        },
        wait,
    ))
}

/// `sidestep`: jumping/shooting no-ops; already running is a no-op.
pub fn gunner_sidestep(skill: i32, move_name: &str) -> Option<&'static str> {
    if gunner_is_jumping(move_name) {
        return None;
    }
    if gunner_is_shooting(move_name) && skill != 0 {
        return None;
    }
    if move_name == "gunner_move_run" {
        None
    } else {
        Some("gunner_move_run")
    }
}

/// `jumpNow`: forward + up velocity addends (low vs high jump).
pub fn gunner_jump_velocity(up: bool) -> (f64, f64) {
    if up {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Jump target: the higher enemy gets `jump2`.
pub fn gunner_jump_move(enemy_z: f64, own_z: f64) -> &'static str {
    if enemy_z > own_z {
        "gunner_move_jump2"
    } else {
        "gunner_move_jump"
    }
}

/// Blind-fire chance by accumulated delay (`< 1` -> 1, `< 7.5` -> 0.4,
/// else 0.1).
pub fn gunner_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// `attack` non-blind move: close or bad-area -> chain; else a
/// `random <= 0.5` grenade coin gated by `grenadeCheck`.
pub fn gunner_attack_move(close_or_bad_area: bool, random: f64, grenade_ok: bool) -> &'static str {
    if close_or_bad_area {
        "gunner_move_attack_chain"
    } else if (random <= 0.5) && grenade_ok {
        "gunner_move_attack_grenade"
    } else {
        "gunner_move_attack_chain"
    }
}

/// `pain`: `<= 10` pain3, `<= 25` pain2, else pain1.
pub fn gunner_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "gunner_move_pain3"
    } else if damage <= 25.0 {
        "gunner_move_pain2"
    } else {
        "gunner_move_pain1"
    }
}

/// `gunner_jump_wait_land`: step one frame when grounded or the jump
/// has finished.
pub fn gunner_jump_wait_frame(frame: i64, grounded: bool, jump_finished: bool) -> i64 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

// ---------------------------------------------------------------------------
// Live definition / registration / spawn layer. Mirrors the sibling
// registration shapes (`q2_missionpack_soldier` `soldierh_definition` /
// `register_soldierh` / `spawn_soldierh`, `q2_rerelease_gunner`
// `execute_*`): the host registers the TS `createRogueGunnerDefinition`
// row into the director / foundation, then calls the `execute_*` entry
// points below. Kernels above stay (grenade/aim/duck/jump decisions);
// this layer wires them to the director/host seam in TS order.
// ---------------------------------------------------------------------------

use crate::q2_foundation::{Q2MonsterDefinition, NORMAL_BOUNDS_MAX, NORMAL_BOUNDS_MIN};
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_missionpack_rogue::{
    live_rogue_blocked_check_shot, live_rogue_duck_down, live_rogue_duck_hold, live_rogue_duck_up,
    live_rogue_monster_dodge, rogue_visible, DodgeOutcome, DuckDownOutcome, DuckUpOutcome,
    RogueLiveDodgeCallbacks,
};
use crate::q2_monster_director::{
    project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost, SpawnOutcome,
};
use crate::q2_rerelease_common::JUMP_TIME_ACCUM;

/// Rogue gunner classname (inherited from `gunnerDefinition`).
pub const ROGUE_GUNNER_CLASSNAME: &str = "monster_gunner";
/// Rogue gunner kind.
pub const ROGUE_GUNNER_KIND: &str = "gunner";
/// Rogue gunner model.
pub const ROGUE_GUNNER_MODEL: &str = "models/monsters/gunner/tris.md2";
/// Rogue gunner initial move.
pub const ROGUE_GUNNER_INITIAL_MOVE: &str = "gunner_move_stand";
/// Rogue gunner health (`gunnerDefinition` spread).
pub const ROGUE_GUNNER_HEALTH: f64 = 175.0;
/// Rogue gunner gib health.
pub const ROGUE_GUNNER_GIB: f64 = -70.0;
/// Rogue gunner mass.
pub const ROGUE_GUNNER_MASS: f64 = 200.0;
/// Rogue gunner scale (`gunnerDefinition` spread).
pub const ROGUE_GUNNER_SCALE: f64 = 1.0;
/// Grenade-check trace mask (`0x6000003`).
pub const ROGUE_GUNNER_TRACE_MASK: i32 = 0x6000003;
/// Duck frame (`gunnerFrame.duck01`).
pub const ROGUE_GUNNER_DUCK_FRAME: i64 = 201;
/// Pain window (`painTime = now + 3`).
pub const ROGUE_GUNNER_PAIN_WINDOW: f64 = 3.0;
/// Close-range chain threshold (`targetDistance < 80`).
pub const ROGUE_GUNNER_CLOSE_RANGE: f64 = 80.0;
/// Blind-fire delay bump (`4.1 + random * 3`).
pub const ROGUE_GUNNER_BLIND_BUMP_BASE: f64 = 4.1;
pub const ROGUE_GUNNER_BLIND_BUMP_VAR: f64 = 3.0;
/// Blind attack-finish stamp (`now + 2 * random`).
pub const ROGUE_GUNNER_ATTACK_FINISH_VAR: f64 = 2.0;
/// Jump-finished classic window (`now - timestamp > 3`).
pub const ROGUE_GUNNER_JUMP_WINDOW: f64 = 3.0;

/// Sight sound (`gunnerDefinition` `sight`).
pub const ROGUE_GUNNER_SIGHT_SOUND: &str = "gunner/sight1.wav";
/// Search sound.
pub const ROGUE_GUNNER_SEARCH_SOUND: &str = "gunner/gunsrch1.wav";
/// Idle sound (`gunner_idlesound`).
pub const ROGUE_GUNNER_IDLE_SOUND: &str = "gunner/gunidle1.wav";
/// Opengun sound (`gunner_opengun`).
pub const ROGUE_GUNNER_OPENGUN_SOUND: &str = "gunner/gunatck1.wav";
/// Death sound (`die` -> `beginDeath`).
pub const ROGUE_GUNNER_DEATH_SOUND: &str = "gunner/death1.wav";
/// Gib sound.
pub const ROGUE_GUNNER_UDEATH_SOUND: &str = "misc/udeath.wav";

/// `callbacks` table (TS order: base `gunnerDefinition.callbacks`, then
/// the rogue overrides/additions).
pub const ROGUE_GUNNER_THINK: &[&str] = &[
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
    "GunnerFire",
    "gunner_fire_chain",
    "gunner_refire_chain",
    "monster_done_dodge",
    "monster_duck_hold",
    "monster_duck_up",
    "gunner_blind_check",
    "gunner_jump_now",
    "gunner_jump2_now",
    "gunner_jump_wait_land",
];

/// Base `run` (`gunnerDefinition.run`): stand by `standGround`.
pub fn rogue_gunner_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gunner_move_stand"
    } else {
        "gunner_move_run"
    }
}

/// Rogue pain sound (`(floor(random * 0x8000) & 1) != 0` bit).
pub fn rogue_gunner_pain_sound(bit_set: bool) -> &'static str {
    if bit_set {
        "gunner/gunpain2.wav"
    } else {
        "gunner/gunpain1.wav"
    }
}

/// Blind-fire delay bump (`delay + 4.1 + random * 3`).
pub fn rogue_gunner_blind_delay_next(delay: f64, random: f64) -> f64 {
    delay + ROGUE_GUNNER_BLIND_BUMP_BASE + random * ROGUE_GUNNER_BLIND_BUMP_VAR
}

/// Blind attack-finish stamp (`now + 2 * random`).
pub fn rogue_gunner_attack_finish(now: f64, random: f64) -> f64 {
    now + ROGUE_GUNNER_ATTACK_FINISH_VAR * random
}

/// Pain-window stamp (`painTime = now + 3`).
pub fn rogue_gunner_pain_time(now: f64) -> f64 {
    now + ROGUE_GUNNER_PAIN_WINDOW
}

/// `monsterJumpFinished`: classic checks the jump timestamp, rerelease
/// checks the jump clock (the rerelease forward-speed nudge mutates
/// body velocity via `game.move` and stays host remainder).
pub fn rogue_gunner_jump_finished(
    rerelease: bool,
    jump_time: f64,
    timestamp: f64,
    now: f64,
) -> bool {
    if rerelease {
        jump_time < now
    } else {
        now - timestamp > ROGUE_GUNNER_JUMP_WINDOW
    }
}

/// Decided grenade shot (`GunnerGrenade`): flash plus the deterministic
/// aim terms. Muzzle projection, the `angleVectorsRule` direction
/// (`forward + right * right_coeff + up * pitch`), the muzzleflash emit
/// and the `fireGrenade` spawn stay host-bound (never faked).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueGrenadePlan {
    pub flash: i32,
    pub right_coeff: f64,
    pub pitch: f64,
    pub aim: Vec3,
    pub distance: f64,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
}

/// Decided chaingun shot (`GunnerFire`): flash plus the fixed
/// `fireBullet(3, 4, 300, 500, 0)` spec. The `shot()` predicted
/// direction and the muzzleflash emit stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueChainPlan {
    pub flash: i32,
    pub damage: i32,
    pub pellets: i32,
    pub spread: i32,
    pub spread_y: i32,
    pub effects: i32,
}

/// Decided `gunner_duck_down`: the optional grenade shot plus the
/// rogue duck-down bounds top (`normalHeight - 32`) for the host hull
/// write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueDuckDownPlan {
    pub grenade: Option<RogueGrenadePlan>,
    pub bounds_max_z: f64,
}

/// Assemble the `createRogueGunnerDefinition` row (`{ ...gunnerDefinition,
/// moves, blindFire: true, ... }`); every field is the shared base gunner
/// row except `blind_fire` (`true`) and `expansion` (`rogue`).
pub fn rogue_gunner_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: ROGUE_GUNNER_CLASSNAME,
        kind: ROGUE_GUNNER_KIND,
        model: ROGUE_GUNNER_MODEL,
        health: ROGUE_GUNNER_HEALTH,
        gib_health: ROGUE_GUNNER_GIB,
        mass: ROGUE_GUNNER_MASS,
        bounds_min: NORMAL_BOUNDS_MIN,
        bounds_max: NORMAL_BOUNDS_MAX,
        scale: ROGUE_GUNNER_SCALE,
        initial_move: ROGUE_GUNNER_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// The single `createRogueGunnerDefinition` row.
pub fn rogue_gunner_definitions() -> Vec<Q2MonsterDefinition> {
    vec![rogue_gunner_definition()]
}

/// Executable registration rows: `(classname, think seed, initial move)`.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![(
        ROGUE_GUNNER_CLASSNAME,
        "gunner_run",
        ROGUE_GUNNER_INITIAL_MOVE,
    )]
}

/// Whether `classname` is this species (mirror of `is_live_species` in
/// the base layer).
pub fn is_live_species(classname: &str) -> bool {
    classname == ROGUE_GUNNER_CLASSNAME
}

/// Register the rogue gunner definition into a director (duplicate-safe:
/// already-registered classnames are skipped, mirroring
/// `register_base_monsters`). Returns the registered classnames.
/// Register before [`spawn_rogue_gunner`].
pub fn register_rogue_gunner(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in rogue_gunner_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Register the rogue gunner classname into a `Q2Foundation` (mirror of
/// `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_rogue_gunner_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Think callback names for the host scheduler (`ROGUE_GUNNER_THINK`).
pub fn think_callbacks() -> Vec<&'static str> {
    ROGUE_GUNNER_THINK.to_vec()
}

/// Touch callbacks: the rogue gunner defines none.
pub fn touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// Spawn one rogue gunner (register first via [`register_rogue_gunner`]).
/// Unknown classnames fail closed. The TS definition has no
/// `initialize` hook, so no skin/count stamp runs.
pub fn spawn_rogue_gunner(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    actor: u32,
    classname: &str,
    origin: [f64; 3],
    spawnflags: i32,
) -> Result<SpawnOutcome, String> {
    if !is_live_species(classname) {
        return Err(format!("Q2 monster is not registered: {classname}"));
    }
    director.spawn(host, actor, classname, origin, spawnflags, false)
}

// ---------------------------------------------------------------------------
// Executable definition handlers (`run`/`attack`/`pain`/`dodge`/`duck`/
// `blocked` + frame callbacks). Random draws mirror the TS order: a draw
// happens exactly when the JS `&&`/`||` chain reaches it.
// ---------------------------------------------------------------------------

/// `targetDistance` (`ai.ts`): classic is the origin-to-origin
/// length; rerelease is the axis-separated box distance.
fn rogue_gunner_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> f64 {
    let o = host.origin(actor);
    let e = host.origin(enemy);
    if !host.edition_rerelease() {
        let dx = e[0] - o[0];
        let dy = e[1] - o[1];
        let dz = e[2] - o[2];
        return (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let axis = |a: f64, amin: f64, amax: f64, b: f64, bmin: f64, bmax: f64| {
        (b + bmin - a - amax).max(0.0).max(a + amin - b - bmax)
    };
    let (amin, amax) = host.bounds(actor);
    let (bmin, bmax) = host.bounds(enemy);
    let dx = axis(o[0], amin[0], amax[0], e[0], bmin[0], bmax[0]);
    let dy = axis(o[1], amin[1], amax[1], e[1], bmin[1], bmax[1]);
    let dz = axis(o[2], amin[2], amax[2], e[2], bmin[2], bmax[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// `grenadeCheck`: enemy, height gate, 100-unit gate, then the muzzle
/// trace (`start -> target`, mask `0x6000003`). The muzzle projection
/// uses the host `projectFlash` seam over the edition muzzle table.
fn rogue_gunner_grenade_check(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    let (manual, blind_target, enemy) = match director.get(actor) {
        Some(m) => (m.manual_steering, m.blind_target, m.enemy),
        None => return false,
    };
    let enemy = match enemy {
        Some(e) => e,
        None => return false,
    };
    let origin = host.origin(actor);
    let (_, bounds_max) = host.bounds(actor);
    let (enemy_min, _) = host.bounds(enemy);
    let enemy_origin = host.origin(enemy);
    let target = if manual { blind_target } else { enemy_origin };
    let height_ok = gunner_grenade_height_gate(
        manual,
        origin[2] + bounds_max[2],
        origin[2] + host.view_height(actor),
        target[2],
        enemy_origin[2] + enemy_min[2],
    );
    if !height_ok {
        return false;
    }
    let dx = origin[0] - target[0];
    let dy = origin[1] - target[1];
    let dz = origin[2] - target[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if !gunner_grenade_distance_ok(distance) {
        return false;
    }
    let offset = muzzle_offset(host.edition_rerelease(), GRENADE_FLASH as usize)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = project_flash(origin, host.body_yaw(actor), offset);
    let trace = host.trace_visible(start, target, actor, ROGUE_GUNNER_TRACE_MASK);
    gunner_grenade_trace_ok(trace.fraction, trace.hit_actor == Some(enemy))
}

/// Executable `run` (`run`: `finishDodge` + base run).
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    director.finish_dodge(actor);
    let move_name = rogue_gunner_run(stand);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `attack` (blind or non-blind; `finishDodge` first).
/// Grenade traces use the host `trace_visible` seam; the blind-target
/// zero gate is verbatim. Returns the set move (`None` in the blind
/// branch, which sets the move internally exactly like TS).
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let (attack_state, blind_delay, blind_target, bad_area) = {
        let m = director.get(actor)?;
        (m.attack_state, m.blind_delay, m.blind_target, m.bad_area)
    };
    if attack_state == AttackState::Blind {
        let random = host.random();
        let bump = host.random();
        if let Some(m) = director.get_mut(actor) {
            m.blind_delay = rogue_gunner_blind_delay_next(blind_delay, bump);
        }
        if blind_target == [0.0, 0.0, 0.0] || random > gunner_blind_chance(blind_delay) {
            return None;
        }
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
        }
        if rogue_gunner_grenade_check(director, actor, &*host) {
            director.set_move(actor, "gunner_move_attack_grenade");
            let now = host.now();
            let finish = host.random();
            if let Some(m) = director.get_mut(actor) {
                m.attack_finished = rogue_gunner_attack_finish(now, finish);
            }
        }
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        return None;
    }
    let enemy = director.get(actor)?.enemy?;
    let distance = rogue_gunner_target_distance(&*host, actor, enemy);
    let close = distance < ROGUE_GUNNER_CLOSE_RANGE;
    // TS short-circuit: close/bad-area takes chain without the coin
    // draw; else one draw, then `grenadeCheck` only on `coin <= 0.5`.
    let (random, grenade_ok) = if close || bad_area {
        (0.0, false)
    } else {
        let random = host.random();
        let grenade_ok = random <= 0.5 && rogue_gunner_grenade_check(director, actor, &*host);
        (random, grenade_ok)
    };
    let move_name = gunner_attack_move(close || bad_area, random, grenade_ok);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `pain`: skin stamp first and unconditionally, then the
/// ground/window gates, sound and move. The sound draw happens only for
/// a taken ground pain (window clear and grounded); skill 3 still stamps
/// the window and plays the sound (TS returns before the move only).
pub fn execute_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (host.health(actor), m.max_health, m.pain_time, host.now())
    };
    if health < max_health / 2.0 {
        host.set_skin(actor, 1);
    }
    director.finish_dodge(actor);
    if !host.is_grounded(actor) || now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = rogue_gunner_pain_time(now);
    }
    let roll = host.random();
    let bit = ((roll * 0x8000 as f64).floor() as i64 & 1) != 0;
    host.emit_sound(actor, rogue_gunner_pain_sound(bit));
    if host.skill() == 3 {
        return None;
    }
    let move_name = gunner_pain_move(damage);
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = false;
    }
    if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
        // `rogueDuckUp` traits write runs here; the returned
        // `normalHeight` bounds top is the host hull remainder.
        let _ = live_rogue_duck_up(director, actor, host);
    }
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Species `duck`/`sidestep` for the live rogue dodge dispatch
/// (`rogueMonsterDodge` `duck`/`sidestep` parameters). The kept
/// signatures carry no director/host, so the adapter is a thunk: the
/// dispatch mutates the director state (`ducked`/`dodging`/
/// `attack_state`, plus the sidestep `rogueDuckUp`) and returns
/// `DodgeOutcome::Duck`/`Sidestep`, then [`execute_dodge`] runs the
/// matching species handler. The sequence matches TS exactly (the
/// dispatch calls the callback at most once, with no other effect
/// between the state writes and the callback).
struct RogueGunnerDodgeThunk;

impl RogueLiveDodgeCallbacks for RogueGunnerDodgeThunk {
    fn duck(&mut self, _eta: f64) {}
    fn sidestep(&mut self) {}
}

/// Executable `dodge` (`rogueMonsterDodge` with the gunner
/// `duck`/`sidestep` callbacks). `trace_end` is `trace.end` (`None` =
/// `trace === null`); the trace itself stays host-bound.
#[allow(clippy::too_many_arguments)]
pub fn execute_dodge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: u32,
    eta: f64,
    trace_end: Option<Vec3>,
    host: &mut dyn Q2MonsterHost,
) -> DodgeOutcome {
    let mut thunk = RogueGunnerDodgeThunk;
    let outcome = live_rogue_monster_dodge(
        director, actor, attacker, eta, trace_end, host, true, true, &mut thunk,
    );
    match outcome {
        DodgeOutcome::Duck => {
            let _ = execute_duck(director, actor, eta, host);
        }
        DodgeOutcome::Sidestep => {
            let _ = execute_sidestep(director, actor, host);
        }
        DodgeOutcome::None | DodgeOutcome::FoundTarget => {}
    }
    outcome
}

/// Executable `duck` (`duck` + `duckDown`): jumping is a no-op;
/// shooting above skill 0 unducks; otherwise the duck stamps
/// `duckWait`, fires the skill coin grenade, runs `rogueDuckDown`,
/// sets the duck frame and moves to `gunner_move_duck`. Returns the
/// grenade plan when the coin grenade fired.
pub fn execute_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    eta: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<RogueGrenadePlan> {
    let move_name = director.get(actor)?.current_move.name.clone();
    if gunner_is_jumping(&move_name) {
        return None;
    }
    let skill = host.skill();
    if gunner_is_shooting(&move_name) && skill != 0 {
        director.set_duck(actor, false);
        return None;
    }
    let now = host.now();
    let (_, wait) = gunner_duck(now, eta, skill, &move_name)?;
    if let Some(m) = director.get_mut(actor) {
        m.duck_wait = wait;
    }
    let down = execute_duck_down(director, actor, host);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = ROGUE_GUNNER_DUCK_FRAME as i32;
    }
    director.set_move(actor, "gunner_move_duck");
    down.grenade
}

/// Executable `sidestep` (`sidestep`): jumping is a no-op; shooting
/// above skill 0 clears `dodging`; already running is a no-op; else
/// move to `gunner_move_run`. Returns whether a move was set.
pub fn execute_sidestep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    let skill = host.skill();
    if gunner_is_jumping(&move_name) {
        return false;
    }
    if gunner_is_shooting(&move_name) && skill != 0 {
        if let Some(m) = director.get_mut(actor) {
            m.dodging = false;
        }
        return false;
    }
    if move_name == "gunner_move_run" {
        return false;
    }
    director.set_move(actor, "gunner_move_run");
    true
}

/// Executable `gunner_duck_down` (`duckDown`): duck flag, the
/// `skill >= 2` grenade coin (the draw happens only when
/// `skill >= 2`, exactly like the TS `&&` chain), then
/// `rogueDuckDown`. Returns the plan with the hull bounds top for the
/// host to apply.
pub fn execute_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> RogueDuckDownPlan {
    let fire = host.skill() >= 2 && host.random() > 0.5;
    let grenade = if fire {
        execute_gunner_grenade(director, actor, host)
    } else {
        None
    };
    let down: DuckDownOutcome = live_rogue_duck_down(director, actor, host);
    RogueDuckDownPlan {
        grenade,
        bounds_max_z: down.bounds_max_z,
    }
}

/// Executable `monster_duck_hold` (`rogueDuckHold`): hold the frame
/// until the duck window expires.
pub fn execute_duck_hold(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    live_rogue_duck_hold(director, actor, host)
}

/// Executable `monster_duck_up` (`rogueDuckUp`): release the duck. The
/// returned bounds top (`normalHeight`) is for the host hull write.
pub fn execute_duck_up(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckUpOutcome {
    live_rogue_duck_up(director, actor, host)
}

/// Executable `gunner_run` frame callback (`run`: `finishDodge` + base
/// run).
pub fn execute_gunner_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    execute_run(director, actor, host)
}

/// Executable `monster_done_dodge` (`finishDodge`).
pub fn execute_finish_dodge(director: &mut Q2MonsterDirector, actor: u32) {
    director.finish_dodge(actor);
}

/// Executable `blocked` (`rogueBlockedCheckShot` || platform, then the
/// jump by enemy height). The platform check (`distance`-traced) and
/// the jump trace (`blockedCheckJump(192, 40)`) stay host-bound: the
/// host passes `platform_hit` and the jump result (`"none"`/`"up"`/
/// `"down"`/`"turn"`), then the director applies the move. `attack` is
/// `context.attack()` (host decision, never invented).
pub fn execute_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    platform_hit: bool,
    jump_result: &str,
    host: &mut dyn Q2MonsterHost,
    attack: &mut dyn FnMut(),
) -> bool {
    let chance = blocked_shot_chance(host.skill());
    let shot = live_rogue_blocked_check_shot(director, actor, host, chance, attack);
    if shot || platform_hit {
        return true;
    }
    if jump_result == "none" {
        return false;
    }
    if let Some(enemy) = director.get(actor).and_then(|m| m.enemy) {
        // `blockedCheckJump` rerelease early gate (`jumpTime > now`
        // -> `"none"`): the director-owned clock is not visible to
        // the host verdict, so it is applied here.
        if host.edition_rerelease() {
            let jump_time = director.get(actor).map(|m| m.jump_time).unwrap_or(0.0);
            if jump_time > host.now() {
                return false;
            }
        }
        let own_z = host.origin(actor)[2];
        let enemy_z = host.origin(enemy)[2];
        director.finish_dodge(actor);
        // `blockedCheckJump` `startJump` stamp (`jumpTime = now + 3`)
        // for the up/down lanes.
        if host.edition_rerelease() && (jump_result == "up" || jump_result == "down") {
            let stamp = host.now() + JUMP_TIME_ACCUM;
            if let Some(m) = director.get_mut(actor) {
                m.jump_time = stamp;
            }
        }
        director.set_move(actor, gunner_jump_move(enemy_z, own_z));
    }
    true
}

/// Executable `GunnerGrenade` (`grenade`): decides flash/aim/pitch and
/// returns the host remainder behind a plan. Visibility is the
/// `ai.ts` `visible()` eye-to-eye `MASK_OPAQUE` trace
/// ([`rogue_visible`]). Host remainder: `projectFlash`,
/// `angleVectorsRule` direction, the muzzleflash emit and the
/// `fireGrenade` spawn (no seam; never faked).
pub fn execute_gunner_grenade(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<RogueGrenadePlan> {
    let (frame, manual, blind, enemy) = {
        let m = director.get(actor)?;
        (m.frame, m.manual_steering, m.blind_target, m.enemy)
    };
    let enemy = enemy?;
    let index = gunner_grenade_index(frame as i64);
    if index == 3 {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
    }
    let origin = host.origin(actor);
    let visible = rogue_visible(actor, enemy, &*host);
    let blind_targeting = manual && !visible;
    let point = if blind_targeting { blind } else { origin };
    if blind_targeting && point == [0.0, 0.0, 0.0] {
        return None;
    }
    let dx = point[0] - origin[0];
    let dy = point[1] - origin[1];
    let dz = point[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let lifted_z = gunner_grenade_aim_lift(distance, dz);
    let lifted_len = (dx * dx + dy * dy + lifted_z * lifted_z).sqrt();
    let pitch = if lifted_len == 0.0 {
        gunner_grenade_pitch(0.0)
    } else {
        gunner_grenade_pitch(lifted_z / lifted_len)
    };
    Some(RogueGrenadePlan {
        flash: gunner_grenade_flash(index),
        right_coeff: gunner_grenade_right_coeff(index),
        pitch,
        aim: [dx, dy, lifted_z],
        distance,
        damage: GUNNER_GRENADE_DAMAGE,
        speed: GUNNER_GRENADE_SPEED,
        radius: GUNNER_GRENADE_RADIUS,
        radius_damage: GUNNER_GRENADE_RADIUS_DAMAGE,
    })
}

/// Executable `GunnerFire` (frame callback): flash + fixed spec; no
/// enemy is a no-op (TS early-out on `enemyBody === null`).
pub fn execute_gunner_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<RogueChainPlan> {
    director.get(actor)?.enemy?;
    let frame = director.get(actor)?.frame;
    let (damage, pellets, spread, spread_y, effects) = GUNNER_CHAIN;
    Some(RogueChainPlan {
        flash: gunner_chain_flash(frame as i64),
        damage,
        pellets,
        spread,
        spread_y,
        effects,
    })
}

/// Executable `gunner_blind_check`: steer ideal yaw at the blind target
/// while manually steering.
pub fn execute_blind_check(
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
    // `vectorToAnglesRule(..., "native-ai")`: straight up/down is yaw 0.
    let yaw = if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        let yaw = dy.atan2(dx).to_degrees();
        if yaw < 0.0 {
            yaw + 360.0
        } else {
            yaw
        }
    };
    if let Some(m) = director.get_mut(actor) {
        m.ideal_yaw = yaw;
    }
}

/// Executable `gunner_jump_now` / `gunner_jump2_now`: stamp the jump
/// timestamp and return the velocity delta for the host to apply
/// through `add_velocity` (no fake hull write).
pub fn execute_jump_now(
    director: &mut Q2MonsterDirector,
    actor: u32,
    up: bool,
    host: &mut dyn Q2MonsterHost,
) -> [f64; 3] {
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.timestamp = now;
    }
    let (fwd, upv) = gunner_jump_velocity(up);
    let yaw = host.body_yaw(actor).to_radians();
    let delta = [yaw.cos() * fwd, yaw.sin() * fwd, upv];
    host.add_velocity(actor, delta);
    delta
}

/// Executable `gunner_jump_wait_land` (frame callback): step one frame
/// when grounded or the jump has finished.
pub fn execute_jump_wait_land(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (frame, jump_time, timestamp, now, rerelease) = match director.get(actor) {
        Some(m) => (
            m.frame,
            m.jump_time,
            m.timestamp,
            host.now(),
            host.edition_rerelease(),
        ),
        None => return,
    };
    let grounded = host.is_grounded(actor);
    let finished = rogue_gunner_jump_finished(rerelease, jump_time, timestamp, now);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = gunner_jump_wait_frame(frame as i64, grounded, finished) as i32;
    }
}

/// Executable `gunner_stand` (frame callback): the shared stand move.
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "gunner_move_stand");
    Some("gunner_move_stand")
}

/// Executable `gunner_fidget` (frame callback): draw only off the
/// stand ground (`!standGround && random <= 0.05` -> fidget move).
pub fn execute_fidget(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    if !stand && host.random() <= 0.05 {
        director.set_move(actor, "gunner_move_fidget");
        return Some("gunner_move_fidget");
    }
    None
}

/// Executable `gunner_idlesound` (frame callback).
pub fn execute_idle_sound(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, ROGUE_GUNNER_IDLE_SOUND);
}

/// Executable `gunner_opengun` (frame callback).
pub fn execute_opengun(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, ROGUE_GUNNER_OPENGUN_SOUND);
}

/// Executable `gunner_fire_chain` (frame callback).
pub fn execute_fire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "gunner_move_fire_chain");
    Some("gunner_move_fire_chain")
}

/// Executable `gunner_refire_chain` (frame callback): alive, visible
/// and a coin (`random <= 0.5`) refires; else end the chain.
pub fn execute_refire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    // `aliveEnemy && visible` (`ai.ts` eye-to-eye `MASK_OPAQUE`).
    let visible = match enemy {
        Some(e) => rogue_visible(actor, e, &*host),
        None => false,
    };
    let refire = alive && visible && host.random() <= 0.5;
    let move_name = if refire {
        "gunner_move_fire_chain"
    } else {
        "gunner_move_endfire_chain"
    };
    director.set_move(actor, move_name);
    move_name
}

/// Executable `sight` / `search` sounds (inherited from
/// `gunnerDefinition`).
pub fn execute_sight(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, ROGUE_GUNNER_SIGHT_SOUND);
}

/// Executable `search` sound.
pub fn execute_search(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, ROGUE_GUNNER_SEARCH_SOUND);
}

/// Executable `die` (inherited `beginDeath`: gib or the death move).
/// Gib spawns/corpse placement stay host-bound behind the stamps.
pub fn execute_die(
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
        host.emit_sound(actor, ROGUE_GUNNER_UDEATH_SOUND);
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, ROGUE_GUNNER_DEATH_SOUND);
    director.set_move(actor, "gunner_move_death");
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some("gunner_move_death")
}

/// Executable `gunner_dead` (`finishCorpse`): corpse bounds.
/// Server flag/motion/cancel stay host-bound.
pub fn execute_dead(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = crate::q2_base_common::CORPSE_BOUNDS.0;
    m.bounds_max = crate::q2_base_common::CORPSE_BOUNDS.1;
    m.dead = true;
    true
}
