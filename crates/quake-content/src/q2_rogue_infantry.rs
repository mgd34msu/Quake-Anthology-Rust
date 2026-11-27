// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue infantry tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-infantry.ts`
//! (`createRogueInfantryDefinition`): duck/sidestep rules and
//! machinegun flash.

/// Machinegun flash frame.
pub const MACHINEGUN_FLASH: i64 = 26;

/// Duck wait by skill.
pub fn duck_wait(skill: i32) -> f64 {
    if skill == 0 {
        1.0
    } else {
        0.1 * (3.0 - skill as f64)
    }
}

/// Jumping moves.
pub const JUMP_MOVES: &[&str] = &["infantry_move_jump", "infantry_move_jump2"];

/// Shooting moves (skill 0 ducks instead).
pub const SHOOTING_MOVES: &[&str] = &["infantry_move_attack1", "infantry_move_attack2"];

/// Whether a move is a jumping move.
pub fn is_jumping(move_: &str) -> bool {
    JUMP_MOVES.contains(&move_)
}

/// Whether a move is a shooting move.
pub fn is_shooting(move_: &str) -> bool {
    SHOOTING_MOVES.contains(&move_)
}

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

// ---------------------------------------------------------------------------
// Full `rogue-infantry.ts` fire/duck/jump behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): aim shot, muzzle projection,
// `fireBullet`, `monsterFlash`, sounds and the base `InfantryMachineGun`
// / `infantryAttack` callbacks stay host-bound. Every decision below
// (machinegun frame gate, duck/sidestep gates, fire-prep window,
// jump velocities, pain/blocked moves) is real TS logic.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Machinegun frame gate (`attak104`).
pub const INFANTRY_MACHINEGUN_FRAME: i64 = 187;
/// Machinegun fire parameters (`fireBullet(3, 4, 300, 500, 0)`).
pub const INFANTRY_MACHINEGUN: (i32, i32, i32, i32, i32) = (3, 4, 300, 500, 0);
/// Duck frame (`duck01`).
pub const INFANTRY_DUCK_FRAME: i64 = 120;
/// Jump/drop for `blockedCheckJump(192, 40)`.
pub const INFANTRY_JUMP_DROP: f64 = 192.0;
pub const INFANTRY_JUMP_HEIGHT: f64 = 40.0;
/// Pain window (`painTime + 3`).
pub const INFANTRY_PAIN_WINDOW: f64 = 3.0;

/// `machineGun`: the rogue burst only on `attak104`; otherwise the
/// base callback runs (`true` = rogue branch).
pub fn infantry_machinegun_rogue(frame: i64) -> bool {
    frame == INFANTRY_MACHINEGUN_FRAME
}

/// `infantry_fire_prep`: `pauseTime = now + ((floor(rand * 0x8000) & 15) + 4) * 0.1`.
pub fn infantry_fire_prep(now: f64, random: f64) -> f64 {
    now + ((((random * 0x8000 as f64).floor() as i64) & 15) + 4) as f64 * 0.1
}

/// `infantry_fire`: `holdFrame = now < pauseTime` after the burst.
pub fn infantry_fire_hold(now: f64, pause_time: f64) -> bool {
    now < pause_time
}

/// Duck outcome for the dodge callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryDuck {
    pub move_name: &'static str,
    pub next_frame: i64,
}

/// `duck`: jumping is a no-op; shooting above skill 0 unducks;
/// otherwise duck with `duckWait = now + eta + (skill 0 ? 1 : 0.1*(3-skill))`.
pub fn infantry_duck(
    now: f64,
    eta: f64,
    skill: i32,
    move_name: &str,
) -> Option<(InfantryDuck, f64)> {
    if is_jumping(move_name) {
        return None;
    }
    if is_shooting(move_name) && skill != 0 {
        return None;
    }
    let wait = now + eta + duck_wait(skill);
    Some((
        InfantryDuck {
            move_name: "infantry_move_duck",
            next_frame: INFANTRY_DUCK_FRAME,
        },
        wait,
    ))
}

/// `sidestep`: jumping/shooting no-ops; already running is a no-op.
pub fn infantry_sidestep(skill: i32, move_name: &str) -> Option<&'static str> {
    if is_jumping(move_name) {
        return None;
    }
    if is_shooting(move_name) && skill != 0 {
        return None;
    }
    if move_name == "infantry_move_run" {
        None
    } else {
        Some("infantry_move_run")
    }
}

