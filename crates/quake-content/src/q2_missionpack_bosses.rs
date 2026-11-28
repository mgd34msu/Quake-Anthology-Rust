// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack boss/arsenal kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/boss5.ts` and `rogue-arsenal.ts`.
//! AI wiring, trace, and weapons stay host-bound.

/// Boss5 species stats.
pub const BOSS5_HEALTH: f64 = 1500.0;
pub const BOSS5_GIB: f64 = -500.0;
pub const BOSS5_MASS: f64 = 800.0;
pub const BOSS5_SCALE: f64 = 1.0;
pub const BOSS5_MODEL: &str = "models/monsters/boss5/tris.md2";
pub const BOSS5_CLASSNAME: &str = "monster_boss5";
pub const BOSS5_KIND: &str = "boss5";
pub const BOSS5_INITIAL_MOVE: &str = "boss5_move_stand";
/// Boss5 attack: within 160 or 30% chance -> attack1, else attack2.
pub const BOSS5_CLOSE: f64 = 160.0;
pub const BOSS5_CHANCE: f64 = 0.3;
/// Boss5 pain: <=10 pain1, <=25 pain2, else pain3.
pub fn boss5_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
/// Boss5 small-pain gate: <=25 needs random >= 0.2 to react.
pub const BOSS5_SMALL: f64 = 25.0;
pub const BOSS5_SMALL_CHANCE: f64 = 0.2;
/// Boss5 follow-up attack: visible and 90% chance.
pub const BOSS5_FOLLOW: f64 = 0.9;

/// Rogue arsenal lead chance: 0.2 + (3 - skill) * 0.15.
pub fn arsenal_chance(skill: i32) -> f64 {
    0.2 + (3 - skill) as f64 * 0.15
}
/// Rogue arsenal pain mirrors tank (<=30 pain1, <=60 pain2, else pain3).
pub fn arsenal_pain(damage: f64) -> i32 {
    if damage <= 30.0 {
        1
    } else if damage <= 60.0 {
        2
    } else {
        3
    }
}
/// Rogue arsenal chick variant model.
pub const ARSENAL_CHICK_MODEL: &str = "models/monsters/bitch2/tris.md2";
/// Rogue arsenal tank commander (skill>=2, 0.4 chance gate).
pub const ARSENAL_SKILL: i32 = 2;
pub const ARSENAL_CHANCE: f64 = 0.4;
/// Rogue arsenal chick long-range fire: beyond 80, 0.6 + 0.05*skill.
pub const ARSENAL_RANGE: f64 = 80.0;
/// Xatrix infantry species stats.
pub const INFANTRY_HEALTH: f64 = 100.0;
pub const INFANTRY_GIB: f64 = -40.0;
pub const INFANTRY_MASS: f64 = 200.0;
pub const INFANTRY_SCALE: f64 = 1.0;
pub const INFANTRY_MODEL: &str = "models/monsters/infantry/tris.md2";
pub const INFANTRY_CLASSNAME: &str = "monster_infantry";
pub const INFANTRY_KIND: &str = "infantry";
pub const INFANTRY_INITIAL_MOVE: &str = "infantry_move_stand";

// ---------------------------------------------------------------------------
// Live execution layer: boss5 death/explosion and rogue arsenal (Tank/Maiden
// that is, the reprisal chick). Port of the live `boss5.ts` death-side
// callbacks and all of `rogue-arsenal.ts` (`createRogueArsenalMonsters`)
// that the kernels above and the sibling live layers do not already cover,
// following the sibling registration/dispatch pattern: named think
// tables, `(classname, think, initial move)` registration rows, and
// `execute_*` state machines over [`Q2MonsterDirector`] +
// [`Q2MonsterHost`]. Host wiring (rogue packs) is documented at the
// bottom; the orchestrator owns `lib.rs`.
//
// Already ported elsewhere and reused by import, not repeated:
// - boss5 `run`/`search`/`attack`/`pain`/`die` and `boss5Rocket` /
//   `boss5MachineGun` / `boss5_reattack1` live in
//   [`crate::q2_missionpack_live_ai`] (`run_dispatch`, `search_dispatch`,
//   `boss5_attack_move`, `pain_dispatch`, `die_dispatch`,
//   `execute_carrier_boss5`); boss5 shield power armor lives in
//   [`crate::q2_species_live`].
// - rogue `blocked` legs (`rogueBlockedCheckShot`, the blocked chance,
//   `rogueDuckDown`/`Hold`/`Up`, `rogueMonsterDodge`, `sourceTraceWorld`)
//   live in [`crate::q2_missionpack_rogue`]; `blockedCheckPlatform` and
//   `monsterFlash` in [`crate::q2_rerelease_common`]; base
//   `tank_refire_rocket` (`skill >= 2`), base tank/chick pain and attack
//   kernels and the base `TankMachineGun`/`chick_run` behavior in
//   [`crate::q2_base_monsters`]; blind-fire chances and the tank rocket
//   flash in [`crate::q2_rerelease_tank`].
//
// HOST REMAINDER (documented, not faked): world traces stay behind
// `Q2MonsterHost::trace_visible` (which cannot report the TS
// `startSolid`/`allSolid` arms; those reduce to `fraction < 0.5` here);
// hull writes behind `game.move` (corpse bounds, duck bounds tops) have
// no seam, so executors return the exact bounds for the host to apply;
// `fireRocket` shots are returned as fire specs (the host fires them
// through `MissionPackBallistics::fire_rocket` as the boss5 rocket
// executor does); gib spawns, the loop-stop, the scheduled re-entry and
// the `ignoreShots`/`count` writes with no director field are returned
// as outcome data for the host.
// ---------------------------------------------------------------------------

use crate::q2_base_monsters::{
    chick_pain_sound, chick_run_move, tank_attack_move, tank_pain, tank_pain_blocked,
    tank_pain_frame_blocked, tank_refire_rocket,
};
use crate::q2_chick_heat::{chick_heat_pain_move, CHICK_HEAT_BASE_CLASSNAME, HEAT_MUZZLE_FRAME};
use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_missionpack_frames::ROGUE_CHICK_FRAME_MAP;
use crate::q2_missionpack_rogue::{
    live_rogue_blocked_check_shot, live_rogue_duck_down, live_rogue_duck_hold, live_rogue_duck_up,
    live_rogue_monster_dodge, native_right, rogue_blocked_chance, source_trace_world, DodgeOutcome,
    DuckDownOutcome, DuckUpOutcome, RogueLiveDodgeCallbacks, TraceHit,
};
use crate::q2_monster_director::{
    project_flash, AttackState, HostTraceResult, Q2MonsterDirector, Q2MonsterHost, SpawnOutcome,
};
use crate::q2_rerelease_frames::TANK_FRAME_MAP;
use crate::q2_rerelease_tank::{
    blind_chance, execute_tank_machinegun, tank_rocket_flash, TankMachineGunPlan,
    COMMANDER_CLASSNAME, COMMANDER_GIB, COMMANDER_HEALTH, TANK_CLASSNAME, TANK_GIB, TANK_HEALTH,
    TANK_MASS, TANK_MODEL,
};

