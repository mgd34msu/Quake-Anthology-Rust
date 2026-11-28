// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease tank kernels. Pure core of
//! `src/content/q2/rerelease/monsters/tank.ts` over the base tank definition.
//! AI wiring, trace, and weapons stay host-bound; die gibs go through
//! the `spawn_gib` host seam.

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
/// Tank commander mass (`self->mass = 500` in `SP_monster_tank`, preserved under Guardian flag 8).
pub const COMMANDER_MASS: f64 = 500.0;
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
/// Tank-stand post-spawn motion (`game.motion(entity, "step")` in
/// `rereleaseTankStandModule::spawn`).
pub const TANK_STAND_MOTION: &str = "step";
/// Tank-stand post-spawn solid (`game.solid(entity, "box")`).
pub const TANK_STAND_SOLID: &str = "box";
/// Tank-stand `Use_Boss3` effect name (`q2:boss-teleport`).
pub const TANK_STAND_EFFECT: &str = "q2:boss-teleport";
/// Tank-stand `Use_Boss3` effect count/color (`count: 1, color: 0`,
/// `direction: zero`).
pub const TANK_STAND_EFFECT_COUNT: i32 = 1;
pub const TANK_STAND_EFFECT_COLOR: i32 = 0;

// ---------------------------------------------------------------------------
// Live execution layer: think/attack/pain/die state machines over the
// director host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `tank.ts` (incl. commander + `tank_stand` module). Pure `dispatch_*`
// kernels are callable without a host; `execute_*` functions draw host
// randomness/reads, consult them, then apply the result through the
// director/host seam. World trace, `fire*` weapon calls, muzzleflash
// projection and gib spawning stay host-bound.
// ---------------------------------------------------------------------------

use crate::q2_foundation::{Q2MonsterDefinition, TANK_BOUNDS_MIN};
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_gibs::GibOptions;
use crate::q2_live_callbacks::gib_spawn_plan;
use crate::q2_monster_director::{project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_common::{
    check_gib, predict_aim, reacts_to_pain, AimHost, AimTrace, EnemyBody, LastAttackCause,
};
use crate::q2_rerelease_frames::TANK_FRAME_MAP;
use crate::q2_rerelease_module::{tank_stand_spawn, TankStandOutcome};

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
/// Tank `initialize` base health under spawnflags bit 8 (1500 * multiplier).
pub const TANK_INIT_HEALTH_BASE: f64 = 1500.0;
/// Tank `initialize` scale-up hull (scale 1.5 when no spawnfield scale).
pub const TANK_INIT_SCALE: f64 = 1.5;
/// Tank `initialize` scaled hull bounds (`[-32,-32,-16]..[32,32,64]` * 1.5 = `[-48,-48,-24]..[48,48,96]`).
pub const TANK_INIT_BOUNDS_MIN: [f64; 3] = [-48.0, -48.0, -24.0];
pub const TANK_INIT_BOUNDS_MAX: [f64; 3] = [48.0, 48.0, 96.0];
/// Tank `initialize` normal height / view height (`64 * 1.5 = 96` / 100).
pub const TANK_INIT_NORMAL_HEIGHT: f64 = 96.0;
pub const TANK_INIT_VIEW_HEIGHT: f64 = 100.0;
/// Tank `tank_dead` corpse bounds ([-16,-16,-16]..[16,16,0]).
pub const TANK_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -16.0], [16.0, 16.0, 0.0]);
/// Tank `tank_shrink` bounds max-z (host zeroes the hull).
pub const TANK_SHRINK_MAX_Z: f64 = 0.0;
/// Tank rocket heat speed (500) / base speed (650) without entity speed.
pub const TANK_ROCKET_HEAT_SPEED: f64 = 500.0;
pub const TANK_ROCKET_BASE_SPEED: f64 = 650.0;
/// Tank heat-rocket turn default (`entity.accel || 0.075`).
pub const TANK_ROCKET_ACCEL: f64 = 0.075;
/// Tank rocket head pick (`random < 0.66` or below the enemy).
pub const TANK_ROCKET_HEAD_CHANCE: f64 = 0.66;