/// Whether a duck/sidestep was skipped because the monster is shooting
/// above skill 0 (TS unducks / undodges in that branch).
pub fn infantry_shooting_skip(skill: i32, move_name: &str) -> bool {
    is_shooting(move_name) && skill != 0
}

/// `jumpNow`: forward + up velocity addends (low vs high jump).
pub fn infantry_jump_velocity(high: bool) -> (f64, f64) {
    if high {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Jump target: the higher enemy gets `jump2`.
pub fn infantry_jump_move(enemy_z: f64, own_z: f64) -> &'static str {
    if enemy_z > own_z {
        "infantry_move_jump2"
    } else {
        "infantry_move_jump"
    }
}

/// `pain`: `pain1`/`pain2` by the `0x8000` bit.
pub fn infantry_pain_move(bit_set: bool) -> &'static str {
    if bit_set {
        "infantry_move_pain2"
    } else {
        "infantry_move_pain1"
    }
}

/// `pain` sound for the same bit.
pub fn infantry_pain_sound(bit_set: bool) -> &'static str {
    if bit_set {
        "infantry/infpain2.wav"
    } else {
        "infantry/infpain1.wav"
    }
}

/// `infantry_jump_wait_land`: step one frame when grounded or the jump
/// has finished.
pub fn infantry_jump_wait_frame(frame: i64, grounded: bool, jump_finished: bool) -> i64 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

// ---------------------------------------------------------------------------
// Live definition / registration / spawn layer. Mirrors the sibling
// registration shapes (`q2_rogue_gunner` `rogue_gunner_definition` /
// `register_rogue_gunner` / `spawn_rogue_gunner`, `q2_rerelease_gunner`
// `execute_*`): the host registers the TS
// `createRogueInfantryDefinition` row into the director / foundation,
// then calls the `execute_*` entry points below. Kernels above stay (duck /
// sidestep / machinegun frame gate / fire-prep / jump / pain decisions);
// this layer wires them to the director/host seam in TS order.
// ---------------------------------------------------------------------------

use crate::q2_base_common::HUMANOID_BOUNDS;
use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_missionpack_rogue::{
    live_rogue_blocked_check_shot, live_rogue_duck_down, live_rogue_duck_hold, live_rogue_duck_up,
    live_rogue_monster_dodge, DodgeOutcome, DuckDownOutcome, DuckUpOutcome,
    RogueLiveDodgeCallbacks,
};
use crate::q2_monster_director::{
    project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost, SpawnOutcome,
};

/// Rogue infantry classname.
pub const ROGUE_INFANTRY_CLASSNAME: &str = "monster_infantry";
/// Rogue infantry kind.
pub const ROGUE_INFANTRY_KIND: &str = "infantry";
/// Rogue infantry model.
pub const ROGUE_INFANTRY_MODEL: &str = "models/monsters/infantry/tris.md2";
/// Rogue infantry initial move.
pub const ROGUE_INFANTRY_INITIAL_MOVE: &str = "infantry_move_stand";
/// Rogue infantry health.
pub const ROGUE_INFANTRY_HEALTH: f64 = 100.0;
/// Rogue infantry gib health.
pub const ROGUE_INFANTRY_GIB: f64 = -40.0;
/// Rogue infantry mass.
pub const ROGUE_INFANTRY_MASS: f64 = 200.0;
/// Rogue infantry scale.
pub const ROGUE_INFANTRY_SCALE: f64 = 1.0;
/// Clear-shot trace mask for the rerelease `infantryAttack` (`0x42004003`).
pub const ROGUE_INFANTRY_CLEAR_MASK: i32 = 0x4200_4003;
/// Jump-finished classic window (`now - timestamp > 3`).
pub const ROGUE_INFANTRY_JUMP_WINDOW: f64 = 3.0;
/// Rerelease attack3 next frame (`attak405`).
pub const ROGUE_INFANTRY_ATTAK405: i32 = 244;