/// Boss5 named callbacks (TS `callbacks` keys). `boss5_run`,
/// `boss5_reattack1`, `boss5Rocket` and `boss5MachineGun` route to
/// [`crate::q2_missionpack_live_ai`]; `BossExplode2`, `TreadSound2` and
/// `boss5_dead` route to this layer.
pub const BOSS5_THINK: &[&str] = &[
    "boss5_run",
    "BossExplode2",
    "TreadSound2",
    "boss5_dead",
    "boss5_reattack1",
    "boss5Rocket",
    "boss5MachineGun",
];

/// Rogue tank named callbacks (TS declaration order). Same keys as the
/// base `TANK_CALLBACKS` (`{ ...tankDefinition.callbacks, TankRocket,
/// TankMachineGun, tank_refire_rocket }` only overrides same-key bodies).
#[rustfmt::skip]
pub const ARSENAL_TANK_THINK: &[&str] = &[
    "tank_stand", "tank_walk", "tank_run", "tank_footstep", "tank_thud",
    "tank_windup", "TankStrike", "tank_dead", "tank_poststrike",
    "tank_doattack_rocket", "tank_reattack_blaster", "tank_refire_rocket",
    "TankBlaster", "TankRocket", "TankMachineGun",
];

/// Rogue chick named callbacks (TS declaration order). Base
/// `CHICK_CALLBACKS` keys first (`{ ...chickDefinition.callbacks, chick_run,
/// monster_duck_down/hold/up, ChickRocket, chick_rerocket }` overrides
/// `chick_run`/`ChickRocket`/`chick_rerocket` in place and appends the
/// rogue duck bodies under new `monster_duck_*` keys, which the
/// `chick_move_duck` frames invoke), then the shared `monster_done_dodge`
/// the `chick_move_run` frames invoke (sibling rogue-think order).
#[rustfmt::skip]
pub const ARSENAL_CHICK_THINK: &[&str] = &[
    "chick_stand", "chick_run", "chick_dead", "ChickMoan", "chick_fidget",
    "chick_duck_down", "chick_duck_hold", "chick_duck_up",
    "Chick_PreAttack1", "ChickReload", "ChickRocket", "ChickSlash",
    "chick_attack1", "chick_slash", "chick_rerocket", "chick_reslash",
    "monster_done_dodge", "monster_duck_down", "monster_duck_hold",
    "monster_duck_up",
];

/// Live registration rows: (classname, think seed, initial move).
/// The rogue arsenal definitions shadow the base tank/chick rows under
/// rogue registry (see [`register_arsenal`]); the think seeds mirror
/// the sibling rerelease-tank / chick layers.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (TANK_CLASSNAME, "tank_reattack_blaster", "tank_move_stand"),
        (
            COMMANDER_CLASSNAME,
            "tank_reattack_blaster",
            "tank_move_stand",
        ),
        (CHICK_HEAT_BASE_CLASSNAME, "chick_run", "chick_move_stand"),
    ]
}

/// Whether a classname is in this layer's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

/// Look up one named frame in the tank frame map (base `tankFrame`).
fn tank_frame(name: &str) -> i32 {
    TANK_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Look up one named frame in the rogue-chick frame map (`chickFrame`).
fn rogue_chick_frame(name: &str) -> i32 {
    ROGUE_CHICK_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(83)
}

/// Hypot-normalize, as the sibling executors do (near-zero to `[1, 0, 0]`).
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Whether an enemy actor is present and above zero health (`aliveEnemy`).
fn arsenal_alive(enemy: Option<u32>, host: &dyn Q2MonsterHost) -> bool {
    enemy.map(|e| host.health(e) > 0.0).unwrap_or(false)
}

/// `visible` (TS `ai.ts`): eye-to-eye trace, `MASK_OPAQUE`; the hit enemy
/// itself counts under missionpack (rogue) combat rules.
fn arsenal_visible(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> bool {
    let origin = host.origin(actor);
    let start = [origin[0], origin[1], origin[2] + host.view_height(actor)];
    let e_origin = host.origin(enemy);
    let view = if host.is_player(enemy) {
        host.view_height(enemy)
    } else {
        22.0
    };
    let end = [e_origin[0], e_origin[1], e_origin[2] + view];
    let trace = host.trace_visible(start, end, actor, 1 | 8 | 16);
    trace.fraction == 1.0 || trace.hit_actor == Some(enemy)
}

/// `targetDistance` (TS `ai.ts`): classic 3D length, or the rerelease
/// hull law (zero when the hulls overlap, else axis gaps).
pub fn arsenal_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> f64 {
    let origin = host.origin(actor);
    let e_origin = host.origin(enemy);
    if !host.edition_rerelease() {
        let dx = e_origin[0] - origin[0];
        let dy = e_origin[1] - origin[1];
        let dz = e_origin[2] - origin[2];
        return (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let (s_min, s_max) = host.bounds(actor);
    let (e_min, e_max) = host.bounds(enemy);
    let axis = |a: f64, amin: f64, amax: f64, b: f64, bmin: f64, bmax: f64| {
        (b + bmin - a - amax).max(a + amin - b - bmax).max(0.0)
    };
    let dx = axis(
        origin[0],
        s_min[0],
        s_max[0],
        e_origin[0],
        e_min[0],
        e_max[0],
    );
    let dy = axis(
        origin[1],
        s_min[1],
        s_max[1],
        e_origin[1],
        e_min[1],
        e_max[1],
    );
    let dz = axis(
        origin[2],
        s_min[2],
        s_max[2],
        e_origin[2],
        e_min[2],
        e_max[2],
    );
    (dx * dx + dy * dy + dz * dz).sqrt()
}

// ---------------------------------------------------------------------------
// Boss5 live layer (`boss5.ts` death-side callbacks).
//
// `run`/`search`/`attack`/`pain`/`die` and `boss5Rocket` /
// `boss5MachineGun` / `boss5_reattack1` are already covered in
// [`crate::q2_missionpack_live_ai`]; the three callbacks below are the
// ones with no missionpack executor arm (`execute_carrier_boss5` falls
// through to a remainder note for them), so they live here.
// ---------------------------------------------------------------------------

/// `boss5_dead` corpse hull (`finishCorpse` bounds -60..60, 0..72).
pub const BOSS5_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-60.0, -60.0, 0.0], [60.0, 60.0, 72.0]);

/// `boss5_dead` corpse hull.
pub fn boss5_corpse_bounds() -> ([f64; 3], [f64; 3]) {
    BOSS5_CORPSE_BOUNDS
}

/// Executable `boss5_dead` (`finishCorpse`): stamps the corpse bounds on
/// the live row. `serverFlags |= 2`, motion toss and cancel stay
/// host-side (no seam). Returns false when the actor is not boss5.
pub fn execute_boss5_dead(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let is_boss5 = director
        .get(actor)
        .map(|m| m.classname == BOSS5_CLASSNAME || m.kind == BOSS5_KIND)
        .unwrap_or(false);
    if !is_boss5 {
        return false;
    }
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = BOSS5_CORPSE_BOUNDS.0;
        m.bounds_max = BOSS5_CORPSE_BOUNDS.1;
        m.dead = true;
    }
    true
}

/// `TreadSound2` tread loop (`sound("bosstank/btkengn1.wav", 2)`).
pub const BOSS5_TREAD_SOUND: &str = "bosstank/btkengn1.wav";

/// Executable `TreadSound2` (no missionpack executor arm emits it; the
/// host plays the tread loop through `emit_sound`).
pub fn execute_boss5_tread(actor: u32, host: &mut dyn Q2MonsterHost) -> &'static str {
    host.emit_sound(actor, BOSS5_TREAD_SOUND);
    BOSS5_TREAD_SOUND
}