/// Tank `initialize` health (`1500 * health_multiplier`).
pub fn tank_init_health(multiplier: f64) -> f64 {
    TANK_INIT_HEALTH_BASE * multiplier
}
/// Tank `initialize` scale-up gate: spawnfield `scale` reads 0.
pub fn tank_init_scaled(spawn_scale: f64) -> bool {
    spawn_scale == 0.0
}
/// Tank rocket speed (`entity.speed || heat ? 500 : 650`).
pub fn tank_rocket_speed(heat: bool, entity_speed: f64) -> f64 {
    if entity_speed != 0.0 {
        entity_speed
    } else if heat {
        TANK_ROCKET_HEAT_SPEED
    } else {
        TANK_ROCKET_BASE_SPEED
    }
}
/// Tank heat-rocket turn (`entity.accel || 0.075`).
pub fn tank_rocket_accel(entity_accel: f64) -> f64 {
    if entity_accel != 0.0 {
        entity_accel
    } else {
        TANK_ROCKET_ACCEL
    }
}
/// Tank rocket predict-aim chance (`0.2 + (3 - skill) * 0.15`).
pub fn tank_rocket_predict_chance(skill: i32) -> f64 {
    0.2 + (3 - skill) as f64 * 0.15
}
/// Tank machinegun sweep yaw (`y - 8*(frame - attak411)` through attak415,
/// else `y + 8*(frame - attak419)`).
pub fn tank_mg_yaw(frame: i32, body_yaw: f64) -> f64 {
    if frame <= tank_frame("attak415") {
        body_yaw - MG_SWEEP * (frame - tank_frame("attak411")) as f64
    } else {
        body_yaw + MG_SWEEP * (frame - tank_frame("attak419")) as f64
    }
}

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

/// Tank definition row (TS `createRereleaseTankDefinitions` first
/// element, `{ ...tankDefinition, moves: tankMoves, blindFire: true,
/// blocked: blockedCheckPlatform }` over the base row). Bounds/scale
/// reuse the file constants and
/// [`crate::q2_foundation::TANK_BOUNDS_*`]; the rerelease `moves`
/// table and `blocked` dispatch live in the battle/execute layer,
/// not in the row.
/// Rerelease tank top bound (`rerelease/m_tank.cpp`: `{32, 32, 64}`).
pub const TANK_RR_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 64.0];

pub fn tank_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: TANK_CLASSNAME,
        kind: TANK_KIND,
        model: TANK_MODEL,
        health: TANK_HEALTH,
        gib_health: TANK_GIB,
        mass: TANK_MASS,
        bounds_min: TANK_BOUNDS_MIN,
        bounds_max: TANK_RR_BOUNDS_MAX,
        scale: TANK_SCALE,
        initial_move: "tank_move_stand",
        has_melee: true,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Commander definition row (TS second element,
/// `{ ...tank, classname: "monster_tank_commander", health: 1000,
/// gibHealth: -225 }`). Kind stays `"tank"`; the `skin = 2` /
/// `count = 1` spawn gate runs in [`execute_tank_initialize`], not
/// in the row.
pub fn tank_commander_definition() -> Q2MonsterDefinition {
    let mut def = tank_definition();
    def.classname = COMMANDER_CLASSNAME;
    def.health = COMMANDER_HEALTH;
    def.gib_health = COMMANDER_GIB;
    def
}

/// Both `createRereleaseTankDefinitions` rows, in TS order
/// (tank, commander).
pub fn tank_definitions() -> Vec<Q2MonsterDefinition> {
    vec![tank_definition(), tank_commander_definition()]
}

/// TS `createRereleaseTankDefinitions(weapons)` assembly.
/// `weapons` (`fire*` calls) stay host-bound; the rows are
/// identical to [`tank_definitions`].
pub fn create_rerelease_tank_definitions() -> Vec<Q2MonsterDefinition> {
    tank_definitions()
}

/// Tank-stand spawn-module callbacks
/// (`rereleaseTankStandModule.callbacks`): (think, use) names for
/// the host scheduler. Spawn itself is [`execute_tank_stand_spawn`]
/// (routing via `q2_rerelease_module::tank_stand_spawn`); the
/// `monster_tank_stand` figure is a spawn module, not a species row.
pub fn tank_stand_module_callbacks() -> (Vec<&'static str>, Vec<&'static str>) {
    (
        vec![crate::q2_rerelease_module::TANK_STAND_THINK],
        vec![crate::q2_rerelease_module::TANK_STAND_USE],
    )
}

/// Think callback names for the host scheduler.
pub fn think_callbacks() -> Vec<&'static str> {
    TANK_THINK.to_vec()
}