/// Sight sound (`infantrySight` classic / rerelease coin head).
pub const ROGUE_INFANTRY_SIGHT_SOUND: &str = "infantry/infsght1.wav";
/// Search sound (`infantrySight` rerelease coin tail).
pub const ROGUE_INFANTRY_SEARCH_SOUND: &str = "infantry/infsrch1.wav";
/// Idle/fidget sound (`idle`).
pub const ROGUE_INFANTRY_IDLE_SOUND: &str = "infantry/infidle1.wav";
/// Cocked-gun sound (`infantry_cock_gun`).
pub const ROGUE_INFANTRY_COCK_SOUND: &str = "infantry/infatck3.wav";
/// Death sounds (`infantryDie` non-gib: `n == 1` picks `infdeth1`).
pub const ROGUE_INFANTRY_DEATH1_SOUND: &str = "infantry/infdeth1.wav";
pub const ROGUE_INFANTRY_DEATH2_SOUND: &str = "infantry/infdeth2.wav";
/// Gib sound (`infantryDie` gib).
pub const ROGUE_INFANTRY_UDEATH_SOUND: &str = "misc/udeath.wav";

/// `callbacks` table (TS order: base `infantryCallbacks`, then the rogue
/// overrides/additions). Overridden names keep their base positions; the
/// new names (`monster_done_dodge`, `monster_duck_down`/`hold`/`up`,
/// `infantry_fire_prep`) append, mirroring JS object-spread order.
pub const ROGUE_INFANTRY_THINK: &[&str] = &[
    "infantry_stand",
    "infantry_run",
    "InfantryMachineGun",
    "infantry_fire",
    "infantry_dead",
    "infantry_cock_gun",
    "infantry_set_firetime",
    "infantry_swing",
    "infantry_smack",
    "infantry_duck_down",
    "infantry_duck_hold",
    "infantry_duck_up",
    "infantry_shrink",
    "infantry_attack4_refire",
    "infantry_jump_now",
    "infantry_jump2_now",
    "infantry_jump_wait_land",
    "monster_done_dodge",
    "monster_duck_down",
    "monster_duck_hold",
    "monster_duck_up",
    "infantry_fire_prep",
];

/// Base `run` (`infantryRun`): stand by `standGround`. The rogue `run`
/// wrapper always runs `finishDodge` first (see [`execute_run`]).
pub fn rogue_infantry_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "infantry_move_stand"
    } else {
        "infantry_move_run"
    }
}

/// `monsterJumpFinished`: classic checks the jump timestamp, rerelease
/// checks the jump clock (the forward-speed nudge mutates body velocity
/// via `game.move` and stays host remainder).
pub fn rogue_infantry_jump_finished(
    rerelease: bool,
    jump_time: f64,
    timestamp: f64,
    now: f64,
) -> bool {
    if rerelease {
        jump_time < now
    } else {
        now - timestamp > ROGUE_INFANTRY_JUMP_WINDOW
    }
}

/// Decided rogue machinegun shot (`InfantryMachineGun` on `attak104`):
/// flash plus the fixed `fireBullet(3, 4, 300, 500, 0)` spec and the
/// `shot()` start/direction. The muzzleflash emit and the `fireBullet`
/// spawn stay host-bound (never faked).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueInfantryShotPlan {
    pub flash: i32,
    pub start: Vec3,
    pub direction: Vec3,
    pub damage: i32,
    pub pellets: i32,
    pub spread: i32,
    pub spread_y: i32,
    pub effects: i32,
}

/// Assemble the `createRogueInfantryDefinition` row (classname
/// `monster_infantry`, kind `infantry`, `humanoidBounds`, stand initial
/// move); expansion is `rogue` (TS moves/callbacks override the base
/// infantry row).
pub fn rogue_infantry_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: ROGUE_INFANTRY_CLASSNAME,
        kind: ROGUE_INFANTRY_KIND,
        model: ROGUE_INFANTRY_MODEL,
        health: ROGUE_INFANTRY_HEALTH,
        gib_health: ROGUE_INFANTRY_GIB,
        mass: ROGUE_INFANTRY_MASS,
        bounds_min: HUMANOID_BOUNDS.0,
        bounds_max: HUMANOID_BOUNDS.1,
        scale: ROGUE_INFANTRY_SCALE,
        initial_move: ROGUE_INFANTRY_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// The single `createRogueInfantryDefinition` row.