// --- `BossExplode2` (`boss-common.ts` `bossExplode` / `advanceBossExplosion`) ---

/// Explosion effect kind (`q2:explosion1`).
pub const BOSS_EXPLODE_EFFECT: &str = "q2:explosion1";
/// Re-entry delay between explosion steps (0.1s).
pub const BOSS_EXPLODE_DELAY: f64 = 0.1;
/// Final step index (the 9th invocation gibs and finishes).
pub const BOSS_EXPLODE_FINAL_INDEX: usize = 8;
/// Explosion XY offsets in step order (`advanceBossExplosion`).
pub const BOSS_EXPLODE_POSITIONS: [[f64; 2]; 8] = [
    [-24.0, -24.0],
    [24.0, 24.0],
    [24.0, -24.0],
    [-24.0, 24.0],
    [-48.0, -48.0],
    [48.0, 48.0],
    [-48.0, 48.0],
    [48.0, -48.0],
];

/// Explosion height above the body origin (`24 + floor(rand * 16)`).
pub fn boss_explode_height(random: f64) -> f64 {
    24.0 + (random * 16.0).floor()
}

/// One `throwGib` in the final-step gib burst (`boss-common.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossGibSpec {
    pub model: &'static str,
    pub count: usize,
    pub velocity: f64,
    pub metallic: bool,
    pub head: bool,
}

/// The final-step gib burst: 4 meat, 8 metal (metallic), chest, gear
/// (metallic, head), all at velocity 500.
pub fn boss_explode_gibs() -> Vec<BossGibSpec> {
    vec![
        BossGibSpec {
            model: "models/objects/gibs/sm_meat/tris.md2",
            count: 4,
            velocity: 500.0,
            metallic: false,
            head: false,
        },
        BossGibSpec {
            model: "models/objects/gibs/sm_metal/tris.md2",
            count: 8,
            velocity: 500.0,
            metallic: true,
            head: false,
        },
        BossGibSpec {
            model: "models/objects/gibs/chest/tris.md2",
            count: 1,
            velocity: 500.0,
            metallic: false,
            head: false,
        },
        BossGibSpec {
            model: "models/objects/gibs/gear/tris.md2",
            count: 1,
            velocity: 500.0,
            metallic: true,
            head: true,
        },
    ]
}

/// One `advanceBossExplosion` step (`index = count++`): the effect origin
/// and re-entry delay for steps below 8, or the finish (loop stop +
/// gibs + dead/gibbed) at 8. The host emits the effect, schedules the
/// re-entry at `BOSS_EXPLODE_DELAY`, and stamps `next_count` back into
/// the entity count (host-owned; there is no director field).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossExplodeStep {
    pub next_count: usize,
    pub explosion_origin: Option<[f64; 3]>,
    pub reschedule: Option<f64>,
    pub stop_loop: bool,
    pub gibbed: bool,
}

/// `advanceBossExplosion` step decision. One random draw per step
/// (height first, then the index check), exactly as TS.
pub fn boss_explode_step(count: usize, origin: [f64; 3], random: f64) -> BossExplodeStep {
    let height = boss_explode_height(random);
    if count == BOSS_EXPLODE_FINAL_INDEX {
        return BossExplodeStep {
            next_count: count + 1,
            explosion_origin: None,
            reschedule: None,
            stop_loop: true,
            gibbed: true,
        };
    }
    let offset = BOSS_EXPLODE_POSITIONS
        .get(count)
        .copied()
        .unwrap_or([0.0, 0.0]);
    BossExplodeStep {
        next_count: count + 1,
        explosion_origin: Some([
            origin[0] + offset[0],
            origin[1] + offset[1],
            origin[2] + height,
        ]),
        reschedule: Some(BOSS_EXPLODE_DELAY),
        stop_loop: false,
        gibbed: false,
    }
}

/// Executable `BossExplode2` step outcome: the step plus the final-step
/// gib burst (empty before the finish). `count` is the current entity
/// count the host owns (`host.set_count`); the host re-schedules by
/// calling back with `step.next_count`, emits `explosion_origin` as
/// `q2:explosion1`, stops the loop on `stop_loop`, and spawns `gibs`
/// (each count at velocity 500, `metallic`/`head` honored) on `gibbed`.
#[derive(Clone, Debug)]
pub struct BossExplodeOutcome {
    pub step: BossExplodeStep,
    pub gibs: Vec<BossGibSpec>,
}

/// Advance one `BossExplode2` think step. Draws once (height) exactly
/// as TS, then branches; on the finish the row is stamped dead/gibbed.
pub fn execute_boss5_explode(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    count: usize,
) -> BossExplodeOutcome {
    let origin = host.origin(actor);
    let random = host.random();
    let step = boss_explode_step(count, origin, random);
    let gibs = if step.gibbed {
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        boss_explode_gibs()
    } else {
        Vec::new()
    };
    BossExplodeOutcome { step, gibs }
}

// ---------------------------------------------------------------------------
// Rogue shared `rocket()` (`rogue-arsenal.ts`): sight/feet aim with a
// velocity lead and the three blind-fire traces (TankRocket and the
// reprisal ChickRocket both call it). The base `TankRocket`/`ChickRocket`
// (`shot` aim, no lead/traces) does not cover this; the heat variant
// covers only its own skin-selected fire.
// ---------------------------------------------------------------------------

/// Rogue rocket trace mask (`0x6000003`).
pub const ARSENAL_ROCKET_MASK: i32 = 0x6000003;
/// Rogue rocket fire damage (`fireRocket` first arg: 50).
pub const ARSENAL_ROCKET_DAMAGE: f64 = 50.0;
/// Rogue rocket radius / radius damage (70 / 50).
pub const ARSENAL_ROCKET_RADIUS: f64 = 70.0;
pub const ARSENAL_ROCKET_RADIUS_DAMAGE: f64 = 50.0;
/// Tank leg head chance / blind offset (`rocket(..., 0.66, 20)`).
pub const ARSENAL_TANK_HEAD_CHANCE: f64 = 0.66;
pub const ARSENAL_TANK_BLIND_OFFSET: f64 = 20.0;
/// Chick leg head chance / blind offset (`rocket(..., 57, 0.33, 10)`).
pub const ARSENAL_CHICK_HEAD_CHANCE: f64 = 0.33;
pub const ARSENAL_CHICK_BLIND_OFFSET: f64 = 10.0;
/// Non-blind flash for both legs (TS: `blind ? flash : 57`).
pub const ARSENAL_ROCKET_FLASH_SEEN: i32 = 57;

/// Rogue rocket speed by skill (`500 + 100 * skill`).
pub fn arsenal_rocket_speed(skill: i32) -> f64 {
    500.0 + 100.0 * skill as f64
}