/// Register the tank definitions into a director (duplicate-safe).
/// Register before the `execute_*` frame callbacks.
pub fn register_tank(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in tank_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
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
        let mv = tank_blind_attack(
            delay,
            choice,
            target == [0.0, 0.0, 0.0],
            clear_rocket,
            clear_blaster,
            random,
        )?;
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
            m.attack_finished = host.now() + 3.0 + host.random() * 2.0;
            m.pain_time = host.now() + TANK_ROCKET_PAIN_STAMP;
        }
        director.set_move(actor, mv);
        if mv == "tank_move_attack_blast" {
            if let Some(m) = director.get_mut(actor) {
                m.next_frame = tank_frame("attak108");
            }
        }
        return Some(mv);
    }
    let choice = host.random();
    let machinegun =
        host.classname(enemy) != "tesla_mine" && trace_clear(director, actor, &*host, 0x46004003);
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
    let (frame, health, max_health, pain_time, now, ducked, combat_point) = {
        let m = director.get(actor)?;
        (
            m.frame,
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.ducked,
            m.combat_point,
        )
    };
    // TS toggles bit 0 over the live skin (`entity.skin | 1` /
    // `entity.skin & ~1`); read it back through the `skin_of` seam so
    // every other bit (e.g. commander bit 1) survives the write.
    let skin = host.skin_of(actor);
    host.set_skin(
        actor,
        if health < max_health / 2.0 {
            skin | 1
        } else {
            skin & !1
        },
    );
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
    }
    host.emit_sound(actor, tank_pain_sound(commander));
    if !reacts_to_pain(ducked, combat_point, host.skill(), chainfist) {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = false;
    }
    let mv = tank_pain(damage)?;
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable tank `die`: gib or death move. `cause` is the caller-owned
/// `entity.lastAttack?.cause` for the q2 chainfist gib leg
/// (`checkGib` means 20 while dead). Damage feeds the gib impulse (TS
/// `throwGib(entity, game, model, reaction.damage)`; the director call
/// site passes none, so the existing signature defaults to 0.0 — the
/// `< 50` impulse band).
#[allow(clippy::too_many_arguments)]
pub fn execute_tank_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    cause: Option<LastAttackCause>,
) -> Option<&'static str> {
    execute_tank_die_with_damage(director, actor, host, 0.0, cause)
}

/// Damage-aware tank `die` (see `execute_tank_die`). Gib path: TS halves
/// the skin and throws sm_meat x1, sm_metal x3 (metallic), gear x1
/// (metallic), foot/thigh x2 each (skinned metallic), chest x1
/// (skinned), head x1 (skinned head), barm x1 when style is 0 (skinned
/// upright) — emitted through the `spawn_gib` seam like the berserk/
/// gunner executors; `gib_spawn_plan` carries the counts/options via
/// the host. Style has no director/host seam and never leaves 0 in the
/// director model, so the barm gib is thrown unconditionally. Clean
/// path host remainder (no seam; never faked): the style 0-to-1 flip
/// and the barm arm throw with its body-axis placement (angular
/// velocity, skin halving, `right * -16 + up * 23` origin,
/// `up * 100 + right * -120` velocity, `z: -90` angles).
#[allow(clippy::too_many_arguments)]
pub fn execute_tank_die_with_damage(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    damage: f64,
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
        host.emit_sound(actor, TANK_GIB_SOUND);
        // TS: `entity.skin = Math.trunc(entity.skin / 2)` over the
        // live skin (reads back through the `skin_of` seam; integer
        // division truncates toward zero like JS `Math.trunc`).
        host.set_skin(actor, host.skin_of(actor) / 2);
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions::default();
        let metallic = GibOptions {
            metallic: true,
            ..def
        };
        let skinned_metallic = GibOptions {
            skinned: true,
            metallic: true,
            ..def
        };
        let mut plans = Vec::new();
        let mut make = |options: GibOptions| {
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
                options,
                rerelease,
                [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                host.random(),
                [host.random(), host.random(), host.random()],
                host.random(),
            ) {
                plans.push(p);
            }
        };
        make(def);
        for _ in 0..3 {
            make(metallic);
        }
        make(metallic);
        for _ in 0..2 {
            make(skinned_metallic);
        }
        for _ in 0..2 {
            make(skinned_metallic);
        }
        make(GibOptions {
            skinned: true,
            ..def
        });
        make(GibOptions {
            skinned: true,
            head: true,
            ..def
        });
        make(GibOptions {
            skinned: true,
            upright: true,
            ..def
        });
        for p in &plans {
            host.spawn_gib(p);
        }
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
            Some(m) => (m.manual_steering, m.enemy, true),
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
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive_target = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    let mv = tank_refire_rocket(false, visible, alive_target, host.random());
    director.set_move(actor, mv);
    mv
}