pub fn rogue_infantry_definitions() -> Vec<Q2MonsterDefinition> {
    vec![rogue_infantry_definition()]
}

/// Executable registration rows: `(classname, think seed, initial move)`.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![(
        ROGUE_INFANTRY_CLASSNAME,
        "infantry_run",
        ROGUE_INFANTRY_INITIAL_MOVE,
    )]
}

/// Whether `classname` is this species (mirror of `is_live_species` in
/// the base layer).
pub fn is_live_species(classname: &str) -> bool {
    classname == ROGUE_INFANTRY_CLASSNAME
}

/// Register the rogue infantry definition into a director (duplicate-safe:
/// already-registered classnames are skipped, mirroring
/// `register_base_monsters`). Returns the registered classnames.
/// Register before [`spawn_rogue_infantry`].
pub fn register_rogue_infantry(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in rogue_infantry_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Register the rogue infantry classname into a `Q2Foundation` (mirror of
/// `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_rogue_infantry_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Think callback names for the host scheduler (`ROGUE_INFANTRY_THINK`).
pub fn think_callbacks() -> Vec<&'static str> {
    ROGUE_INFANTRY_THINK.to_vec()
}

/// Touch callbacks: the rogue infantry defines none.
pub fn touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// Spawn one rogue infantry (register first via
/// [`register_rogue_infantry`]). Unknown classnames fail closed. The TS
/// definition has no `initialize` hook, so no skin/count stamp runs.
pub fn spawn_rogue_infantry(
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
// Executable definition handlers (`run`/`attack`/`idle`/`pain`/`dodge`/
// `duck`/`blocked`/`die` + frame callbacks). Random draws mirror the TS
// order: a draw happens exactly when the JS `&&`/`||` chain reaches it.
// ---------------------------------------------------------------------------

/// `targetDistance`: classic origin distance.
fn rogue_infantry_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> f64 {
    let o = host.origin(actor);
    let e = host.origin(enemy);
    let dx = e[0] - o[0];
    let dy = e[1] - o[1];
    let dz = e[2] - o[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// `clearShot` (`ai.ts`) for the rerelease `infantryAttack`: muzzle-
/// projected trace to the enemy eye (blind target when blind/manual/lost-
/// sight) with the enemy-origin fallback. The muzzle projection uses the
/// host `projectFlash` seam over muzzle 26.
fn rogue_infantry_clear_shot(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    let (attack_state, blind_target, manual_steering, lost_sight, ideal_yaw, enemy) =
        match director.get(actor) {
            Some(m) => (
                m.attack_state,
                m.blind_target,
                m.manual_steering,
                m.lost_sight,
                m.ideal_yaw,
                m.enemy,
            ),
            None => return false,
        };
    let Some(e) = enemy else {
        return false;
    };
    let enemy_origin = host.origin(e);
    let eye = [
        enemy_origin[0],
        enemy_origin[1],
        enemy_origin[2]
            + if host.is_player(e) {
                host.view_height(e)
            } else {
                22.0
            },
    ];
    let offset = muzzle_offset(host.edition_rerelease(), MACHINEGUN_FLASH as usize)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = project_flash(host.origin(actor), ideal_yaw, offset);
    let blind = attack_state == AttackState::Blind || manual_steering || lost_sight;
    let clear = |end: [f64; 3]| -> bool {
        let tr = host.trace_visible(start, end, actor, ROGUE_INFANTRY_CLEAR_MASK);
        if tr.hit_actor == Some(e) {
            return true;
        }
        if let Some(hit) = tr.hit_actor {
            if host.is_player(hit) {
                return true;
            }
        }
        tr.fraction > 0.8
    };
    if clear(if blind { blind_target } else { eye }) {
        return true;
    }
    !blind && clear(enemy_origin)
}

/// Executable `run` (`run`: `finishDodge` + base run).
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    director.finish_dodge(actor);
    let move_name = rogue_infantry_run(stand);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `infantry_run` frame callback (`run` wrapper).
pub fn execute_infantry_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    execute_run(director, actor, host)
}

/// Executable `infantry_stand` (`infantryStand`).
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "infantry_move_stand");
    Some("infantry_move_stand")
}

/// Executable `infantry_walk` (`infantryWalk`).
pub fn execute_walk(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.set_move(actor, "infantry_move_walk");
    Some("infantry_move_walk")
}

/// Executable `sight` (`infantrySight`): classic always sight; rerelease
/// `random < 0.5` sight else search (the draw happens only on rerelease).
pub fn execute_sight(actor: u32, host: &mut dyn Q2MonsterHost) {
    let sound = if !host.edition_rerelease() || host.random() < 0.5 {
        ROGUE_INFANTRY_SIGHT_SOUND
    } else {
        ROGUE_INFANTRY_SEARCH_SOUND
    };
    host.emit_sound(actor, sound);
}

/// Executable `attack` (`attack`: `finishDodge` + `infantryAttack`).
/// The rogue `infantry_cock_gun` override never sets `cocked`, so the
/// rerelease attack always takes the `random <= 0.1` (attack5) vs attack3
/// branch. Clear-shot traces use the host `trace_visible` seam. Returns
/// the set move (`None` when the rerelease clear-shot gate refuses).
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let rerelease = host.edition_rerelease();
    let enemy = director.get(actor)?.enemy?;
    let distance = rogue_infantry_target_distance(&*host, actor, enemy);
    if !rerelease {
        let move_name = crate::q2_infantry::infantry_attack_move_classic(distance);
        director.set_move(actor, move_name);
        return Some(move_name);
    }
    let now = host.now();
    let melee_time = director.get(actor).map(|m| m.melee_time).unwrap_or(0.0);
    if distance <= 20.0 && melee_time <= now {
        director.set_move(actor, "infantry_move_attack2");
        return Some("infantry_move_attack2");
    }
    if !rogue_infantry_clear_shot(director, actor, &*host) {
        return None;
    }
    let rand = host.random();
    if rand <= 0.1 {
        director.set_move(actor, "infantry_move_attack5");
        Some("infantry_move_attack5")
    } else {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = ROGUE_INFANTRY_ATTAK405;
        }
        director.set_move(actor, "infantry_move_attack3");
        Some("infantry_move_attack3")
    }
}