/// Rogue Tank `TankMachineGun` guard (`enemyBody === null` fires nothing;
/// the base executor already gates on the enemy the same way).
pub fn arsenal_tank_machine_gun_guard(has_enemy_body: bool) -> bool {
    has_enemy_body
}

/// Executable rogue `TankMachineGun` (`enemyBody === null ? undefined :
/// machineGun(context)`): holds without an enemy body, otherwise the
/// base tank machine-gun plan ([`execute_tank_machinegun`], the
/// `tankDefinition.callbacks["TankMachineGun"]` body the rogue spreads).
pub fn execute_arsenal_tank_machine_gun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<TankMachineGunPlan> {
    let has_enemy_body = director.get(actor).and_then(|m| m.enemy).is_some();
    if !arsenal_tank_machine_gun_guard(has_enemy_body) {
        return None;
    }
    execute_tank_machinegun(director, actor, host)
}

/// Blind-trace clear gate (`!startSolid && !allSolid && fraction >= 0.5`;
/// the host seam cannot report the first two arms, see the header).
fn arsenal_trace_clear(trace: &HostTraceResult) -> bool {
    trace.fraction >= 0.5
}

/// `sourceTraceWorld` over the host trace shape.
fn arsenal_trace_is_world(trace: &HostTraceResult, world: u32) -> bool {
    let (kind, is_world) = if let Some(hit) = trace.hit_actor {
        (TraceHit::Actor, hit == world)
    } else if trace.hit_world {
        (TraceHit::World, false)
    } else {
        (TraceHit::None, false)
    };
    source_trace_world(kind, is_world)
}

/// Non-blind aim point (`rocket()`): feet/head band pick, then the
/// velocity lead (`point += velocity * length(point - start) / speed`)
/// when `lead_roll < 0.2 + (3 - skill) * 0.15` ([`arsenal_chance`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalRocketAim {
    pub point: [f64; 3],
    pub lead_applied: bool,
}

/// Non-blind aim decision. `head_roll`/`lead_roll` are the two random
/// draws in TS order (head band first, lead second).
pub fn arsenal_rocket_aim_point(
    start: [f64; 3],
    enemy_origin: [f64; 3],
    enemy_bounds_min_z: f64,
    enemy_velocity: [f64; 3],
    view_height: f64,
    head_chance: f64,
    speed: f64,
    skill: i32,
    head_roll: f64,
    lead_roll: f64,
) -> ArsenalRocketAim {
    let mut point = [
        enemy_origin[0],
        enemy_origin[1],
        if head_roll < head_chance || start[2] < enemy_origin[2] + enemy_bounds_min_z {
            enemy_origin[2] + view_height
        } else {
            enemy_origin[2] + enemy_bounds_min_z
        },
    ];
    let mut lead_applied = false;
    if lead_roll < arsenal_chance(skill) {
        let dx = point[0] - start[0];
        let dy = point[1] - start[1];
        let dz = point[2] - start[2];
        let time = (dx * dx + dy * dy + dz * dz).sqrt() / speed;
        point[0] += enemy_velocity[0] * time;
        point[1] += enemy_velocity[1] * time;
        point[2] += enemy_velocity[2] * time;
        lead_applied = true;
    }
    ArsenalRocketAim {
        point,
        lead_applied,
    }
}

/// One rocket fire (host calls `fireRocket` with these args).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalRocketFire {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
}

/// `rocket()` outcome: the fire spec plus the emitted muzzle flash
/// (`monsterFlash`, blind flash for blind fire, 57 otherwise). Both are
/// `None` on the TS `return undefined` holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalRocketOutcome {
    pub fire: Option<ArsenalRocketFire>,
    pub flash: Option<i32>,
    pub flash_origin: [f64; 3],
    pub flash_direction: [f64; 3],
}

impl ArsenalRocketOutcome {
    /// Held (`return undefined`).
    pub fn hold() -> Self {
        ArsenalRocketOutcome {
            fire: None,
            flash: None,
            flash_origin: [0.0, 0.0, 0.0],
            flash_direction: [0.0, 0.0, 0.0],
        }
    }
}

/// Executable `rocket(flash, head_chance, blind_offset)` shared by the
/// rogue `TankRocket` (23/24/25, 0.66, 20) and `ChickRocket` (57, 0.33,
/// 10). Performs the aim, the blind/seen trace chain and the flash
/// emit; the rocket itself is returned for the host to fire.
pub fn execute_arsenal_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    flash: i32,
    head_chance: f64,
    blind_offset: f64,
) -> ArsenalRocketOutcome {
    let (enemy, blind, target) = match director.get(actor) {
        Some(m) => (m.enemy, m.manual_steering, m.blind_target),
        None => return ArsenalRocketOutcome::hold(),
    };
    let Some(enemy) = enemy else {
        return ArsenalRocketOutcome::hold();
    };
    let origin = host.origin(actor);
    let body_yaw = host.body_yaw(actor);
    let start = match muzzle_offset(host.edition_rerelease(), flash as usize) {
        Some(m) => project_flash(origin, body_yaw, [m.0, m.1, m.2]),
        None => origin,
    };
    let right = native_right(body_yaw);
    let skill = host.skill();
    let speed = arsenal_rocket_speed(skill);
    let enemy_origin = host.origin(enemy);
    let (e_min, _) = host.bounds(enemy);
    let e_min_z = e_min[2];
    let view = if host.is_player(enemy) {
        host.view_height(enemy)
    } else {
        22.0
    };
    let mut point = if blind {
        target
    } else {
        let head_roll = host.random();
        let lead_roll = host.random();
        arsenal_rocket_aim_point(
            start,
            enemy_origin,
            e_min_z,
            host.velocity(enemy),
            view,
            head_chance,
            speed,
            skill,
            head_roll,
            lead_roll,
        )
        .point
    };
    let world = host.world_actor();
    let trace_to = |end: [f64; 3]| host.trace_visible(start, end, actor, ARSENAL_ROCKET_MASK);
    if blind {
        let mut trace = trace_to(point);
        if !arsenal_trace_clear(&trace) {
            point = [
                target[0] - right[0] * blind_offset,
                target[1] - right[1] * blind_offset,
                target[2],
            ];
            trace = trace_to(point);
            if !arsenal_trace_clear(&trace) {
                point = [
                    target[0] + right[0] * blind_offset,
                    target[1] + right[1] * blind_offset,
                    target[2],
                ];
                trace = trace_to(point);
                if !arsenal_trace_clear(&trace) {
                    return ArsenalRocketOutcome::hold();
                }
            }
        }
    } else {
        // Both source callbacks trace twice here, then use the second.
        let _ = trace_to(point);
        let trace = trace_to(point);
        let hits_enemy = trace.hit_actor == Some(enemy);
        let hit_is_player = trace.hit_actor.map(|a| host.is_player(a)).unwrap_or(false);
        if !(hits_enemy || arsenal_trace_is_world(&trace, world))
            || !(trace.fraction > 0.5 || hit_is_player)
        {
            return ArsenalRocketOutcome::hold();
        }
    }
    let direction = normalize([
        point[0] - start[0],
        point[1] - start[1],
        point[2] - start[2],
    ]);
    let display_flash = if blind {
        flash
    } else {
        ARSENAL_ROCKET_FLASH_SEEN
    };
    host.emit_muzzleflash(actor, display_flash as usize, start, direction);
    ArsenalRocketOutcome {
        fire: Some(ArsenalRocketFire {
            start,
            direction,
            damage: ARSENAL_ROCKET_DAMAGE,
            speed,
            radius: ARSENAL_ROCKET_RADIUS,
            radius_damage: ARSENAL_ROCKET_RADIUS_DAMAGE,
        }),
        flash: Some(display_flash),
        flash_origin: start,
        flash_direction: direction,
    }
}

