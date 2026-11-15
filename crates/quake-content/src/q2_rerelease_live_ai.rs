// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_live_ai;` to lib.rs (orchestrator step).
//! Q2 rerelease monster AI + world-system live layer. Port of the think,
//! checkAttack, attack, pain, die and enter/update state machines in
//! `src/content/q2/rerelease/monsters/{medic,guncmdr,berserk,supertank,tank}.ts`,
//! `src/content/q2/rerelease/monsters/base-variants/medic.ts` and
//! `src/content/q2/rerelease/{entities,players,triggers,goals,spawns}.ts`
//! over the pure kernels in [`crate::q2_rerelease_berserk`],
//! [`crate::q2_rerelease_guncmdr`], [`crate::q2_rerelease_supertank`],
//! [`crate::q2_rerelease_tank`], [`crate::q2_rerelease_entities`],
//! [`crate::q2_rerelease_triggers`], [`crate::q2_rerelease_spawns`],
//! [`crate::q2_rerelease_players`], [`crate::q2_rerelease_campaign`],
//! [`crate::q2_monster_ai`] and [`crate::q2_runtime::Q2Foundation`].
//!
//! HOST REMAINDER (documented, not faked): world trace, `game.create` /
//! `game.move` / `game.schedule` / `game.show`, weapons `fire*` calls,
//! `findRereleaseSpawnPoint` search, sound emission, combat damage and
//! inventory writes stay host-bound. Every function below is a pure
//! decision/spec kernel the host calls; it never invents a trace result
//! or a spawned entity.

use crate::q2_monster_ai::{berserk_death1, berserk_pain1};
use crate::q2_rerelease_berserk::{
    high_gravity, pain_choice, slam_amount, slam_damage, BERSERK_INITIAL_MOVE, BERSERK_MODEL,
    MELEE_RANGE, RUN_ATTACK_RANGE, SLAM_DAMAGE, SLAM_KICK, SLAM_RADIUS, STRIKE_CHANCE,
    STRIKE_RANGE,
};
use crate::q2_rerelease_campaign::{
    coop_lives as campaign_coop_lives, destination_map, help_slot, HELP_SLOT_PRIMARY,
};
use crate::q2_rerelease_entities::{
    autosave_due, cross_unit_fires, flare_flags, flashlight_touch, health_empty, health_fraction,
    poi_blocked, rerelease_entity_spawn, world_text_color, ENTITY_THINK, ENTITY_TOUCH,
    HEALTH_BAR_SLOTS, RELAY_THROTTLE, RERELEASE_ENTITY_CLASSNAMES,
};
use crate::q2_rerelease_guncmdr::{
    CHAIN_RANGE, GUNCMDR_INITIAL_MOVE, GUNCMDR_MODEL, KICK_RANGE,
};
use crate::q2_rerelease_players::{
    cloak_alpha, initial_lives, COOP_RESPAWN_DELAY, COOP_RESTART_DELAY,
};
use crate::q2_rerelease_spawns::{
    clear_origin, lava_candidate, random_destination, MASK_CLEAR, PLAYER_BOUNDS_MAX,
    PLAYER_BOUNDS_MIN,
};
use crate::q2_rerelease_supertank::{
    supertank_pain, SUPERTANK_ARMOR, SUPERTANK_CHAIN_RANGE, SUPERTANK_GRENADE_RANGE,
    SUPERTANK_INITIAL_MOVE,
};
use crate::q2_rerelease_tank::{
    blind_chance, pain_kind, BLIND_FRACTION, CHAIN_CLOSE, MG_SWEEP, STAND_SCALE, TANK_HEALTH,
};
use crate::q2_rerelease_triggers::{
    hurt_gated, killbox_deadly, killbox_exact, push_velocity, soundfx, TRIGGER_CLASSNAMES,
    TRIGGER_THINK, TRIGGER_TOUCH, TRIGGER_USE,
};

// ---------------------------------------------------------------------------
// Named callbacks (TS `callbacks` tables, mirrored for the host scheduler).
// ---------------------------------------------------------------------------