/// Executable `idle` (`idle`): sound plus the fidget move (no rerelease
/// enemy gate; the rogue `idle` always fidgets).
pub fn execute_idle(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    host.emit_sound(actor, ROGUE_INFANTRY_IDLE_SOUND);
    director.set_move(actor, "infantry_move_fidget");
    Some("infantry_move_fidget")
}

/// Executable `pain`: `damagedSkin` first and unconditionally, then the
/// ground/window gates. Skill 3 stamps the window and returns before
/// the random draw (no move, no sound).
pub fn execute_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (host.health(actor), m.max_health, m.pain_time, host.now())
    };
    if health < max_health / 2.0 {
        host.set_skin(actor, 1);
    }
    if !host.is_grounded(actor) {
        return None;
    }
    director.finish_dodge(actor);
    if now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + INFANTRY_PAIN_WINDOW;
    }
    if host.skill() == 3 {
        return None;
    }
    let roll = host.random();
    let bit = ((roll * 0x8000 as f64).floor() as i64 & 1) != 0;
    let move_name = infantry_pain_move(bit);
    director.set_move(actor, move_name);
    host.emit_sound(actor, infantry_pain_sound(bit));
    if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
        // `rogueDuckUp` traits write runs here; the returned
        // `normalHeight` bounds top is the host hull remainder.
        let _ = live_rogue_duck_up(director, actor, host);
    }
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
struct RogueInfantryDodgeThunk;

impl RogueLiveDodgeCallbacks for RogueInfantryDodgeThunk {
    fn duck(&mut self, _eta: f64) {}
    fn sidestep(&mut self) {}
}

/// Executable `dodge` (`rogueMonsterDodge` with the infantry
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
    let mut thunk = RogueInfantryDodgeThunk;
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