/// Executable rogue `TankRocket` (`rocket(flash, 0.66, 20)`); the flash
/// is 23/24/25 by `attak324`/`attak327` (base flash kernel).
pub fn execute_tank_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> ArsenalRocketOutcome {
    let frame = director.get(actor).map(|m| m.frame).unwrap_or(-1);
    execute_arsenal_rocket(
        director,
        actor,
        host,
        tank_rocket_flash(frame),
        ARSENAL_TANK_HEAD_CHANCE,
        ARSENAL_TANK_BLIND_OFFSET,
    )
}

/// Executable rogue `ChickRocket` (`rocket(57, 0.33, 10)`).
pub fn execute_chick_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> ArsenalRocketOutcome {
    execute_arsenal_rocket(
        director,
        actor,
        host,
        HEAT_MUZZLE_FRAME as i32,
        ARSENAL_CHICK_HEAD_CHANCE,
        ARSENAL_CHICK_BLIND_OFFSET,
    )
}

// ---------------------------------------------------------------------------
// Rogue Tank (`rogue-arsenal.ts` tank leg). The base tank `attack`
// (chain/blast/rocket bands) and `tank_refire_rocket` gate are reused,
// not repeated; everything rogue (blind-fire, `blocked`, pain
// manual-steering, `initialize`) is below.
// ---------------------------------------------------------------------------

/// Tank pain window (`painTime + 3`); rocket/blind pain stamp (+5).
pub const ARSENAL_TANK_PAIN_WINDOW: f64 = 3.0;
pub const ARSENAL_TANK_ROCKET_PAIN: f64 = 5.0;
/// Tank blind delay bump (`5.2 + rand * 3`).
pub const ARSENAL_TANK_BLIND_BUMP: f64 = 5.2;
pub const ARSENAL_TANK_BLIND_BUMP_SCALE: f64 = 3.0;
/// Tank pain sound (commander spreads the same rogue pain).
pub const ARSENAL_TANK_PAIN_SOUND: &str = "tank/tnkpain2.wav";

/// Rogue tank `initialize` outcome (`state.ignoreShots = true`). The
/// flag has no director field; the host stamps it. The commander also
/// gets `skin = 2` (set through `set_skin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArsenalTankInit {
    pub ignore_shots: bool,
}

/// Executable rogue tank/commander `initialize`.
pub fn execute_arsenal_tank_initialize(
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    commander: bool,
) -> ArsenalTankInit {
    if commander {
        host.set_skin(actor, 2);
    }
    ArsenalTankInit { ignore_shots: true }
}

/// Executable rogue tank `blocked` (`rogueBlockedCheckShot(0.25 +
/// 0.05 * skill) || blockedCheckPlatform(distance)`). The shot leg is
/// the shared [`live_rogue_blocked_check_shot`] driver; the platform
/// leg is the director's `blocked_check` seam (the host implements
/// `blockedCheckPlatform` behind it). `distance` is the TS `distance`
/// (`targetDistance`).
pub fn execute_arsenal_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    distance: f64,
    attack: &mut dyn FnMut(),
) -> bool {
    let chance = rogue_blocked_chance(host.skill());
    if live_rogue_blocked_check_shot(director, actor, host, chance, attack) {
        return true;
    }
    host.blocked_check(actor, distance)
}

/// Rogue tank `pain` outcome. `skin` is the `entity.skin |= 1` write
/// (below half health, evaluated even when suppressed); `clear_manual`
/// is the rogue-only `manualSteering = false` (skipped at skill 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalTankPain {
    pub skin: Option<i32>,
    pub stamp_pain_time: bool,
    pub sound: bool,
    pub move_name: Option<&'static str>,
    pub clear_manual: bool,
}

/// Rogue tank `pain` decision (base `tank.ts` pain + the
/// `manualSteering` clear). `random` is drawn only when the pain
/// reaches the small-damage check (`damage <= 30`), as in TS.
pub fn arsenal_tank_pain(
    damage: f64,
    skill: i32,
    frame: i32,
    now: f64,
    pain_time: f64,
    random: f64,
    health: f64,
    max_health: f64,
    current_skin: i32,
) -> ArsenalTankPain {
    let skin = if health < max_health / 2.0 {
        Some(current_skin | 1)
    } else {
        None
    };
    let suppressed = ArsenalTankPain {
        skin,
        stamp_pain_time: false,
        sound: false,
        move_name: None,
        clear_manual: false,
    };
    if damage <= 10.0 || now < pain_time {
        return suppressed;
    }
    if tank_pain_blocked(damage, random) {
        return suppressed;
    }
    if tank_pain_frame_blocked(
        skill,
        frame,
        tank_frame("attak301"),
        tank_frame("attak330"),
        tank_frame("attak101"),
        tank_frame("attak116"),
    ) {
        return suppressed;
    }
    if skill == 3 {
        // Sound and stamp still apply; no move and no manual clear.
        return ArsenalTankPain {
            stamp_pain_time: true,
            sound: true,
            ..suppressed
        };
    }
    ArsenalTankPain {
        skin,
        stamp_pain_time: true,
        sound: true,
        move_name: match tank_pain(damage) {
            1 => Some("tank_move_pain1"),
            2 => Some("tank_move_pain2"),
            _ => Some("tank_move_pain3"),
        },
        clear_manual: true,
    }
}

/// Executable rogue tank `pain`. `current_skin` is the host's live skin
/// (the `|=` write needs it; there is no director field for skin).
/// Applies the outcome: skin, `now + 3` stamp, pain sound, manual clear
/// and the move. The random draw happens only past the first two
/// gates, as in TS.
pub fn execute_arsenal_tank_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    damage: f64,
    current_skin: i32,
) -> ArsenalTankPain {
    let (frame, pain_time, max_health) = match director.get(actor) {
        Some(m) => (m.frame, m.pain_time, m.max_health),
        None => return ArsenalTankPain::suppressed(),
    };
    let now = host.now();
    let health = host.health(actor);
    let random = if !(damage <= 10.0 || now < pain_time) && damage <= 30.0 {
        host.random()
    } else {
        0.0
    };
    let out = arsenal_tank_pain(
        damage,
        host.skill(),
        frame,
        now,
        pain_time,
        random,
        health,
        max_health,
        current_skin,
    );
    if let Some(skin) = out.skin {
        host.set_skin(actor, skin);
    }
    if out.stamp_pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = now + ARSENAL_TANK_PAIN_WINDOW;
        }
        if out.sound {
            host.emit_sound(actor, ARSENAL_TANK_PAIN_SOUND);
        }
    }
    if out.clear_manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
    }
    if let Some(move_name) = out.move_name {
        director.set_move(actor, move_name);
    }
    out
}

