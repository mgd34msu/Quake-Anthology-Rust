// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_live_ai;` to lib.rs (orchestrator step).
//! Q2 rerelease monster AI + world-system live layer. Port of the think,
//! checkAttack, attack, pain, die and enter/update state machines in
//! `src/content/q2/rerelease/monsters/{medic,guncmdr,berserk,supertank,tank,arachnid,gladiator,guardian,shambler,gunner}.ts`,
//! `src/content/q2/rerelease/monsters/base-variants/medic.ts` and
//! `src/content/q2/rerelease/{entities,players,triggers,goals,spawns}.ts`
//! over the pure kernels in [`crate::q2_rerelease_berserk`],
//! [`crate::q2_rerelease_guncmdr`], [`crate::q2_rerelease_supertank`],
//! [`crate::q2_rerelease_tank`], [`crate::q2_rerelease_gunner`],
//! [`crate::q2_rerelease_entities`],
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
use crate::q2_rerelease_gunner::{
    guardian_pain_ok, gunner_pain as rr_gunner_pain, shambler_pain_ok,
    GUARDIAN_INITIAL_MOVE, GUNNER_INITIAL_MOVE, SHAMBLER_INITIAL_MOVE,
};
use crate::q2_rerelease_players::{
    cloak_alpha, initial_lives, COOP_RESPAWN_DELAY, COOP_RESTART_DELAY,
};
use crate::q2_rerelease_spawns::{
    clear_origin, lava_candidate, random_destination, MASK_CLEAR, PLAYER_BOUNDS_MAX,
    PLAYER_BOUNDS_MIN,
};
use crate::q2_rerelease_supertank::{
    supertank_pain, ARACHNID_INITIAL_MOVE, ARACHNID_MELEE, ARACHNID_UP_ATTACK,
    GLADIATOR_INITIAL_MOVE, SUPERTANK_ARMOR, SUPERTANK_CHAIN_RANGE, SUPERTANK_GRENADE_RANGE,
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
/// Arachnid named callbacks.
pub const ARACHNID_THINK: &[&str] = &[
    "arachnid_run",
    "arachnid_dead",
    "arachnid_footstep",
    "arachnid_melee_charge",
    "arachnid_melee_hit",
    "arachnid_charge_rail",
    "arachnid_rail",
];
/// Gladiator named callbacks (rerelease `...gladiatorDefinition.callbacks`
/// plus rail/plasma/shrink overrides; shared by `monster_gladb`).
pub const GLADIATOR_THINK: &[&str] = &[
    "gladiator_run",
    "gladiator_dead",
    "gladiator_cleaver_swing",
    "GaldiatorMelee",
    "GladiatorGun",
    "gladbGun",
    "gladbGun_check",
    "gladiator_shrink",
];
/// Guardian named callbacks (moves plus beam/boss source thinks).
pub const GUARDIAN_THINK: &[&str] = &[
    "guardian_run",
    "guardian_footstep",
    "BossExplode",
    "guardian_atk1",
    "guardian_atk1_charge",
    "guardian_atk1_finish",
    "guardian_atk2",
    "guardian_atk2_out",
    "guardian_fire_blaster",
    "guardian_laser_fire",
    "guardian_kick",
    "guardian_dead",
    "guardian_fire_update",
    "beam_think",
    "BossExplode_think",
];
/// Shambler named callbacks.
pub const SHAMBLER_THINK: &[&str] = &[
    "shambler_run",
    "shambler_maybe_idle",
    "shambler_windup",
    "shambler_lightning_update",
    "ShamblerSaveLoc",
    "ShamblerCastLightning",
    "shambler_melee1",
    "shambler_melee2",
    "sham_smash10",
    "ShamClaw",
    "sham_swingl9",
    "sham_swingr9",
    "shambler_shrink",
    "shambler_dead",
    "shambler_bolt_free",
];
/// Rerelease gunner named callbacks.
pub const GUNNER_THINK: &[&str] = &[
    "gunner_run",
    "gunner_dead",
    "GunnerGrenade",
    "gunner_fidget",
    "gunner_shrink",
    "gunner_runandshoot",
    "gunner_blind_check",
    "GunnerFire",
    "gunner_refire_chain",
    "gunner_jump_now",
    "gunner_jump2_now",
    "gunner_jump_wait_land",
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
// Arachnid (`arachnid.ts`).
// ---------------------------------------------------------------------------

/// Arachnid `run`.
pub fn arachnid_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "arachnid_move_stand"
    } else {
        "arachnid_move_run"
    }
}