/// Executable `duck` (`duck` + `duckDown`): jumping is a no-op (the TS
/// outer `duck` still returns `true`); shooting above skill 0 unducks
/// (returns `false`); otherwise the duck stamps `duckWait`, runs
/// `rogueDuckDown`, sets the duck frame and moves to
/// `infantry_move_duck`. Returns whether the duck move was set.
pub fn execute_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    eta: f64,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    if is_jumping(&move_name) {
        return false;
    }
    let skill = host.skill();
    if is_shooting(&move_name) && skill != 0 {
        director.set_duck(actor, false);
        return false;
    }
    let now = host.now();
    let (_, wait) = match infantry_duck(now, eta, skill, &move_name) {
        Some(v) => v,
        None => return false,
    };
    if let Some(m) = director.get_mut(actor) {
        m.duck_wait = wait;
    }
    let _ = execute_duck_down(director, actor, host);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = INFANTRY_DUCK_FRAME as i32;
    }
    director.set_move(actor, "infantry_move_duck");
    true
}

/// Executable `sidestep` (`sidestep`): jumping is a no-op; shooting
/// above skill 0 clears `dodging`; already running is a no-op; else
/// move to `infantry_move_run`. Returns whether a move was set.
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
    if is_jumping(&move_name) {
        return false;
    }
    if is_shooting(&move_name) && skill != 0 {
        if let Some(m) = director.get_mut(actor) {
            m.dodging = false;
        }
        return false;
    }
    if move_name == "infantry_move_run" {
        return false;
    }
    director.set_move(actor, "infantry_move_run");
    true
}

/// Executable `monster_duck_down` (`rogueDuckDown`): duck flag and the
/// `duckWait` arm. Returns the outcome with the hull bounds top
/// (`normalHeight - 32`) for the host to apply.
pub fn execute_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckDownOutcome {
    live_rogue_duck_down(director, actor, host)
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

/// Executable `monster_done_dodge` (`finishDodge`).
pub fn execute_finish_dodge(director: &mut Q2MonsterDirector, actor: u32) {
    director.finish_dodge(actor);
}

/// Executable `blocked` (`rogueBlockedCheckShot`, then the jump by
/// enemy height, then `blockedCheckPlatform`). The jump trace
/// (`blockedCheckJump(192, 40)`) and the platform check
/// (`distance`-traced) stay host-bound: the host passes `platform_hit`
/// and the jump result (`"none"`/`"up"`/`"down"`/`"turn"`), then the
/// director applies the move. `attack` is `context.attack()` (host
/// decision, never invented).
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
    if shot {
        return true;
    }
    if jump_result != "none" {
        if let Some(enemy) = director.get(actor).and_then(|m| m.enemy) {
            let own_z = host.origin(actor)[2];
            let enemy_z = host.origin(enemy)[2];
            director.finish_dodge(actor);
            director.set_move(actor, infantry_jump_move(enemy_z, own_z));
        }
        return true;
    }
    platform_hit
}

/// Executable `InfantryMachineGun` (`machineGun`): the rogue burst only
/// on `attak104`; otherwise the base `infantryCallbacks.InfantryMachineGun`
/// runs. Returns `None` for the base branch (host remainder). The
/// `shot()` aim (`flash 26`, lead `-0.2`) runs through the host
/// `projectFlash` seam; the `fireBullet` spawn and `monsterFlash` emit
/// stay host-bound behind the returned plan.
pub fn execute_machine_gun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<RogueInfantryShotPlan> {
    let frame = director.get(actor)?.frame;
    if !infantry_machinegun_rogue(frame as i64) {
        return None;
    }
    let enemy = director.get(actor)?.enemy?;
    let origin = host.origin(actor);
    let offset = muzzle_offset(host.edition_rerelease(), MACHINEGUN_FLASH as usize)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = project_flash(origin, host.body_yaw(actor), offset);
    let enemy_origin = host.origin(enemy);
    let enemy_velocity = host.velocity(enemy);
    let eye = [
        enemy_origin[0] + enemy_velocity[0] * -0.2,
        enemy_origin[1] + enemy_velocity[1] * -0.2,
        enemy_origin[2]
            + enemy_velocity[2] * -0.2
            + if host.is_player(enemy) {
                host.view_height(enemy)
            } else {
                22.0
            },
    ];
    let dx = eye[0] - start[0];
    let dy = eye[1] - start[1];
    let dz = eye[2] - start[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    let direction = if len < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [dx / len, dy / len, dz / len]
    };
    let (damage, pellets, spread, spread_y, effects) = INFANTRY_MACHINEGUN;
    Some(RogueInfantryShotPlan {
        flash: MACHINEGUN_FLASH as i32,
        start,
        direction,
        damage,
        pellets,
        spread,
        spread_y,
        effects,
    })
}