/// Tank `initialize` host remainder (`initialize` writes hull/health/
/// view height the director cannot stamp alone; commander `skin` /
/// `count` apply through the host seams).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankInitializePlan {
    pub health: Option<f64>,
    pub scale: Option<f64>,
    pub bounds_min: Option<[f64; 3]>,
    pub bounds_max: Option<[f64; 3]>,
    pub normal_height: Option<f64>,
    pub view_height: Option<f64>,
    pub mass: Option<f64>,
}
/// Decided tank blaster shot (`TankBlaster`): flash plus
/// `fireBlaster(30, 800, 8)`. Muzzle project, blind/predicted aim
/// traces and the spawn stay host-bound (traces/fires have no seam
/// beyond the decisions here); the muzzleflash emits through the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankBlasterPlan {
    pub flash: i32,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: f64,
}
/// Decided tank rocket shot (`TankRocket`): flash, heat flag, aim and
/// the `fireRocket` / `fireHeatRocket(50, speed, 70, 50[, accel])` spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankRocketPlan {
    pub flash: i32,
    pub heat: bool,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub accel: f64,
}
/// Decided tank machinegun shot (`TankMachineGun`): flash plus
/// `fireBullet(20, 4, 300, 500, 0)` with the per-frame sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankMachineGunPlan {
    pub flash: i32,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub spread: f64,
    pub speed: f64,
    pub range: f64,
    pub kick: f64,
}
/// Tank-stand spawn remainder (model/frame/skin/hull the host applies;
/// `monster_tank_stand` routing mirrors
/// `q2_rerelease_module::tank_stand_spawn`).
#[derive(Clone, Debug, PartialEq)]
pub struct TankStandSpawnPlan {
    pub scale: f64,
    pub model: &'static str,
    pub frame: i32,
    pub skin: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
}
/// Tank-stand spawn outcome (`rereleaseTankStandModule::spawn`).
#[derive(Clone, Debug, PartialEq)]
pub enum TankStandSpawnResult {
    /// Deathmatch: the entity is removed.
    Removed,
    /// Live stand figure (plan applied by the host).
    Spawned(TankStandSpawnPlan),
}
/// Tank-stand `Use_Boss3` remainder (`q2:boss-teleport` effect +
/// removal are host-bound, never faked).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankStandUsePlan {
    pub origin: [f64; 3],
}
/// Tank-stand post-spawn orchestration legs
/// (`rereleaseTankStandModule::spawn` tail: `motion`/`solid`/`show`/
/// `use`/`schedule`). Scale/model/frame/skin/hull live in
/// [`TankStandSpawnPlan`]; this plan carries the host calls the spawn
/// plan cannot (motion/solid/show/use/schedule have no director/host
/// seam beyond the decisions here). Callback names reuse
/// `q2_rerelease_module::{TANK_STAND_THINK, TANK_STAND_USE}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankStandPostSpawnPlan {
    pub motion: &'static str,
    pub solid: &'static str,
    pub show: bool,
    pub use_callback: &'static str,
    pub think_callback: &'static str,
    pub think_delay: f64,
}
/// Tank-stand `Think_TankStand` orchestration legs (frame advance +
/// `game.show` + 0.1s reschedule of `Think_TankStand`). The frame law
/// is [`tank_stand_next_frame`]; show/reschedule are host-bound
/// behind the plan (never faked).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankStandThinkPlan {
    pub next_frame: i32,
    pub show: bool,
    pub reschedule_delay: f64,
    pub reschedule_name: &'static str,
}
/// Tank-stand `Use_Boss3` effect orchestration legs
/// (`q2:boss-teleport` effect + removal). Origin reads
/// `game.body(entity).origin`; direction is `zero`, count/color are
/// `1/0`. Emission/removal stay host-bound behind the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankStandUseEffectPlan {
    pub effect: &'static str,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub count: i32,
    pub color: i32,
    pub remove: bool,
}