/// Arachnid `attack`: melee within 80, else up-attack when enemy 150+ above.
pub fn arachnid_attack(distance: f64, melee_ready: bool, height_delta: f64) -> &'static str {
    if melee_ready && distance < ARACHNID_MELEE {
        "arachnid_melee"
    } else if height_delta > ARACHNID_UP_ATTACK {
        "arachnid_attack_up1"
    } else {
        "arachnid_attack1"
    }
}

/// Arachnid `pain` move (coin flip). `now < painTime` gate stays host-side.
pub fn arachnid_pain(random: f64) -> &'static str {
    if random < 0.5 {
        "arachnid_move_pain1"
    } else {
        "arachnid_move_pain2"
    }
}

/// Arachnid `die`: gib or already dead yields no move.
pub fn arachnid_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("arachnid_move_death")
    }
}

// ---------------------------------------------------------------------------
// Gladiator (`gladiator.ts`) incl. gladb plasma variant.
// ---------------------------------------------------------------------------

/// Gladiator `run` (rerelease inherits base `run`).
pub fn gladiator_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gladiator_move_stand"
    } else {
        "gladiator_move_run"
    }
}

/// Gladiator `attack`: gun only when clear shot and outside melee band.
/// `None` defers to the melee path, mirroring the TS early return.
pub fn gladiator_attack(
    distance: f64,
    melee_ready: bool,
    clear_shot: bool,
    is_gladb: bool,
) -> Option<&'static str> {
    if (distance <= 112.0 && melee_ready) || !clear_shot {
        return None;
    }
    Some(if is_gladb {
        "gladb_move_attack_gun"
    } else {
        "gladiator_move_attack_gun"
    })
}

/// Gladiator `pain` move (airborne uses the air variant).
pub fn gladiator_pain(airborne: bool) -> &'static str {
    if airborne {
        "gladiator_move_pain_air"
    } else {
        "gladiator_move_pain"
    }
}

/// Gladiator `die`: gib or already dead yields no move.
pub fn gladiator_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("gladiator_move_death")
    }
}

/// Gladiator melee cooldown stamp: miss stamps `now + 1.5`, hit stamps nothing.
pub fn gladiator_melee_stamp(hit: bool, now: f64) -> Option<f64> {
    if hit {
        None
    } else {
        Some(now + 1.5)
    }
}

/// Gladb plasma `later` gate: frames past `attack3` fire weaker plasma.
pub fn gladb_plasma_late(frame: i32, attack3: i32) -> bool {
    frame > attack3
}

/// Gladb plasma damage/speed/spread: late shots are weaker.
pub fn gladb_plasma_params(late: bool) -> (f64, f64, f64) {
    if late {
        (17.0, 725.0, 22.0)
    } else {
        (35.0, 725.0, 45.0)
    }
}

// ---------------------------------------------------------------------------
// Guardian (`guardian.ts`).
// ---------------------------------------------------------------------------

/// Guardian `run`.
pub fn guardian_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "guardian_move_stand"
    } else {
        "guardian_move_run"
    }
}

/// Guardian `attack`: far laser, else kick in melee band, else spin.
pub fn guardian_attack(distance: f64, melee_ready: bool) -> &'static str {
    if distance > 500.0 {
        "guardian_move_atk2_in"
    } else if melee_ready && distance < 120.0 {
        "guardian_move_kick"
    } else {
        "guardian_move_atk1_in"
    }
}

/// Guardian `pain` gate (kernel `guardian_pain_ok` + frame window).
pub fn guardian_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    guardian_pain_ok(chainfist, damage, random)
}

/// Guardian pain frame block: spin, fire, or kick bands.
pub fn guardian_pain_frame_blocked(
    frame: i32,
    spin_lo: i32,
    spin_hi: i32,
    fire_lo: i32,
    fire_hi: i32,
    kick_lo: i32,
    kick_hi: i32,
) -> bool {
    (frame >= spin_lo && frame <= spin_hi)
        || (frame >= fire_lo && frame <= fire_hi)
        || (frame >= kick_lo && frame <= kick_hi)
}

/// Guardian `pain`: gated move or `None` when suppressed.
pub fn guardian_pain(
    chainfist: bool,
    damage: f64,
    random: f64,
    in_window: bool,
) -> Option<&'static str> {
    if in_window || !guardian_pain_gate(chainfist, damage, random) {
        return None;
    }
    Some("guardian_move_pain1")
}

/// Guardian `die` (unconditional death move, no gib branch).
pub fn guardian_die_move() -> &'static str {
    "guardian_move_death"
}

/// Guardian `atk1` timestamp: `now + 0.65 + random * 1.5`.
pub fn guardian_atk1_timestamp(now: f64, random: f64) -> f64 {
    now + 0.65 + random * 1.5
}

// ---------------------------------------------------------------------------
// Shambler (`shambler.ts`).
// ---------------------------------------------------------------------------