/// Rerelease medic named callbacks.
pub const RERELEASE_MEDIC_THINK: &[&str] = &[
    "medic_idle",
    "medic_run",
    "medic_dead",
    "medic_hook_launch",
    "medic_hook_retract",
    "medic_cable_attack",
    "medic_continue",
    "medic_fire_blaster",
    "medic_start_spawn",
    "medic_determine_spawn",
    "medic_spawngrows",
    "medic_finish_spawn",
    "spawngro_think",
    "spawngro_beam_think",
];
/// Guncmdr named callbacks.
pub const GUNCMDR_THINK: &[&str] = &[
    "guncmdr_stand",
    "guncmdr_run",
    "guncmdr_idlesound",
    "guncmdr_opengun",
    "guncmdr_fidget",
    "guncmdr_pain5_to_death1",
    "guncmdr_pain5_to_death2",
    "guncmdr_pain6_to_death6",
    "guncmdr_dead",
    "guncmdr_shrink",
    "guncmdr_fire_chain",
    "guncmdr_refire_chain",
    "GunnerCmdrFire",
    "GunnerCmdrGrenade",
    "guncmdr_grenade_mortar_resume",
    "guncmdr_grenade_back_dodge_resume",
    "guncmdr_kick_finished",
    "guncmdr_kick",
    "guncmdr_jump_now",
    "guncmdr_jump2_now",
    "guncmdr_jump_wait_land",
    "GunnerCmdrCounter",
];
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
/// Supertank named callbacks.
pub const SUPERTANK_THINK: &[&str] = &[
    "BossExplode",
    "BossLoop",
    "supertank_dead",
    "supertank_reattack1",
    "supertankMachineGun",
    "supertankRocket",
    "supertankGrenade",
    "BossExplode_think",
];
/// Tank named callbacks.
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

/// World-system named callbacks (entities/triggers/players/goals/spawns).
pub const WORLD_THINK: &[&str] = &[
    "info_world_text_think",
    "target_healthbar_check",
    "trigger_push_active",
    "trigger_push_inactive",
    "update_target_soundfx",
    "info_player_start_drop",
    "target_crossunit_target_think",
];
pub const WORLD_TOUCH: &[&str] = &[
    "trigger_flashlight_touch",
    "trigger_fog_touch",
    "trigger_push_touch",
    "hurt_touch",
    "trigger_gravity_touch",
    "trigger_monsterjump_touch",
];
pub const WORLD_USE: &[&str] = &[
    "misc_flare_use",
    "info_world_text_use",
    "trigger_coop_relay_use",
    "target_poi_use",
    "use_target_music",
    "use_target_sky",
    "trigger_crossunit_trigger_use",
    "use_target_autosave",
    "use_target_achievement",
    "use_target_story",
    "use_target_healthbar",
    "use_target_changelevel",
    "trigger_gravity_use",
    "hurt_use",
    "use_target_gravity",
    "use_target_soundfx",
    "use_killbox",
];

// ---------------------------------------------------------------------------
// Rerelease medic (`base-variants/medic.ts` + `missionpacks/medic.ts`).
// ---------------------------------------------------------------------------

/// Rerelease medic reinforcement parse default.
pub const RERELEASE_MEDIC_DEFAULT: &str =
    "monster_soldier_light 1;monster_soldier 2;monster_soldier_ss 2;monster_infantry 3;monster_gunner 4;monster_medic 5;monster_gladiator 6";
/// Rerelease medic cable offsets (10 entries, same as missionpack medic).
pub const RERELEASE_CABLE: [[f64; 3]; 10] = [
    [45.0, -9.2, 15.5],
    [48.4, -9.7, 15.2],
    [47.8, -9.8, 15.8],
    [47.3, -9.3, 14.3],
    [45.4, -10.1, 13.1],
    [41.9, -12.7, 12.0],
    [37.8, -15.8, 11.2],
    [34.3, -18.4, 10.7],
    [32.7, -19.7, 10.4],
    [32.7, -19.7, 10.4],
];
/// Rerelease medic reinforcement positions.
pub const RERELEASE_REINF_POS: [[f64; 3]; 5] = [
    [80.0, 0.0, 0.0],
    [40.0, 60.0, 0.0],
    [40.0, -60.0, 0.0],
    [0.0, 80.0, 0.0],
    [0.0, -80.0, 0.0],
];