/// Executable `infantry_fire_prep`: `pauseTime` stamp.
pub fn execute_fire_prep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> f64 {
    let now = host.now();
    let random = host.random();
    let pause = infantry_fire_prep(now, random);
    if let Some(m) = director.get_mut(actor) {
        m.pause_time = pause;
    }
    pause
}

/// Executable `infantry_fire`: the burst plus the `holdFrame` update
/// (`now < pauseTime`). Returns the burst plan (`None` on the base
/// branch).
pub fn execute_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<RogueInfantryShotPlan> {
    let plan = execute_machine_gun(director, actor, host);
    let now = host.now();
    let pause = director.get(actor).map(|m| m.pause_time).unwrap_or(0.0);
    if let Some(m) = director.get_mut(actor) {
        m.hold_frame = infantry_fire_hold(now, pause);
    }
    plan
}

/// Executable `infantry_cock_gun` (rogue override: sound only; no pause,
/// no `cocked` stamp).
pub fn execute_cock_gun(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, ROGUE_INFANTRY_COCK_SOUND);
}

/// Executable `infantry_jump_now` / `infantry_jump2_now` (`jumpNow`):
/// stamp the jump timestamp and return the velocity delta for the host
/// to apply through `add_velocity` (no fake hull write).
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
    let (fwd, upv) = infantry_jump_velocity(up);
    let yaw = host.body_yaw(actor).to_radians();
    let delta = [yaw.cos() * fwd, yaw.sin() * fwd, upv];
    host.add_velocity(actor, delta);
    delta
}

/// Executable `infantry_jump_now` (low jump).
pub fn execute_jump(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> [f64; 3] {
    execute_jump_now(director, actor, false, host)
}

/// Executable `infantry_jump2_now` (high jump).
pub fn execute_jump2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> [f64; 3] {
    execute_jump_now(director, actor, true, host)
}

/// Executable `infantry_jump_wait_land` (frame callback): step one frame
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
    let finished = rogue_infantry_jump_finished(rerelease, jump_time, timestamp, now);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = infantry_jump_wait_frame(frame as i64, grounded, finished) as i32;
    }
}

/// `die` outcome: optional death move plus the rerelease head-toss coin
/// (drawn only on the rerelease non-gib path when `n != 2`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueInfantryDie {
    pub move_name: Option<&'static str>,
    pub head_toss: bool,
}

/// Executable `die` (inherited `infantryDie`: gib or the death move).
/// Gib spawns/corpse placement stay host-bound behind the stamps. The
/// `dead_means_twenty` input is the TS `dead && meansOfDeath === 20`
/// rerelease gib gate (the host `reaction.cause` seam, never invented).
pub fn execute_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    dead_means_twenty: bool,
) -> RogueInfantryDie {
    let (health, gib_health, dead) = {
        let m = match director.get(actor) {
            Some(m) => m,
            None => {
                return RogueInfantryDie {
                    move_name: None,
                    head_toss: false,
                }
            }
        };
        (host.health(actor), m.gib_health, m.dead)
    };
    let rerelease = host.edition_rerelease();
    let should_gib = health <= gib_health || (rerelease && dead && dead_means_twenty);
    if dead && !should_gib {
        return RogueInfantryDie {
            move_name: None,
            head_toss: false,
        };
    }
    if should_gib {
        host.emit_sound(actor, ROGUE_INFANTRY_UDEATH_SOUND);
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return RogueInfantryDie {
            move_name: None,
            head_toss: false,
        };
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    let rand = host.random();
    let move_name = crate::q2_infantry::infantry_die_move(rand);
    director.set_move(actor, move_name);
    host.emit_sound(
        actor,
        if move_name == "infantry_move_death2" {
            ROGUE_INFANTRY_DEATH1_SOUND
        } else {
            ROGUE_INFANTRY_DEATH2_SOUND
        },
    );
    let head_toss = rerelease && move_name != "infantry_move_death3" && host.random() <= 0.25;
    RogueInfantryDie {
        move_name: Some(move_name),
        head_toss,
    }
}

/// Executable `infantry_dead` (`finishCorpse`): corpse bounds.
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