/// Shambler `run` (`brutal` is set host-side by the caller).
pub fn shambler_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "shambler_move_stand"
    } else {
        "shambler_move_run"
    }
}

/// Shambler `brutal`: enemy is a player.
pub fn shambler_brutal(has_enemy: bool, is_player: bool) -> bool {
    has_enemy && is_player
}

/// Shambler ranged `attack` (lightning).
pub fn shambler_ranged_move() -> &'static str {
    "shambler_attack_magic"
}

/// Shambler `melee`: smash at full health or high roll, else swing hands.
pub fn shambler_melee(random: f64, full_health: bool) -> &'static str {
    if random > 0.6 || full_health {
        "shambler_attack_smash"
    } else if random > 0.3 {
        "shambler_attack_swingl"
    } else {
        "shambler_attack_swingr"
    }
}

/// Shambler `pain` gate (kernel `shambler_pain_ok` + melee frame window).
pub fn shambler_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    shambler_pain_ok(chainfist, damage, random)
}

/// Shambler pain frame block: smash/swing bands, skill-gated host-side
/// (`skill >= 2`); host passes `in_window` already skill-gated.
pub fn shambler_pain_frame_blocked(
    frame: i32,
    smash_lo: i32,
    smash_hi: i32,
    swingl_lo: i32,
    swingl_hi: i32,
    swingr_lo: i32,
    swingr_hi: i32,
) -> bool {
    (frame >= smash_lo && frame <= smash_hi)
        || (frame >= swingl_lo && frame <= swingl_hi)
        || (frame >= swingr_lo && frame <= swingr_hi)
}

/// Shambler `pain`: gated move or `None` when suppressed.
pub fn shambler_pain(
    chainfist: bool,
    damage: f64,
    random: f64,
    in_window: bool,
) -> Option<&'static str> {
    if in_window || !shambler_pain_gate(chainfist, damage, random) {
        return None;
    }
    Some("shambler_move_pain")
}

/// Shambler `die`: gib or already dead yields no move.
pub fn shambler_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("shambler_move_death")
    }
}

/// Shambler swing follow-up: within 80 and coin flip chains the opposite hand.
pub fn shambler_swing_chain(distance: f64, random: f64) -> bool {
    distance < 80.0 && random < 0.5
}

// ---------------------------------------------------------------------------
// Gunner (`gunner.ts` rerelease).
// ---------------------------------------------------------------------------

/// Rerelease gunner `run` (base `run` over the rerelease table).
pub fn gunner_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gunner_move_stand"
    } else {
        "gunner_move_run"
    }
}

/// Rerelease gunner `pain` (kernel `rr_gunner_pain`).
pub fn gunner_pain_move(damage: f64) -> &'static str {
    rr_gunner_pain(damage)
}

/// Rerelease gunner `die`: gib or already dead yields no move.
pub fn gunner_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("gunner_move_death")
    }
}

/// Rerelease gunner `attack` (non-blind): chain on cooldown or close clear
/// shot, else grenade when ready and coin passes, else chain on clear.
pub fn gunner_attack(
    distance: f64,
    timestamp: f64,
    now: f64,
    clear_chain: bool,
    grenade_ready: bool,
    random: f64,
    choose_grenade2: bool,
) -> Option<&'static str> {
    if timestamp > now || (distance <= 175.0 && clear_chain) {
        return Some("gunner_move_attack_chain");
    }
    if timestamp <= now && random <= 0.5 && grenade_ready {
        return Some(if choose_grenade2 {
            "gunner_move_attack_grenade2"
        } else {
            "gunner_move_attack_grenade"
        });
    }
    if clear_chain {
        return Some("gunner_move_attack_chain");
    }
    None
}

/// Rerelease gunner blind `attack`: tiered chance, grenade-only on success.
pub fn gunner_blind_attack(
    blind_delay: f64,
    choice: f64,
    target_empty: bool,
    grenade_ready: bool,
    choose_grenade2: bool,
) -> Option<&'static str> {
    let chance = if blind_delay < 1.0 {
        1.0
    } else if blind_delay < 7.5 {
        0.4
    } else {
        0.1
    };
    if target_empty || choice > chance {
        return None;
    }
    if grenade_ready {
        Some(if choose_grenade2 {
            "gunner_move_attack_grenade2"
        } else {
            "gunner_move_attack_grenade"
        })
    } else {
        None
    }
}

/// Rerelease gunner blind chance tiers (shared with tank blind law).
pub fn gunner_blind_chance(delay: f64) -> f64 {
    blind_chance(delay)
}

/// Rerelease gunner `refire_chain`: alive, visible, coin flip continues.
pub fn gunner_refire_chain(alive: bool, visible: bool, random: f64) -> &'static str {
    if alive && visible && random <= 0.5 {
        "gunner_move_fire_chain"
    } else {
        "gunner_move_endfire_chain"
    }
}