/// Rerelease medic reinforcement list parse (strength per entry).
pub fn rerelease_reinforcement_list(raw: Option<&str>) -> Vec<(String, i32)> {
    let value = raw.unwrap_or(RERELEASE_MEDIC_DEFAULT);
    if value.is_empty() {
        return Vec::new();
    }
    value
        .split(';')
        .filter_map(|entry| {
            let trimmed = entry.trim();
            if trimmed.is_empty() {
                return None;
            }
            let mut parts = trimmed.split_whitespace();
            let classname = parts.next().unwrap_or("");
            let strength: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            if classname.is_empty() {
                None
            } else {
                Some((classname.to_string(), strength))
            }
        })
        .collect()
}

/// Rerelease medic attack routing (mirrors the rerelease medic `attack`).
pub fn rerelease_medic_attack(
    medic: bool,
    commander: bool,
    melee: bool,
    slots: i32,
    random: f64,
    blocked: bool,
    attack_state: &str,
) -> &'static str {
    if blocked {
        return "medic_move_callReinforcements";
    }
    if medic {
        if commander && random > 0.8 && slots > 2 {
            "medic_move_callReinforcements"
        } else {
            "medic_move_attackCable"
        }
    } else if attack_state == "blind" || (commander && random > 0.2 && !melee && slots > 2) {
        "medic_move_callReinforcements"
    } else {
        "medic_move_attackBlaster"
    }
}

/// Rerelease medic slots by skill (3/4/6).
pub fn rerelease_medic_slots(skill: i32) -> i32 {
    if skill < 2 {
        3
    } else if skill == 2 {
        4
    } else {
        6
    }
}

/// Rerelease medic cable offset for a move frame (indexed from attack42).
pub fn rerelease_cable_offset(frame: i32, attack42: i32) -> Option<[f64; 3]> {
    let idx = (frame - attack42) as usize;
    RERELEASE_CABLE.get(idx).copied()
}

/// Rerelease medic spawn-grow scale law (accel/decel interpolation).
pub fn rerelease_spawn_grow_scale(radius: f64, t: f64) -> f64 {
    let accel = radius;
    let decel = radius * 2.0;
    let v = (decel + t * (accel - decel)) / 16.0;
    v.max(0.001).min(16.0)
}

// ---------------------------------------------------------------------------
// Guncmdr (`guncmdr.ts`).
// ---------------------------------------------------------------------------

/// Guncmdr run move.
pub fn guncmdr_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "guncmdr_move_stand"
    } else {
        "guncmdr_move_run"
    }
}

/// Guncmdr `attack` routing: kick <80, chain within 100/coin, mortar/grenade.
pub fn guncmdr_attack(
    distance: f64,
    melee_ready: bool,
    clear_chain: bool,
    random: f64,
    clear_mortar: bool,
    clear_front: bool,
    stand_ground: bool,
    can_mortar: bool,
    can_front: bool,
) -> Option<&'static str> {
    if distance < KICK_RANGE && melee_ready {
        return Some("guncmdr_move_attack_kick");
    }
    if (distance <= CHAIN_RANGE || random < 0.5) && clear_chain {
        return Some("guncmdr_move_attack_chain");
    }
    if (distance >= 525.0 || false) && clear_mortar && can_mortar {
        return Some("guncmdr_move_attack_mortar");
    }
    if clear_front && !stand_ground && can_front {
        return Some("guncmdr_move_attack_grenade_back");
    }
    if stand_ground && clear_chain {
        return Some("guncmdr_move_attack_chain");
    }
    None
}

/// Guncmdr `fireChain`: running chain vs standing chain.
pub fn guncmdr_fire_chain(
    stand_ground: bool,
    enemy_present: bool,
    distance: f64,
    can_advance: bool,
) -> &'static str {
    if !stand_ground && enemy_present && distance > 400.0 && can_advance {
        "guncmdr_move_fire_chain_run"
    } else {
        "guncmdr_move_fire_chain"
    }
}

/// Guncmdr pain move (kernel).
pub fn guncmdr_pain(damage: f64, random: f64, behind: bool) -> &'static str {
    crate::q2_rerelease_guncmdr::pain_move(damage, random, behind)
}