impl ArsenalTankPain {
    /// Fully suppressed (early `return undefined`).
    pub fn suppressed() -> Self {
        ArsenalTankPain {
            skin: None,
            stamp_pain_time: false,
            sound: false,
            move_name: None,
            clear_manual: false,
        }
    }
}

/// Executable rogue tank `attack` outcome: held, or the move the TS
/// entered (`tank_move_attack_strike`, a blind rocket move, or the
/// delegated base band move).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArsenalTankAttack {
    Hold,
    Move(&'static str),
}

/// Executable rogue tank `attack`: the strike and blind legs are
/// rogue; the non-blind leg is the base tank band
/// ([`tank_attack_move`], verbatim `tankDefinition.attack`).
pub fn execute_arsenal_tank_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> ArsenalTankAttack {
    let enemy = match director.get(actor) {
        Some(m) => m.enemy,
        None => return ArsenalTankAttack::Hold,
    };
    let Some(enemy) = enemy else {
        return ArsenalTankAttack::Hold;
    };
    if !host.is_live(enemy) {
        return ArsenalTankAttack::Hold;
    }
    if host.health(enemy) < 0.0 {
        if let Some(m) = director.get_mut(actor) {
            m.brutal = false;
        }
        director.set_move(actor, "tank_move_attack_strike");
        return ArsenalTankAttack::Move("tank_move_attack_strike");
    }
    let blind = director
        .get(actor)
        .map(|m| m.attack_state == AttackState::Blind)
        .unwrap_or(false);
    if !blind {
        let distance = arsenal_target_distance(host, actor, enemy);
        let move_name = tank_attack_move(distance, host.random());
        if move_name == "tank_move_attack_pre_rocket" {
            if let Some(m) = director.get_mut(actor) {
                m.pain_time = host.now() + ARSENAL_TANK_ROCKET_PAIN;
            }
        }
        director.set_move(actor, move_name);
        return ArsenalTankAttack::Move(move_name);
    }
    let delay = director.get(actor).map(|m| m.blind_delay).unwrap_or(0.0);
    let chance = blind_chance(delay);
    let choice = host.random();
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.blind_delay += ARSENAL_TANK_BLIND_BUMP + host.random() * ARSENAL_TANK_BLIND_BUMP_SCALE;
    }
    let empty = director
        .get(actor)
        .map(|m| m.blind_target == [0.0, 0.0, 0.0])
        .unwrap_or(true);
    if empty || choice > chance {
        return ArsenalTankAttack::Hold;
    }
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = true;
        m.attack_finished = now + 3.0 + host.random() * 2.0;
        m.pain_time = now + ARSENAL_TANK_ROCKET_PAIN;
    }
    director.set_move(actor, "tank_move_attack_fire_rocket");
    ArsenalTankAttack::Move("tank_move_attack_fire_rocket")
}

/// Executable rogue `tank_refire_rocket` (base `tank.ts`
/// `tank_refire_rocket` + the manual-steering flush): manual steering
/// goes to post-rocket, otherwise the shared
/// [`tank_refire_rocket`] skill gate decides.
pub fn execute_arsenal_tank_refire_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let manual = director
        .get(actor)
        .map(|m| m.manual_steering)
        .unwrap_or(false);
    if manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        director.set_move(actor, "tank_move_attack_post_rocket");
        return "tank_move_attack_post_rocket";
    }
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    let visible = enemy
        .map(|e| arsenal_visible(&*host, actor, e))
        .unwrap_or(false);
    let skill = host.skill();
    let go =
        skill >= 2 && alive && visible && tank_refire_rocket(skill, alive, visible, host.random());
    let move_name = if go {
        "tank_move_attack_fire_rocket"
    } else {
        "tank_move_attack_post_rocket"
    };
    director.set_move(actor, move_name);
    move_name
}

// ---------------------------------------------------------------------------
// Rogue chick, the reprival "Maiden" (`rogue-arsenal.ts` chick leg:
// model, moves, `run`, `blocked`, `blindFire`, blind `attack`, `pain`,
// `dodge`/`duck`/`sidestep` and the `ChickRocket` / `chick_rerocket`
// callbacks; `monster_duck_*` and the dodge core reuse the shared
// rogue layer).
// ---------------------------------------------------------------------------

/// Chick blind delay bump (`5.5 + rand`, unlike the tank's `* 3`).
pub const ARSENAL_CHICK_BLIND_BUMP: f64 = 5.5;
/// Chick duck extra delay: skill 0 waits 1s, else `0.1 * (3 - skill)`.
pub const ARSENAL_CHICK_DUCK_SKILL0: f64 = 1.0;
pub const ARSENAL_CHICK_DUCK_SKILL: f64 = 0.1;

/// Chick `chickShooting`: mid-ranged-attack moves.
pub fn chick_shooting(move_name: &str) -> bool {
    move_name == "chick_move_start_attack1" || move_name == "chick_move_attack1"
}

/// Executable rogue chick `run` (`finishDodge` + base `chick_run`).
pub fn execute_arsenal_chick_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let (stand_ground, current) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.current_move.name.clone())
    };
    let move_name = chick_run_move(stand_ground, &current);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Rogue chick `duck` outcome. A shooting-gated or otherwise held duck
/// reports no writes; `bounds_max_z` is the `normalHeight - 32` top the
/// host stamps (no hull seam).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalChickDuck {
    pub duck_wait: Option<f64>,
    pub bounds_max_z: Option<f64>,
    pub next_frame: Option<i32>,
    pub move_name: Option<&'static str>,
}

impl ArsenalChickDuck {
    /// Held / shooting-gated (`ducked = false`, no other write).
    pub fn hold() -> Self {
        ArsenalChickDuck {
            duck_wait: None,
            bounds_max_z: None,
            next_frame: None,
            move_name: None,
        }
    }
}

/// Executable rogue chick `duck` (the dodge `duck` callback): gated
/// while shooting above skill 0, else `duckWait = now + eta + extra`,
/// [`live_rogue_duck_down`], `nextFrame = duck01`, enter the duck move.
pub fn execute_arsenal_chick_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    eta: f64,
) -> ArsenalChickDuck {
    let (shooting, skill) = match director.get(actor) {
        Some(m) => (chick_shooting(&m.current_move.name), host.skill()),
        None => return ArsenalChickDuck::hold(),
    };
    if shooting && skill != 0 {
        if let Some(m) = director.get_mut(actor) {
            m.ducked = false;
        }
        return ArsenalChickDuck::hold();
    }
    let now = host.now();
    let wait = now
        + eta
        + if skill == 0 {
            ARSENAL_CHICK_DUCK_SKILL0
        } else {
            ARSENAL_CHICK_DUCK_SKILL * (3.0 - skill as f64)
        };
    if let Some(m) = director.get_mut(actor) {
        m.duck_wait = wait;
    }
    let down = live_rogue_duck_down(director, actor, &mut *host);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = rogue_chick_frame("duck01");
    }
    director.set_move(actor, "chick_move_duck");
    ArsenalChickDuck {
        duck_wait: Some(wait),
        bounds_max_z: Some(down.bounds_max_z),
        next_frame: Some(rogue_chick_frame("duck01")),
        move_name: Some("chick_move_duck"),
    }
}