/// `predictAim`/`predictedDirection` adapter over the live host
/// (`Q2MonsterHost::trace_visible` carries the aim traces).
struct TankAimHost<'a> {
    host: &'a (dyn Q2MonsterHost + 'a),
    self_actor: u32,
    enemy: u32,
}

impl AimHost for TankAimHost<'_> {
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
        0x46004003
    }
    fn self_actor(&self) -> Option<u32> {
        Some(self.self_actor)
    }
    fn enemy_actor(&self) -> Option<u32> {
        Some(self.enemy)
    }
}

fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        None
    } else {
        Some([v[0] / len, v[1] / len, v[2] / len])
    }
}

fn tank_enemy_body(enemy: u32, host: &dyn Q2MonsterHost) -> EnemyBody {
    EnemyBody {
        origin: host.origin(enemy),
        velocity: host.velocity(enemy),
        view_height: host.view_height(enemy),
    }
}

/// `projectFlash` muzzle start (rerelease offset scaled by entity scale;
/// the director `project_flash` yaw approximation applies).
fn tank_flash_start(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
    flash: i32,
) -> [f64; 3] {
    let origin = host.origin(actor);
    let yaw = host.body_yaw(actor);
    let scale = director.get(actor).map(|m| m.scale).unwrap_or(1.0);
    let offset = muzzle_offset(true, flash as usize)
        .map(|m| [m.0 * scale, m.1 * scale, m.2 * scale])
        .unwrap_or([0.0, 0.0, 0.0]);
    project_flash(origin, yaw, offset)
}

/// `blindAim` (`tank.ts`): trace the (0, -20, 20) side offsets from
/// `start` toward `target`; the first clear side (`fraction >= 0.5`)
/// yields the shot direction, else no shot. `startSolid`/`allSolid`
/// have no host seam (see module header).
fn tank_blind_aim(
    actor: u32,
    host: &dyn Q2MonsterHost,
    start: [f64; 3],
    target: [f64; 3],
    yaw_deg: f64,
) -> Option<[f64; 3]> {
    let rad = yaw_deg.to_radians();
    let right = [rad.sin(), -rad.cos(), 0.0];
    for side in BLIND_SIDES {
        let end = [
            target[0] + right[0] * side,
            target[1] + right[1] * side,
            target[2],
        ];
        let trace = host.trace_visible(start, end, actor, BLIND_MASK);
        if trace.fraction >= BLIND_FRACTION {
            return normalize3([end[0] - start[0], end[1] - start[1], end[2] - start[2]]);
        }
    }
    None
}