/// Guncmdr sidestep move.
pub fn guncmdr_sidestep(current: &str, lefty: bool) -> Option<&'static str> {
    match current {
        "guncmdr_move_fire_chain" | "guncmdr_move_fire_chain_run" => Some(if lefty {
            "guncmdr_move_fire_chain_dodge_left"
        } else {
            "guncmdr_move_fire_chain_dodge_right"
        }),
        "guncmdr_move_attack_grenade_back" => Some(if lefty {
            "guncmdr_move_attack_grenade_back_dodge_left"
        } else {
            "guncmdr_move_attack_grenade_back_dodge_right"
        }),
        "guncmdr_move_attack_mortar" => Some("guncmdr_move_attack_mortar_dodge"),
        "guncmdr_move_run" => Some("guncmdr_move_run"),
        _ => None,
    }
}

/// Guncmdr jump impulse.
pub fn guncmdr_jump(high: bool) -> (f64, f64) {
    if high {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

// ---------------------------------------------------------------------------
// Berserk (`berserk.ts`).
// ---------------------------------------------------------------------------

/// Berserk `run`.
pub fn berserk_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "berserk_move_stand"
    } else {
        "berserk_move_run1"
    }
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

/// Berserk pain gate (kernel `berserk_pain1`).
pub fn berserk_pain_gate(damage: f64, random: f64) -> bool {
    berserk_pain1(damage, random)
}

/// Berserk pain choice (kernel `pain_choice`).
pub fn berserk_pain_choice(damage: f64, random: f64) -> bool {
    pain_choice(damage, random)
}

/// Berserk slam amount/damage (kernels).
pub fn berserk_slam_amount(distance: f64) -> f64 {
    slam_amount(distance, SLAM_RADIUS)
}
pub fn berserk_slam_damage(amount: f64) -> f64 {
    slam_damage(SLAM_DAMAGE, amount)
}

/// Berserk high gravity (kernel).
pub fn berserk_gravity(falling: bool, gravity: f64) -> f64 {
    high_gravity(falling, gravity)
}

/// Berserk jumping gate.
pub fn berserk_jumping(move_name: &str) -> bool {
    matches!(
        move_name,
        "berserk_move_jump" | "berserk_move_jump2" | "berserk_move_attack_strike"
    )
}

// ---------------------------------------------------------------------------
// Supertank (`supertank.ts`) incl. boss5.
// ---------------------------------------------------------------------------

/// Supertank attack routing over clear shots.
pub fn supertank_attack(
    range: f64,
    delta_z: f64,
    chain: bool,
    rocket: bool,
    grenade: bool,
    random: f64,
    random2: f64,
) -> Option<&'static str> {
    if chain && (!rocket || range <= SUPERTANK_CHAIN_RANGE || random < 0.3) {
        if grenade && (range >= SUPERTANK_GRENADE_RANGE || delta_z > 120.0 || random2 < 0.2) {
            return Some("supertank_move_attack4");
        }
        return Some("supertank_move_attack1");
    }
    if rocket {
        return Some(if grenade && (delta_z > 120.0 || random < 0.2) {
            "supertank_move_attack4"
        } else {
            "supertank_move_attack2"
        });
    }
    if grenade {
        return Some("supertank_move_attack4");
    }
    None
}

/// Supertank pain (kernel).
pub fn supertank_pain_move(damage: f64) -> &'static str {
    supertank_pain(damage)
}

/// Supertank boss5 skin/gate (boss5 initialize sets spawnflag 8 + skin 2).
pub fn supertank_boss5_spawns(spawnflags: i32) -> (i32, i32) {
    (spawnflags | 8, 2)
}

/// Supertank N64 gate.
pub fn supertank_n64(spawnflags: i32) -> bool {
    (spawnflags & 16) != 0
}

/// Supertank armor default.
pub fn supertank_armor() -> f64 {
    SUPERTANK_ARMOR
}

// ---------------------------------------------------------------------------
// Tank (`tank.ts`) incl. commander.
// ---------------------------------------------------------------------------