/// Executable rogue chick `sidestep` (the dodge `sidestep` callback):
/// gated while shooting above skill 0, held from the run move,
/// otherwise enter the run move.
pub fn execute_arsenal_chick_sidestep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (shooting, skill, current) = {
        let m = director.get(actor)?;
        (
            chick_shooting(&m.current_move.name),
            host.skill(),
            m.current_move.name.clone(),
        )
    };
    if shooting && skill != 0 {
        if let Some(m) = director.get_mut(actor) {
            m.dodging = false;
        }
        return None;
    }
    if current == "chick_move_run" {
        return None;
    }
    director.set_move(actor, "chick_move_run");
    Some("chick_move_run")
}

/// Executable `monster_duck_down` (`rogueDuckDown` frame callback at
/// `duck01` of `chick_move_duck`): duck flag + the 1s arm when expired,
/// traits on; the returned `bounds_max_z` (`normalHeight - 32`) is for
/// the host hull write. Distinct from the dodge `duck` above, which
/// stamps `duckWait`/`nextFrame` and enters the move first.
pub fn execute_arsenal_chick_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckDownOutcome {
    live_rogue_duck_down(director, actor, host)
}

/// Executable `monster_duck_hold` (`rogueDuckHold` frame callback):
/// hold the frame until the duck window expires.
pub fn execute_arsenal_chick_duck_hold(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    live_rogue_duck_hold(director, actor, host)
}

/// Executable `monster_duck_up` (`rogueDuckUp` frame callback at
/// `duck05` of `chick_move_duck`): release the duck (`nextDuckTime =
/// now + 0.5`), traits on; the returned `bounds_max_z`
/// (`normalHeight`) is for the host hull write.
pub fn execute_arsenal_chick_duck_up(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckUpOutcome {
    live_rogue_duck_up(director, actor, host)
}

/// Executable `monster_done_dodge` (`finishDodge` frame callback in
/// `chick_move_run`).
pub fn execute_arsenal_chick_finish_dodge(director: &mut Q2MonsterDirector, actor: u32) {
    director.finish_dodge(actor);
}

/// Executable rogue chick `attack` outcome (held, or the blind/start
/// `chick_move_start_attack1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArsenalChickAttack {
    Hold,
    Move(&'static str),
}

/// Executable rogue chick `attack` (`finishDodge` always, then the
/// blind roll at `5.5 + rand`, else the plain start move).
pub fn execute_arsenal_chick_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> ArsenalChickAttack {
    director.finish_dodge(actor);
    let blind = director
        .get(actor)
        .map(|m| m.attack_state == AttackState::Blind)
        .unwrap_or(false);
    if !blind {
        director.set_move(actor, "chick_move_start_attack1");
        return ArsenalChickAttack::Move("chick_move_start_attack1");
    }
    let delay = director.get(actor).map(|m| m.blind_delay).unwrap_or(0.0);
    let chance = blind_chance(delay);
    let choice = host.random();
    if let Some(m) = director.get_mut(actor) {
        m.blind_delay += ARSENAL_CHICK_BLIND_BUMP + host.random();
    }
    let empty = director
        .get(actor)
        .map(|m| m.blind_target == [0.0, 0.0, 0.0])
        .unwrap_or(true);
    if empty || choice > chance {
        return ArsenalChickAttack::Hold;
    }
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = true;
        m.attack_finished = host.now() + 2.0 * host.random();
    }
    director.set_move(actor, "chick_move_start_attack1");
    ArsenalChickAttack::Move("chick_move_start_attack1")
}

/// Rogue chick `pain` outcome. `skin` is the `damagedSkin` set-to-1
/// (below half health, even when suppressed); `duck_up_bounds` is the
/// post-move `normalHeight` top the host stamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArsenalChickPain {
    pub skin: bool,
    pub stamp_pain_time: bool,
    pub sound: Option<&'static str>,
    pub move_name: Option<&'static str>,
    pub clear_manual: bool,
    pub duck_up: bool,
    pub duck_up_bounds: Option<f64>,
}

/// Rogue chick `pain` decision (base chick pain + `finishDodge`, the
/// manual clear and the conditional duck-up). `random` is drawn only
/// once the pain gate passes (sound roll), as in TS.
pub fn arsenal_chick_pain(
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    random: f64,
    damage: f64,
    skill: i32,
    ducked: bool,
) -> ArsenalChickPain {
    let skin = health < max_health / 2.0;
    if now < pain_time {
        return ArsenalChickPain {
            skin,
            stamp_pain_time: false,
            sound: None,
            move_name: None,
            clear_manual: false,
            duck_up: false,
            duck_up_bounds: None,
        };
    }
    let sound = match chick_pain_sound(random) {
        1 => Some("chick/chkpain1.wav"),
        2 => Some("chick/chkpain2.wav"),
        _ => Some("chick/chkpain3.wav"),
    };
    if skill == 3 {
        // Sound and stamp still apply; no move, clear or duck-up.
        return ArsenalChickPain {
            skin,
            stamp_pain_time: true,
            sound,
            move_name: None,
            clear_manual: false,
            duck_up: false,
            duck_up_bounds: None,
        };
    }
    ArsenalChickPain {
        skin,
        stamp_pain_time: true,
        sound,
        move_name: Some(chick_heat_pain_move(damage)),
        clear_manual: true,
        duck_up: ducked,
        duck_up_bounds: None,
    }
}

/// Executable rogue chick `pain`: `finishDodge` always, then the
/// decision above (skin set, `now + 3` stamp, sound, manual clear,
/// move, conditional duck-up).
pub fn execute_arsenal_chick_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    damage: f64,
) -> ArsenalChickPain {
    director.finish_dodge(actor);
    let (now, pain_time, max_health, ducked) = match director.get(actor) {
        Some(m) => (host.now(), m.pain_time, m.max_health, m.ducked),
        None => {
            return ArsenalChickPain {
                skin: false,
                stamp_pain_time: false,
                sound: None,
                move_name: None,
                clear_manual: false,
                duck_up: false,
                duck_up_bounds: None,
            };
        }
    };
    let health = host.health(actor);
    let random = if now < pain_time { 0.0 } else { host.random() };
    let mut out = arsenal_chick_pain(
        health,
        max_health,
        now,
        pain_time,
        random,
        damage,
        host.skill(),
        ducked,
    );
    if out.skin {
        host.set_skin(actor, 1);
    }
    if out.stamp_pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = now + 3.0;
        }
    }
    if let Some(sound) = out.sound {
        host.emit_sound(actor, sound);
    }
    if out.clear_manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
    }
    if let Some(move_name) = out.move_name {
        director.set_move(actor, move_name);
    }
    if out.duck_up {
        out.duck_up_bounds = Some(live_rogue_duck_up(director, actor, &mut *host).bounds_max_z);
    }
    out
}

/// Records the dodge callbacks so they can apply after the shared
/// dodge core (which borrows the director/host and therefore cannot
/// also borrow them for the callbacks).
#[derive(Default)]
struct ChickDodgeRecord {
    duck_eta: Option<f64>,
    sidestep: bool,
}

impl RogueLiveDodgeCallbacks for ChickDodgeRecord {
    fn duck(&mut self, eta: f64) {
        self.duck_eta = Some(eta);
    }
    fn sidestep(&mut self) {
        self.sidestep = true;
    }
}