/// Executable tank/commander `initialize`.
/// `health_multiplier` / `spawn_scale` are the host spawnfields
/// (`numberField(spawn, "health_multiplier", 1)` / `"scale"` — no seam).
/// Host remainder: health set carries through the plan (no host
/// health-write seam); hull `viewHeight` likewise. Commander `skin` /
/// `count` apply through the host seams.
#[allow(clippy::too_many_arguments)]
pub fn execute_tank_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    health_multiplier: f64,
    spawn_scale: f64,
    commander: bool,
) -> Option<TankInitializePlan> {
    let spawnflags = director.get(actor)?.spawnflags;
    let bit8 = (spawnflags & 8) != 0;
    if !bit8 && !commander {
        return None;
    }
    let health = if bit8 {
        Some(tank_init_health(health_multiplier))
    } else {
        None
    };
    let scaled = bit8 && tank_init_scaled(spawn_scale);
    if bit8 {
        if let Some(m) = director.get_mut(actor) {
            let h = tank_init_health(health_multiplier);
            m.health = h;
            m.max_health = h;
            if tank_init_scaled(spawn_scale) {
                m.scale = TANK_INIT_SCALE;
                m.bounds_min = TANK_INIT_BOUNDS_MIN;
                m.bounds_max = TANK_INIT_BOUNDS_MAX;
                m.normal_height = TANK_INIT_NORMAL_HEIGHT;
                m.mass = COMMANDER_MASS;
            }
        }
    }
    if commander {
        host.set_skin(actor, 2);
        host.set_count(actor, 1);
    }
    Some(TankInitializePlan {
        health,
        scale: scaled.then_some(TANK_INIT_SCALE),
        bounds_min: scaled.then_some(TANK_INIT_BOUNDS_MIN),
        bounds_max: scaled.then_some(TANK_INIT_BOUNDS_MAX),
        normal_height: scaled.then_some(TANK_INIT_NORMAL_HEIGHT),
        view_height: scaled.then_some(TANK_INIT_VIEW_HEIGHT),
        mass: scaled.then_some(COMMANDER_MASS),
    })
}

/// Executable tank `blocked` (`blockedCheckPlatform`).
/// Trace outcomes stay host-bound (the `PlatformHost` seam); the host
/// passes `platform_hit`, the director consumes it as blocked.
pub fn execute_tank_blocked(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
    platform_hit: bool,
) -> bool {
    platform_hit
}

/// Executable tank `tank_blind_check`: steer ideal yaw at blind target.
pub fn execute_tank_blind_check(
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
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let yaw = dy.atan2(dx).to_degrees();
    let yaw = if yaw < 0.0 { yaw + 360.0 } else { yaw };
    if let Some(m) = director.get_mut(actor) {
        m.ideal_yaw = yaw;
    }
}

/// Executable tank `tank_dead` (corpse): sets the tank corpse hull.
/// Host remainder: `corpse` flag, `serverFlags |= 2`, toss motion,
/// cancel and the `monster_dead_think` schedule have no seam.
pub fn execute_tank_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> ([f64; 3], [f64; 3]) {
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = TANK_CORPSE_BOUNDS.0;
        m.bounds_max = TANK_CORPSE_BOUNDS.1;
        m.dead = true;
    }
    TANK_CORPSE_BOUNDS
}