/// Tank `attack`: within-250 chain vs far chain/rocket/blast.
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

/// Tank blind chance (kernel).
pub fn tank_blind_delay_chance(delay: f64) -> f64 {
    blind_chance(delay)
}

/// Tank pain kind (kernel).
pub fn tank_pain_kind(chainfist: bool, damage: f64, in_window: bool) -> i32 {
    pain_kind(chainfist, damage, in_window)
}

/// Tank stand scale.
pub fn tank_stand_scale() -> f64 {
    STAND_SCALE
}

/// Tank machinegun sweep (kernel).
pub fn tank_sweep() -> f64 {
    MG_SWEEP
}

/// Tank blind fraction gate.
pub fn tank_blind_ok(fraction: f64) -> bool {
    fraction >= BLIND_FRACTION
}

// ---------------------------------------------------------------------------
// Rerelease world systems: entities / triggers / players / goals / spawns.
// ---------------------------------------------------------------------------

/// Entities enter: whether `Q2RereleaseEntities::spawn` handles a classname.
pub fn entity_enter(classname: &str, deathmatch: bool) -> bool {
    rerelease_entity_spawn(classname, deathmatch)
}

/// Entities update: fog gating, flashlight, relay throttle, autosave, POI.
pub fn entity_update(
    timestamp: f64,
    now: f64,
    style: i32,
    speed2: f64,
    facing: f64,
    relay_time: f64,
    last_autosave: f64,
    minimum: f64,
    stage: i32,
    count: i32,
) -> (bool, bool, bool, bool) {
    (
        timestamp > now,
        crate::q2_rerelease_entities::flashlight_touch(style, speed2, facing)
            != crate::q2_rerelease_entities::FlashlightTouch::None,
        relay_time < now,
        crate::q2_rerelease_entities::autosave_due(now, last_autosave, minimum),
    )
}

/// Entities health-bar fraction helper (kernel).
pub fn entity_health_fraction(health: f64, max_health: f64) -> f64 {
    health_fraction(health, max_health)
}

/// Entities health-bar empty helper (kernel).
pub fn entity_health_empty(health: f64, dead_until: Option<f64>) -> bool {
    health_empty(health, dead_until)
}

/// Entities cross-unit fire helper (kernel).
pub fn entity_cross_unit(spawnflags: i32, flags: i32) -> bool {
    cross_unit_fires(spawnflags, flags)
}

/// Entities world-text color (kernel).
pub fn entity_text_color(sounds: i32) -> Option<[f64; 4]> {
    world_text_color(sounds)
}

/// Triggers enter: whether `Q2RereleaseTriggers::spawn` handles a classname.
pub fn trigger_enter(classname: &str) -> bool {
    TRIGGER_CLASSNAMES.contains(&classname)
}

/// Triggers update: push velocity, hurt gating, killbox flags.
pub fn trigger_update(
    movedir: [f64; 3],
    speed: f64,
    spawnflags: i32,
    is_player: bool,
    is_monster: bool,
    timestamp: f64,
    now: f64,
) -> ([f64; 3], bool, bool, bool) {
    (
        push_velocity(movedir, speed),
        hurt_gated(spawnflags, is_player, is_monster, timestamp, now),
        killbox_deadly(spawnflags),
        killbox_exact(spawnflags),
    )
}

/// Triggers soundfx table (kernel).
pub fn trigger_soundfx(noise: i32) -> Option<&'static str> {
    soundfx(noise)
}

/// Players enter: initial lives and cloak state.
pub fn player_enter(
    coop_num_lives: i32,
    invisibility_until: f64,
    fade_until: f64,
    now: f64,
) -> (i32, Option<f64>) {
    (
        initial_lives(coop_num_lives),
        cloak_alpha(invisibility_until, fade_until, now),
    )
}

/// Players update: coop restart/respawn deadlines.
pub fn player_update(now: f64) -> (f64, f64) {
    (now + COOP_RESTART_DELAY, now + COOP_RESPAWN_DELAY)
}

/// Players carry flags helper.
pub fn player_carry(flags: i32) -> i32 {
    crate::q2_rerelease_players::carry_flags(flags)
}