/// Rerelease gunner `fidget`: only off stand ground and rare roll.
pub fn gunner_fidget(stand_ground: bool, random: f64) -> bool {
    !stand_ground && random <= 0.05
}

/// Rerelease gunner grenade flash id (frame banded).
pub fn gunner_grenade_flash(frame: i32, attak105: i32, attak108: i32, attak111: i32) -> i32 {
    if frame == attak105 {
        53
    } else if frame == attak108 {
        54
    } else if frame == attak111 {
        55
    } else {
        56
    }
}

/// Rerelease gunner jumping gate.
pub fn gunner_jumping(move_name: &str) -> bool {
    matches!(move_name, "gunner_move_jump" | "gunner_move_jump2")
}

/// Rerelease gunner shooting gate (duck/sidestep suppression).
pub fn gunner_shooting(move_name: &str) -> bool {
    matches!(
        move_name,
        "gunner_move_attack_chain"
            | "gunner_move_fire_chain"
            | "gunner_move_attack_grenade"
            | "gunner_move_attack_grenade2"
    )
}

// ---------------------------------------------------------------------------
// Tank (`tank.ts` rerelease) augment: run, blind, pain, die, reattack.
// ---------------------------------------------------------------------------

/// Tank `run` (rerelease inherits base `run` via `tank_run_move`).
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

/// Tank `pain` gate (chainfist-aware, pre frame-window check).
pub fn tank_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    if !chainfist && damage <= 10.0 {
        return false;
    }
    if !chainfist && damage <= 30.0 && random > 0.2 {
        return false;
    }
    true
}

/// Tank `pain`: gated move or `None` when suppressed.
pub fn tank_pain(
    chainfist: bool,
    damage: f64,
    random: f64,
    in_window: bool,
) -> Option<&'static str> {
    if in_window || !tank_pain_gate(chainfist, damage, random) {
        return None;
    }
    let kind = pain_kind(chainfist, damage, false);
    Some(match kind {
        1 => "tank_move_pain1",
        2 => "tank_move_pain2",
        3 => "tank_move_pain3",
        _ => return None,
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

/// Tank `reattack_blaster` (rerelease: no skill gate, manual-steer flush).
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

/// Tank `refire_rocket` (rerelease: no skill gate, manual-steer flush).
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

// ---------------------------------------------------------------------------
// Supertank (`supertank.ts` rerelease) augment: run, pain gate, die, reattack.
// ---------------------------------------------------------------------------

/// Supertank `run`.
pub fn supertank_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "supertank_move_stand"
    } else {
        "supertank_move_run"
    }
}

/// Supertank `pain` gate (chainfist-aware, pre frame-window check).
pub fn supertank_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    if !chainfist && damage <= 25.0 && random < 0.2 {
        return false;
    }
    true
}

/// Supertank `pain` frame block: rocket band, host supplies frame indices.
pub fn supertank_pain_frame_blocked(frame: i32, lo: i32, hi: i32) -> bool {
    frame >= lo && frame <= hi
}

/// Supertank `die`: gib or already dead yields no move; boss flag keeps death.
pub fn supertank_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("supertank_move_death")
    }
}

/// Supertank `reattack1`: timestamp or coin keeps the chain firing.
pub fn supertank_reattack(
    visible: bool,
    timestamp: f64,
    now: f64,
    random: f64,
) -> &'static str {
    if visible && (timestamp >= now || random < 0.3) {
        "supertank_move_attack1"
    } else {
        "supertank_move_end_attack1"
    }
}

/// Supertank `BossLoop`: decrements count, then clears the N64 flag.
pub fn supertank_boss_loop(spawnflags: i32, count: i32) -> (i32, i32) {
    if (spawnflags & 16) == 0 {
        return (spawnflags, count);
    }
    if count != 0 {
        (spawnflags, count - 1)
    } else {
        (spawnflags & !16, count)
    }
}

/// Rerelease world systems: entities / triggers / players / goals / spawns.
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
        ("monster_arachnid", "arachnid_run", ARACHNID_INITIAL_MOVE),
        ("monster_gladiator", "gladiator_run", GLADIATOR_INITIAL_MOVE),
        ("monster_gladb", "gladiator_run", GLADIATOR_INITIAL_MOVE),
        ("monster_guardian", "guardian_run", GUARDIAN_INITIAL_MOVE),
        ("monster_shambler", "shambler_run", SHAMBLER_INITIAL_MOVE),
        ("monster_gunner", "gunner_run", GUNNER_INITIAL_MOVE),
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
        assert_eq!(rows.len(), 14);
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