/// Executable tank `tank_shrink`: hull max-z (host applies the hull
/// plus `serverFlags |= 2`).
pub fn execute_tank_shrink(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> f64 {
    TANK_SHRINK_MAX_Z
}

/// Executable tank `TankBlaster` (frame callback).
/// Host remainder: `projectFlash` muzzle math beyond the yaw
/// approximation, `predictedDirection`/`blindAim` side traces and
/// `fireBlaster` spawn (traces/fires have no seam beyond the decisions
/// here); the muzzleflash emits through the host seam.
pub fn execute_tank_blaster(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<TankBlasterPlan> {
    let (frame, manual, blind_target) = {
        let m = director.get(actor)?;
        (m.frame, m.manual_steering, m.blind_target)
    };
    let enemy = director.get(actor)?.enemy?;
    let flash = tank_blaster_flash(frame);
    let start = tank_flash_start(director, actor, &*host, flash);
    let yaw = host.body_yaw(actor);
    let direction = if manual {
        tank_blind_aim(actor, &*host, start, blind_target, yaw)?
    } else {
        let body = tank_enemy_body(enemy, &*host);
        let adapter = TankAimHost {
            host: &*host,
            self_actor: actor,
            enemy,
        };
        predict_aim(
            &adapter,
            Some(&body),
            Some(actor),
            start,
            0.0,
            false,
            0.0,
            true,
        )?
        .direction
    };
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    let (damage, speed, effects) = TANK_BLASTER_SHOT;
    Some(TankBlasterPlan {
        flash,
        start,
        direction,
        damage,
        speed,
        effects,
    })
}

/// Executable tank `TankRocket` (frame callback).
/// `entity_speed` / `entity_accel` are caller-supplied host fields
/// (no seam); `projectFlash`, the blind/predict traces and
/// `fireRocket`/`fireHeatRocket` spawn stay host-bound.
#[allow(clippy::too_many_arguments)]
pub fn execute_tank_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    entity_speed: f64,
    entity_accel: f64,
) -> Option<TankRocketPlan> {
    let (frame, manual, blind_target, spawnflags) = {
        let m = director.get(actor)?;
        (m.frame, m.manual_steering, m.blind_target, m.spawnflags)
    };
    let enemy = director.get(actor)?.enemy?;
    let flash = tank_rocket_flash(frame);
    let heat = (spawnflags & 16) != 0;
    let speed = tank_rocket_speed(heat, entity_speed);
    let start = tank_flash_start(director, actor, &*host, flash);
    let yaw = host.body_yaw(actor);
    let enemy_origin = host.origin(enemy);
    let (enemy_bounds_min, _) = host.bounds(enemy);
    let target = if manual {
        blind_target
    } else {
        let head_roll = host.random();
        let head =
            head_roll < TANK_ROCKET_HEAD_CHANCE || start[2] < enemy_origin[2] + enemy_bounds_min[2];
        let mut target = if head {
            [
                enemy_origin[0],
                enemy_origin[1],
                enemy_origin[2] + host.view_height(enemy),
            ]
        } else {
            [
                enemy_origin[0],
                enemy_origin[1],
                enemy_origin[2] + enemy_bounds_min[2] + 1.0,
            ]
        };
        if host.random() < tank_rocket_predict_chance(host.skill()) {
            let body = tank_enemy_body(enemy, &*host);
            let adapter = TankAimHost {
                host: &*host,
                self_actor: actor,
                enemy,
            };
            if let Some(aim) = predict_aim(
                &adapter,
                Some(&body),
                Some(actor),
                start,
                speed,
                false,
                0.0,
                true,
            ) {
                target = aim.point;
            }
        }
        target
    };
    let direction = if manual {
        tank_blind_aim(actor, &*host, start, target, yaw)?
    } else {
        normalize3([
            target[0] - start[0],
            target[1] - start[1],
            target[2] - start[2],
        ])?
    };
    if !manual {
        let trace = host.trace_visible(start, target, actor, BLIND_MASK);
        let world = host.world_actor();
        let is_world = match trace.hit_actor {
            Some(hit) => hit == world,
            None => trace.hit_world,
        };
        if trace.fraction <= BLIND_FRACTION && is_world {
            return None;
        }
    }
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(TankRocketPlan {
        flash,
        heat,
        start,
        direction,
        damage: TANK_ROCKET_SHOT.0,
        speed,
        radius: TANK_ROCKET_SHOT.2,
        radius_damage: TANK_ROCKET_SHOT.3,
        accel: tank_rocket_accel(entity_accel),
    })
}

/// Executable tank `TankMachineGun` (frame callback).
/// Pitch derives from the enemy eye; the per-frame sweep follows
/// `tank_mg_yaw`. Bullet spawn stays host-bound.
pub fn execute_tank_machinegun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<TankMachineGunPlan> {
    let frame = director.get(actor)?.frame;
    let enemy = director.get(actor)?.enemy?;
    let flash = tank_machinegun_flash(frame);
    let start = tank_flash_start(director, actor, &*host, flash);
    let enemy_origin = host.origin(enemy);
    let eye = [
        enemy_origin[0],
        enemy_origin[1],
        enemy_origin[2] + host.view_height(enemy),
    ];
    let delta = [eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]];
    let hyp = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    // Native-ai x is -pitch; native forward z is -sin(x).
    let pitch_deg = -delta[2].atan2(hyp).to_degrees();
    let yaw_deg = tank_mg_yaw(frame, host.body_yaw(actor));
    let pitch = pitch_deg.to_radians();
    let yaw = yaw_deg.to_radians();
    let direction = [
        pitch.cos() * yaw.cos(),
        pitch.cos() * yaw.sin(),
        -pitch.sin(),
    ];
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    let (damage, spread, speed, range, kick) = TANK_MG_SHOT;
    Some(TankMachineGunPlan {
        flash,
        start,
        direction,
        damage,
        spread,
        speed,
        range,
        kick,
    })
}