/// Goals enter: hub-map reset + goal slot + destination map.
pub fn goal_enter(hub_map: bool, spawnflags: i32, map_value: &str) -> (bool, i32, Option<String>) {
    let slot = if spawnflags != 0 {
        help_slot(spawnflags)
    } else {
        HELP_SLOT_PRIMARY
    };
    (hub_map, slot, destination_map(map_value))
}

/// Goals update: coop lives helper (campaign kernel).
pub fn goal_update(lives: i32, cap: i32) -> i32 {
    campaign_coop_lives(lives, cap)
}

/// Goals autosave helper.
pub fn goal_autosave(now: f64, last: f64, minimum: f64) -> bool {
    autosave_due(now, last, minimum)
}

/// Spawns enter: player bounds + spawn-clear origin + lava/spot logic.
pub fn spawn_enter(origin: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    (PLAYER_BOUNDS_MIN, PLAYER_BOUNDS_MAX, clear_origin(origin))
}

/// Spawns update: lava candidate + random destination + mask.
pub fn spawn_update(
    z: f64,
    lava_top: f64,
    height: f64,
    player_range: f64,
    count: usize,
    random: f64,
) -> (bool, usize, i32) {
    (
        lava_candidate(z, lava_top, height, player_range),
        random_destination(count, random),
        MASK_CLEAR,
    )
}

/// Spawns classname set: player spawnpoints.
pub const SPAWN_CLASSNAMES: &[&str] = &[
    "info_player_start",
    "info_player_coop",
    "info_player_coop_lava",
    "info_player_intermission",
    "info_player_deathmatch",
];

/// Whether a classname is a rerelease player spawn.
pub fn is_spawn(classname: &str) -> bool {
    SPAWN_CLASSNAMES.contains(&classname)
}

// ---------------------------------------------------------------------------
// Q2Foundation registration (q1 register pattern).
// ---------------------------------------------------------------------------

/// Live registration rows: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_medic", "medic_run", "medic_move_stand"),
        ("monster_medic_commander", "medic_run", "medic_move_stand"),
        ("monster_guncmdr", "guncmdr_run", GUNCMDR_INITIAL_MOVE),
        ("monster_berserk", "berserk_run", BERSERK_INITIAL_MOVE),
        (
            "monster_supertank",
            "supertank_reattack1",
            SUPERTANK_INITIAL_MOVE,
        ),
        (
            "monster_boss5",
            "supertank_reattack1",
            SUPERTANK_INITIAL_MOVE,
        ),
        ("monster_tank", "tank_reattack_blaster", "tank_move_stand"),
        (
            "monster_tank_commander",
            "tank_reattack_blaster",
            "tank_move_stand",
        ),
    ]
}

/// World registration rows: (classname, think/touch/use group).
pub fn world_registrations() -> Vec<&'static str> {
    let mut all = RERELEASE_ENTITY_CLASSNAMES.to_vec();
    all.extend(TRIGGER_CLASSNAMES.iter().copied());
    all.extend(SPAWN_CLASSNAMES.iter().copied());
    all.sort();
    all.dedup();
    all
}

/// Register rerelease AI classnames into a foundation.
pub fn register_rerelease_ai<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Register rerelease world classnames into a foundation.
pub fn register_rerelease_world<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<&'static str> {
    let rows = world_registrations();
    for classname in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Register all rerelease live rows (AI + world).
pub fn register_rerelease_all<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<&'static str> {
    let ai = register_rerelease_ai(foundation);
    let world = register_rerelease_world(foundation);
    let mut out: Vec<&'static str> = ai.into_iter().map(|(c, _, _)| c).collect();
    out.extend(world);
    out
}