/// Executable rogue chick `dodge` (`rogueMonsterDodge` with the chick
/// `duck`/`sidestep` callbacks). Runs the shared core first, then
/// applies the recorded duck/sidestep above (same final state as the
/// TS call order: nothing intervenes between the stamp and the duck).
pub fn execute_arsenal_chick_dodge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: u32,
    eta: f64,
    trace_end: Option<[f64; 3]>,
    host: &mut dyn Q2MonsterHost,
) -> DodgeOutcome {
    let mut record = ChickDodgeRecord::default();
    let outcome = live_rogue_monster_dodge(
        director,
        actor,
        attacker,
        eta,
        trace_end,
        host,
        true,
        true,
        &mut record,
    );
    if let Some(duck_eta) = record.duck_eta {
        let _ = execute_arsenal_chick_duck(director, actor, &mut *host, duck_eta);
    }
    if record.sidestep {
        let _ = execute_arsenal_chick_sidestep(director, actor, &mut *host);
    }
    outcome
}

/// Rogue `chick_rerocket` gate (`0.6 + 0.05 * skill`, unlike the base
/// fixed 0.6): alive, visible, `distance >= 80` and the roll.
pub fn arsenal_chick_rerocket_gate(
    alive: bool,
    visible: bool,
    distance: f64,
    skill: i32,
    random: f64,
) -> bool {
    alive && visible && distance >= 80.0 && random <= 0.6 + 0.05 * skill as f64
}

/// Executable rogue `chick_rerocket` (manual steering -> end move, else
/// the skill-scaled gate above). The roll draws only when the prefix
/// holds, as in TS.
pub fn execute_arsenal_chick_rerocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let manual = director
        .get(actor)
        .map(|m| m.manual_steering)
        .unwrap_or(false);
    if manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        director.set_move(actor, "chick_move_end_attack1");
        return "chick_move_end_attack1";
    }
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive = arsenal_alive(enemy, &*host);
    let Some(enemy) = enemy else {
        director.set_move(actor, "chick_move_end_attack1");
        return "chick_move_end_attack1";
    };
    let visible = arsenal_visible(&*host, actor, enemy);
    let distance = arsenal_target_distance(&*host, actor, enemy);
    let skill = host.skill();
    let go = alive && visible && distance >= 80.0 && {
        let roll = host.random();
        arsenal_chick_rerocket_gate(alive, visible, distance, skill, roll)
    };
    let move_name = if go {
        "chick_move_attack1"
    } else {
        "chick_move_end_attack1"
    };
    director.set_move(actor, move_name);
    move_name
}

// ---------------------------------------------------------------------------
// Rogue arsenal registration (`createRogueArsenalMonsters` return value).
// The definitions shadow the base tank/chick rows under a rogue
// registry: same classnames/kind/stats, but `blindFire = true` on all
// three, the bitch2 model + rogue-chick moves on the chick, and the
// commander override (health 1000, gib -225, skin-2 initialize).
// ---------------------------------------------------------------------------

/// Rogue tank definition (base tank stats, `blind_fire: true`,
/// rogue pack).
pub fn arsenal_tank_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: TANK_CLASSNAME,
        kind: "tank",
        model: TANK_MODEL,
        health: TANK_HEALTH,
        gib_health: TANK_GIB,
        mass: TANK_MASS,
        bounds_min: [-32.0, -32.0, -16.0],
        bounds_max: [32.0, 32.0, 72.0],
        scale: 1.0,
        initial_move: "tank_move_stand",
        has_melee: false,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// Rogue tank commander (tank spread + classname, 1000/-225).
pub fn arsenal_tank_commander_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: COMMANDER_CLASSNAME,
        kind: "tank",
        model: TANK_MODEL,
        health: COMMANDER_HEALTH,
        gib_health: COMMANDER_GIB,
        mass: TANK_MASS,
        bounds_min: [-32.0, -32.0, -16.0],
        bounds_max: [32.0, 32.0, 72.0],
        scale: 1.0,
        initial_move: "tank_move_stand",
        has_melee: false,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// Rogue chick (base chick stats, bitch2 model, `blind_fire: true`).
pub fn arsenal_chick_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: CHICK_HEAT_BASE_CLASSNAME,
        kind: "chick",
        model: ARSENAL_CHICK_MODEL,
        health: 175.0,
        gib_health: -70.0,
        mass: 200.0,
        bounds_min: [-16.0, -16.0, 0.0],
        bounds_max: [16.0, 16.0, 56.0],
        scale: 1.0,
        initial_move: "chick_move_stand",
        has_melee: true,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// The three `createRogueArsenalMonsters` definitions in TS order.
pub fn arsenal_definitions() -> Vec<Q2MonsterDefinition> {
    vec![
        arsenal_tank_definition(),
        arsenal_tank_commander_definition(),
        arsenal_chick_definition(),
    ]
}

/// Think callback names for a rogue arsenal classname.
///
/// Tank: [`ARSENAL_TANK_THINK`]; chick: [`ARSENAL_CHICK_THINK`].
pub fn arsenal_think_callbacks(classname: &str) -> Vec<&'static str> {
    match classname {
        TANK_CLASSNAME | COMMANDER_CLASSNAME => ARSENAL_TANK_THINK.to_vec(),
        CHICK_HEAT_BASE_CLASSNAME => ARSENAL_CHICK_THINK.to_vec(),
        _ => Vec::new(),
    }
}

/// Touch callbacks: the arsenal defines none.
pub fn arsenal_touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// Register the rogue arsenal definitions into a director
/// (duplicate-safe, mirroring `register_chick_heat`). Returns the
/// registered classnames. Rogue packs must call this before
/// [`spawn_arsenal`]; the director's base registration resolves the
/// same classnames to the classic tank/chick otherwise.
pub fn register_arsenal(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    for definition in arsenal_definitions() {
        let _ = director.register(definition);
    }
    Ok(live_registrations()
        .iter()
        .map(|(c, _, _)| c.to_string())
        .collect())
}

/// Register the rogue arsenal classnames into a `Q2Foundation` (mirror
/// of `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_arsenal_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Spawn + `initialize` dispatch (`createRogueArsenalMonsters`
/// initialize hooks): the tank and the commander arm `ignoreShots`
/// (the commander also stamps skin 2); the chick has no `initialize`.
pub fn spawn_arsenal(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    actor: u32,
    classname: &str,
    origin: [f64; 3],
    spawnflags: i32,
) -> Result<crate::q2_monster_director::SpawnOutcome, String> {
    match classname {
        TANK_CLASSNAME | COMMANDER_CLASSNAME | CHICK_HEAT_BASE_CLASSNAME => {}
        _ => return Err(format!("Unknown rogue arsenal classname {classname}")),
    }
    let outcome = director.spawn(host, actor, classname, origin, spawnflags, false)?;
    if matches!(outcome, SpawnOutcome::Live(_)) {
        match classname {
            COMMANDER_CLASSNAME => {
                let _ = execute_arsenal_tank_initialize(actor, host, true);
            }
            TANK_CLASSNAME => {
                let _ = execute_arsenal_tank_initialize(actor, host, false);
            }
            _ => {}
        }
    }
    Ok(outcome)
}