/// Executable `rereleaseTankStandModule::spawn` (reuses the module
/// routing; the hull/think remainder is returned for the host).
pub fn execute_tank_stand_spawn(
    classname: &str,
    deathmatch: bool,
    spawn_scale: f64,
) -> Option<TankStandSpawnResult> {
    match tank_stand_spawn(classname, deathmatch) {
        Some(TankStandOutcome::Removed) => Some(TankStandSpawnResult::Removed),
        Some(TankStandOutcome::Spawned) => {
            let scale = if spawn_scale != 0.0 {
                spawn_scale
            } else {
                STAND_SCALE
            };
            Some(TankStandSpawnResult::Spawned(TankStandSpawnPlan {
                scale,
                model: TANK_MODEL,
                frame: tank_frame("stand01"),
                skin: 2,
                bounds_min: [
                    -STAND_BOUNDS_XY * scale,
                    -STAND_BOUNDS_XY * scale,
                    STAND_BOUNDS_Z_LOW * scale,
                ],
                bounds_max: [
                    STAND_BOUNDS_XY * scale,
                    STAND_BOUNDS_XY * scale,
                    STAND_BOUNDS_Z_HIGH * scale,
                ],
            }))
        }
        None => None,
    }
}

/// Executable `Think_TankStand`: frame advance; the host shows the
/// figure and reschedules at `TANK_STAND_THINK`.
pub fn execute_tank_stand_think(frame: i32) -> i32 {
    tank_stand_next_frame(frame)
}

/// Executable `Use_Boss3`: `q2:boss-teleport` effect + removal.
/// Both stay host-bound behind the plan (no seam; never faked).
pub fn execute_tank_stand_use(actor: u32, host: &dyn Q2MonsterHost) -> TankStandUsePlan {
    TankStandUsePlan {
        origin: host.origin(actor),
    }
}

/// Executable tank-stand post-spawn orchestration legs
/// (`rereleaseTankStandModule::spawn` tail): `motion`/`solid`/`show`/
/// `use`/`schedule` for the live stand figure. The host applies the
/// plan (motion/solid/show/use/schedule have no further seam).
pub fn execute_tank_stand_post_spawn() -> TankStandPostSpawnPlan {
    TankStandPostSpawnPlan {
        motion: TANK_STAND_MOTION,
        solid: TANK_STAND_SOLID,
        show: true,
        use_callback: crate::q2_rerelease_module::TANK_STAND_USE,
        think_callback: crate::q2_rerelease_module::TANK_STAND_THINK,
        think_delay: TANK_STAND_THINK,
    }
}

/// Executable `Think_TankStand` with orchestration legs: frame
/// advance plus `game.show` and the 0.1s reschedule of
/// `Think_TankStand`. Show/reschedule stay host-bound behind the
/// plan.
pub fn execute_tank_stand_think_plan(frame: i32) -> TankStandThinkPlan {
    TankStandThinkPlan {
        next_frame: execute_tank_stand_think(frame),
        show: true,
        reschedule_delay: TANK_STAND_THINK,
        reschedule_name: crate::q2_rerelease_module::TANK_STAND_THINK,
    }
}

/// Executable `Use_Boss3` with orchestration legs:
/// `q2:boss-teleport` effect (`origin`, `direction: zero`,
/// `count: 1`, `color: 0`) plus removal. Emission/removal stay
/// host-bound behind the plan.
pub fn execute_tank_stand_use_effect(
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> TankStandUseEffectPlan {
    TankStandUseEffectPlan {
        effect: TANK_STAND_EFFECT,
        origin: host.origin(actor),
        direction: [0.0, 0.0, 0.0],
        count: TANK_STAND_EFFECT_COUNT,
        color: TANK_STAND_EFFECT_COLOR,
        remove: true,
    }
}