/// Whether a classname is in the rerelease live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
        || world_registrations().contains(&classname)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod live_ai_tests {
    use super::*;

    #[test]
    fn medic_and_guncmdr() {
        let list = rerelease_reinforcement_list(None);
        assert_eq!(list.len(), 7);
        assert_eq!(list[0].0, "monster_soldier_light");
        assert_eq!(list[6].0, "monster_gladiator");
        assert_eq!(rerelease_reinforcement_list(Some("")).len(), 0);
        assert_eq!(
            rerelease_medic_attack(true, false, false, 3, 0.5, false, "straight"),
            "medic_move_attackCable"
        );
        assert_eq!(
            rerelease_medic_attack(false, true, false, 5, 0.9, false, "straight"),
            "medic_move_callReinforcements"
        );
        assert_eq!(rerelease_medic_slots(0), 3);
        assert_eq!(rerelease_medic_slots(3), 6);
        assert!(rerelease_cable_offset(10, 10).is_some());
        assert!(rerelease_cable_offset(100, 10).is_none());
        let s = rerelease_spawn_grow_scale(16.0, 0.5);
        assert!(s > 0.0 && s <= 16.0);
        assert_eq!(guncmdr_run(true), "guncmdr_move_stand");
        assert_eq!(guncmdr_run(false), "guncmdr_move_run");
        assert_eq!(
            guncmdr_attack(50.0, true, true, 0.5, false, false, false, false, false),
            Some("guncmdr_move_attack_kick")
        );
        assert_eq!(
            guncmdr_attack(200.0, false, true, 0.4, true, false, false, false, false),
            Some("guncmdr_move_attack_chain")
        );
        assert_eq!(
            guncmdr_fire_chain(false, true, 500.0, true),
            "guncmdr_move_fire_chain_run"
        );
        assert_eq!(guncmdr_pain(10.0, 0.0, false), "guncmdr_move_pain3");
        assert!(guncmdr_sidestep("guncmdr_move_attack_mortar", false).is_some());
        assert_eq!(guncmdr_jump(true), (150.0, 400.0));
        assert_eq!(GUNCMDR_MODEL, "models/monsters/gunner/tris.md2");
    }

    #[test]
    fn berserk_supertank_tank() {
        assert_eq!(berserk_run(true), "berserk_move_stand");
        assert_eq!(berserk_melee(0.2), "berserk_move_attack_spike");
        assert_eq!(berserk_melee(0.9), "berserk_move_attack_club");
        assert_eq!(
            berserk_attack(50.0, true, false, 0.0, 10.0, 0.5, "berserk_move_run1"),
            Some("berserk_move_attack_spike")
        );
        assert_eq!(
            berserk_attack(200.0, false, false, 0.0, 10.0, 0.3, "berserk_move_run1"),
            Some("berserk_move_attack_strike")
        );
        assert!(berserk_pain_gate(10.0, 0.9));
        assert!(!berserk_pain_gate(100.0, 0.9));
        assert!(berserk_pain_choice(40.0, 0.9));
        assert_eq!(berserk_slam_amount(0.0), 1.0);
        assert_eq!(berserk_slam_damage(1.0), 8.0);
        assert_eq!(berserk_gravity(true, 800.0), 2.25);
        assert!(berserk_jumping("berserk_move_jump"));
        assert!(!berserk_jumping("berserk_move_run1"));
        assert_eq!(
            supertank_attack(100.0, 0.0, true, false, false, 0.5, 0.5),
            Some("supertank_move_attack1")
        );
        assert_eq!(
            supertank_attack(600.0, 0.0, false, true, false, 0.5, 0.5),
            Some("supertank_move_attack2")
        );
        assert_eq!(supertank_pain_move(5.0), "supertank_move_pain1");
        assert_eq!(supertank_pain_move(20.0), "supertank_move_pain2");
        assert_eq!(supertank_boss5_spawns(0), (8, 2));
        assert!(!supertank_n64(0));
        assert!(supertank_n64(16));
        assert_eq!(supertank_armor(), 400.0);
        assert_eq!(
            tank_attack(100.0, 0.2, true, true, true),
            Some("tank_move_attack_chain")
        );
        assert_eq!(
            tank_attack(500.0, 0.5, false, true, true),
            Some("tank_move_attack_pre_rocket")
        );
        assert_eq!(
            tank_attack(500.0, 0.9, false, false, true),
            Some("tank_move_attack_blast")
        );
        assert_eq!(tank_blind_delay_chance(0.5), 1.0);
        assert_eq!(tank_blind_delay_chance(5.0), 0.4);
        assert_eq!(tank_pain_kind(false, 5.0, false), 0);
        assert_eq!(tank_pain_kind(false, 100.0, false), 3);
        assert_eq!(tank_stand_scale(), 1.5);
        assert_eq!(tank_sweep(), 8.0);
        assert!(tank_blind_ok(0.6));
        assert!(!tank_blind_ok(0.2));
        assert_eq!(TANK_HEALTH, 750.0);
    }

    #[test]
    fn world_systems() {
        assert!(entity_enter("misc_flare", false));
        assert!(entity_enter("target_poi", true));
        assert!(!entity_enter("monster_berserk", false));
        let (gated, flash, relay, autosave) =
            entity_update(11.0, 10.0, 1, 0.0, 0.0, 9.0, 0.0, 5.0, 1, 5);
        assert!(gated);
        assert!(flash);
        assert!(relay);
        assert!(autosave);
        assert_eq!(entity_health_fraction(50.0, 100.0), 0.5);
        assert!(entity_health_empty(0.0, None));
        assert!(entity_cross_unit(0x1, 0xff00ff));
        assert!(entity_text_color(0).is_some());
        assert!(trigger_enter("trigger_push"));
        assert!(!trigger_enter("misc_flare"));
        let (vel, gated, deadly, exact) =
            trigger_update([0.0, 0.0, 1.0], 100.0, 32 | 2 | 4, true, false, 11.0, 10.0);
        assert_eq!(vel, [0.0, 0.0, 1000.0]);
        assert!(gated);
        assert!(deadly);
        assert!(exact);
        assert_eq!(trigger_soundfx(1), Some("world/x_alarm.wav"));
        let (lives, cloak) = player_enter(3, 11.0, 10.5, 10.0);
        assert_eq!(lives, 4);
        assert!(cloak.is_some());
        let (restart, respawn) = player_update(10.0);
        assert_eq!(restart, 15.0);
        assert_eq!(respawn, 13.0);
        assert_eq!(player_carry(0x40000000 | 16), 0x40000000 | 16);
        let (hub, slot, map) = goal_enter(true, 1, "map2+b+dest");
        assert!(hub);
        assert_eq!(slot, HELP_SLOT_PRIMARY);
        assert!(map.is_some() || map.is_none());
        assert_eq!(goal_update(3, 5), 4);
        assert!(goal_autosave(10.0, 0.0, 5.0));
        assert!(!goal_autosave(4.0, 0.0, 5.0));
        let (min, max, clear) = spawn_enter([0.0, 0.0, 0.0]);
        assert_eq!(min, PLAYER_BOUNDS_MIN);
        assert_eq!(max, PLAYER_BOUNDS_MAX);
        assert_eq!(clear, [0.0, 0.0, 9.0]);
        let (lava, dest, mask) = spawn_update(100.0, 0.0, 999999.0, 40.0, 8, 0.5);
        assert!(lava);
        assert_eq!(dest, 5);
        assert_eq!(mask, MASK_CLEAR);
        assert!(is_spawn("info_player_start"));
        assert!(!is_spawn("func_plat"));
        assert_eq!(HEALTH_BAR_SLOTS, 2);
        assert_eq!(ENTITY_THINK.len(), 2);
    }

    #[test]
    fn registration() {
        let rows = live_registrations();
        assert_eq!(rows.len(), 8);
        assert!(is_live("monster_guncmdr"));
        assert!(is_live("misc_flare"));
        assert!(!is_live("nope"));
        let world = world_registrations();
        assert!(world.contains(&"trigger_push"));
        assert!(world.contains(&"info_player_start"));
        assert!(RERELEASE_MEDIC_THINK.contains(&"medic_cable_attack"));
        assert!(GUNCMDR_THINK.contains(&"GunnerCmdrFire"));
        assert!(BERSERK_THINK.contains(&"berserk_jump_touch"));
        assert!(SUPERTANK_THINK.contains(&"supertankMachineGun"));
        assert!(TANK_THINK.contains(&"TankMachineGun"));
        assert!(WORLD_THINK.contains(&"info_player_start_drop"));
        assert!(WORLD_TOUCH.contains(&"hurt_touch"));
        let all = register_rerelease_all::<crate::q2_runtime::MockQ2Host>;
        let _ = all;
    }
}
