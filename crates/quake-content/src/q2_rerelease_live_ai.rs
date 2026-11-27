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
//! The missionpack legs below (`missionpack_medic_*`,
//! `missionpack_fixbot_*`, `missionpack_turret_*`) port
//! `src/content/q2/missionpacks/monsters/{medic,fixbot,turret}.ts` as
//! thin dispatch over the single-sourced kernels in
//! [`crate::q2_missionpack_support`], [`crate::q2_missionpack_live_ai`]
//! and [`crate::q2_monster_ai`] so the three TS files have one live
//! entry point shared by the rerelease and missionpack drivers.
//!
//! HOST REMAINDER (documented, not faked): world trace, `game.create` /
//! `game.move` / `game.schedule` / `game.show`, weapons `fire*` calls,
//! `findRereleaseSpawnPoint` / `findRogueSpawnPoint` search, sound emission,
//! `game.host.emit` effects/beams, combat damage and inventory writes stay
//! host-bound. Every function below is a pure decision/spec kernel the host
//! calls; it never invents a trace result or a spawned entity.

/// Missionpack live layer (`q2_missionpack_live_ai`): medic / fixbot /
/// turret dispatch kernels single-sourced there; the `missionpack_*`
/// legs below delegate to it (plus `q2_missionpack_support`) so the
/// rerelease driver reuses the same decision rules instead of
/// duplicating them.
use crate::q2_missionpack_live_ai as mp_live;
use crate::q2_monster_ai::berserk_pain1;
use crate::q2_rerelease_berserk::{
    high_gravity, pain_choice, slam_amount, slam_damage, BERSERK_INITIAL_MOVE, MELEE_RANGE,
    RUN_ATTACK_RANGE, SLAM_DAMAGE, SLAM_RADIUS, STRIKE_CHANCE, STRIKE_RANGE,
};
use crate::q2_rerelease_campaign::{
    coop_lives as campaign_coop_lives, destination_map, help_slot, HELP_SLOT_PRIMARY,
};
use crate::q2_rerelease_entities::{
    autosave_due, cross_unit_fires, health_empty, health_fraction, rerelease_entity_spawn,
    world_text_color, RERELEASE_ENTITY_CLASSNAMES,
};
use crate::q2_rerelease_guncmdr::{CHAIN_RANGE, GUNCMDR_INITIAL_MOVE, KICK_RANGE};
use crate::q2_rerelease_gunner::{
    guardian_pain_ok, guardian_reacts as rr_guardian_reacts, gunner_pain as rr_gunner_pain,
    gunner_reacts as rr_gunner_reacts, shambler_cast_damage as rr_shambler_cast_damage,
    shambler_cast_offset as rr_shambler_cast_offset,
    shambler_claw_charge as rr_shambler_claw_charge,
    shambler_claw_damage as rr_shambler_claw_damage, shambler_claw_kick as rr_shambler_claw_kick,
    shambler_claw_offset as rr_shambler_claw_offset, shambler_maybe_idle as rr_shambler_maybe_idle,
    shambler_pain_ok, shambler_reacts as rr_shambler_reacts,
    shambler_swing_followup as rr_shambler_swing_followup, GUARDIAN_INITIAL_MOVE,
    GUNNER_INITIAL_MOVE, SHAMBLER_INITIAL_MOVE,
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
    blind_chance, pain_kind, BLIND_FRACTION, CHAIN_CLOSE, MG_SWEEP, STAND_SCALE,
};
use crate::q2_rerelease_triggers::{
    hurt_gated, killbox_deadly, killbox_exact, push_velocity, soundfx, TRIGGER_CLASSNAMES,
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
/// TS sets `medic_move_callReinforcements` when `blocked` is set, then
/// immediately overwrites it with the medic/commander branch below (both
/// branches `return context.setMove(...)`), so `blocked` does not change
/// the returned move — the host only clears the flag. The kernel mirrors
/// TS exactly and ignores `blocked` for move selection; `missionpack_medic_attack`
/// carries the same rule for the missionpack leg.
pub fn rerelease_medic_attack(
    medic: bool,
    commander: bool,
    melee: bool,
    slots: i32,
    random: f64,
    blocked: bool,
    attack_state: &str,
) -> &'static str {
    let _ = blocked;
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
/// TS `medic.ts` `initialize`: skill 0 -> 3, skill 1 -> 4, else 6.
pub fn rerelease_medic_slots(skill: i32) -> i32 {
    if skill == 0 {
        3
    } else if skill == 1 {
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
    v.clamp(0.001, 16.0)
}

// ---------------------------------------------------------------------------
// Missionpack legs (`medic.ts`, `fixbot.ts`, `turret.ts`).
// Thin dispatch over the single-sourced kernels: pure decision rules
// delegate to `crate::q2_missionpack_support` (leaf branches) and
// `crate::q2_missionpack_live_ai` (attack/pain/summon/rocket dispatch).
// Host remainder (documented, not faked): `nearby`/`visible` scans,
// world trace, `game.create`/`game.move`/`game.schedule`, weapons
// `fire*` calls, `findRogueSpawnPoint` search, `monsters.respawn`,
// sound/`emit` beams, and combat writes stay host-bound.
// ---------------------------------------------------------------------------

/// Missionpack medic named callbacks (TS `medic.ts` `callbacks`).
pub const MISSIONPACK_MEDIC_THINK: &[&str] = mp_live::MEDIC_THINK;
/// Missionpack fixbot named callbacks (TS `fixbot.ts` `callbacks`).
pub const MISSIONPACK_FIXBOT_THINK: &[&str] = mp_live::FIXBOT_THINK;
/// Missionpack turret named callbacks (TS `turret.ts` `callbacks`).
pub const MISSIONPACK_TURRET_THINK: &[&str] = mp_live::TURRET_THINK;
/// Missionpack turret use callbacks (TS `turret.ts` `sourceCallbacks.use`).
pub const MISSIONPACK_TURRET_USE: &[&str] = mp_live::TURRET_USE;
/// Missionpack medic reinforcement classnames (TS `reinforcements` order).
pub const MISSIONPACK_MEDIC_REINFORCEMENTS: &[&str] = mp_live::MEDIC_REINFORCEMENTS;

// --- Medic (`medic.ts`) ---

/// Missionpack medic `attack` (TS `attack`): commander cable/blaster
/// routing. `blocked` is cleared host-side; TS overwrites the first
/// `setMove` with the branch below, so it does not change the move
/// (mirrors [`rerelease_medic_attack`]). Note: `mp_live::medic_attack_move`
/// early-returns on `blocked` and diverges here; this leg follows TS.
pub fn missionpack_medic_attack(
    medic: bool,
    commander: bool,
    melee: bool,
    slots: i32,
    random: f64,
    blocked: bool,
    attack_state: &str,
) -> &'static str {
    rerelease_medic_attack(
        medic,
        commander,
        melee,
        slots,
        random,
        blocked,
        attack_state,
    )
}

/// Medic commander gate (TS `monsterMass > 400`).
pub fn missionpack_medic_commander(mass: f64) -> bool {
    mp_live::is_medic_commander(mass)
}

/// Medic command slots by skill (3/4/6; TS `initialize`).
pub fn missionpack_medic_slots(skill: i32) -> i32 {
    mp_live::medic_slots(skill)
}

/// Medic reinforcement bounds: index 6 is the gladiator box, else
/// humanoid (TS `reinforcementBounds`).
pub fn missionpack_medic_reinforcement_bounds(index: usize) -> ([f64; 3], [f64; 3]) {
    mp_live::medic_reinforcement_bounds(index)
}

/// Medic reinforcement classname for an index (TS `reinforcements[index]`).
pub fn missionpack_medic_reinforcement(index: usize) -> Option<&'static str> {
    MISSIONPACK_MEDIC_REINFORCEMENTS.get(index).copied()
}

/// Medic `run` move (TS `run`): stand-ground vs run.
pub fn missionpack_medic_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "medic_move_stand"
    } else {
        "medic_move_run"
    }
}

/// Medic idle/search acquire gate (TS `idle`/`search`): acquire when no
/// old enemy is held. Sound (`medidle`/`medsrch`) stays host-bound.
pub fn missionpack_medic_acquire(old_enemy: bool) -> bool {
    !old_enemy
}

/// Medic `attacking` (TS `attacking`): the four attack moves.
pub fn missionpack_medic_attacking(current_move: &str) -> bool {
    crate::q2_missionpack_support::medic_attacking(current_move)
}

/// Medic duck gate (TS `duck`): medics never duck; an attacking medic
/// cancels (`ducked = false`). The caller stamps `duckWait` with
/// [`missionpack_medic_duck_wait`] and sets `nextFrame = duck1`.
pub fn missionpack_medic_should_duck(medic: bool, attacking: bool) -> bool {
    crate::q2_missionpack_support::medic_should_duck(medic, attacking)
}

/// Medic duck wait stamp (TS `duck`): `now + eta + (skill == 0 ? 1 :
/// 0.1 * (3 - skill))`.
pub fn missionpack_medic_duck_wait(now: f64, eta: f64, skill: i32) -> f64 {
    crate::q2_missionpack_support::medic_duck_wait(now, eta, skill)
}

/// Medic duck frame (`duck1`, 131) and duck move.
pub const MISSIONPACK_MEDIC_DUCK_FRAME: i32 = crate::q2_missionpack_support::MEDIC_DUCK1_FRAME;

/// Medic sidestep outcome (TS `sidestep`): attacking above skill 0
/// cancels the dodge; otherwise run unless already running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionpackMedicSidestep {
    Cancel,
    Run,
    Stay,
}

/// Medic sidestep mapping over the support kernel.
pub fn missionpack_medic_sidestep(
    attacking: bool,
    skill: i32,
    current_move: &str,
) -> MissionpackMedicSidestep {
    match crate::q2_missionpack_support::medic_sidestep(attacking, skill, current_move) {
        crate::q2_missionpack_support::MedicSidestep::Cancel => MissionpackMedicSidestep::Cancel,
        crate::q2_missionpack_support::MedicSidestep::Run => MissionpackMedicSidestep::Run,
        crate::q2_missionpack_support::MedicSidestep::Stay => MissionpackMedicSidestep::Stay,
    }
}

/// Medic sound branch (TS `medicSound`): base mass uses `medic/`, any
/// other mass the `medic_commander/` set. The host emits.
pub fn missionpack_medic_sound_commander(mass: f64) -> bool {
    crate::q2_missionpack_support::medic_sound_commander(mass)
}

/// Medic blocked-shot chance (TS `blocked`: `0.25 + 0.05 * skill`).
pub fn missionpack_medic_blocked(skill: i32) -> f64 {
    crate::q2_missionpack_support::medic_blocked(skill)
}

/// Medic pain move (TS `pain`): commander bands at 35 with the scaling
/// chance, else a coin flip. The 3s window and `ducked` reset stay
/// host-bound; the commander pain also clears manual steering there.
pub fn missionpack_medic_pain(commander: bool, damage: f64, random: f64) -> &'static str {
    mp_live::medic_pain_move(commander, damage, random)
}

/// Medic blaster effects by frame (TS `medic_fire_blaster`: 8 on
/// attack9/12, 64 on attack19/22/25/28, else 0).
pub fn missionpack_medic_effects(frame: i32) -> i32 {
    mp_live::medic_effects(frame)
}

/// Medic blaster damage (TS `medic_fire_blaster`): 3 vs the tesla
/// variant, else 2. The host resolves the edition classname.
pub fn missionpack_medic_blaster_damage(enemy_is_tesla: bool) -> f64 {
    crate::q2_missionpack_support::medic_blaster_damage(enemy_is_tesla)
}

/// Medic blaster flash id: commander 146, else 60 (TS `monsterFlash`).
pub fn missionpack_medic_flash(commander: bool) -> i32 {
    if commander {
        146
    } else {
        60
    }
}

/// Medic `cable_attack` beam start forward offset (8).
pub const MISSIONPACK_MEDIC_CABLE_FORWARD: f64 = crate::q2_missionpack_support::MEDIC_CABLE_FORWARD;

/// Medic cable source offset for the current frame (attack42 based,
/// [`crate::q2_missionpack_support::medic_cable_offset`]).
pub fn missionpack_medic_cable_offset(frame: i32) -> Option<[f64; 3]> {
    crate::q2_missionpack_support::medic_cable_offset(frame)
}

/// Medic cable frame action (TS `cable`: attack43 resurrect, attack44
/// sound, attack50 revive). The flag reset, clear trace, `respawn`,
/// and beam emit stay host-bound.
pub fn missionpack_medic_cable_frame(frame: i32) -> crate::q2_missionpack_support::MedicCableFrame {
    crate::q2_missionpack_support::medic_cable_frame(frame)
}

/// Medic cable trace-failure branch (TS `cable`): world hits retry via
/// `medicTries`, other blocks abort. The host increments/prints.
pub fn missionpack_medic_cable_tries(
    medic_tries: i32,
) -> crate::q2_missionpack_support::MedicCableTries {
    crate::q2_missionpack_support::medic_cable_tries(medic_tries)
}

/// Medic cable too-close abort (TS `cable`: start distance < 32 aborts
/// with a gib).
pub fn missionpack_medic_cable_close(distance: f64) -> bool {
    crate::q2_missionpack_support::medic_cable_close(distance)
}

/// Medic cable beam end height (TS `cable`): `origin.z + (min.z +
/// max.z) / 2`.
pub fn missionpack_medic_cable_beam_end_z(
    origin_z: f64,
    bounds_min_z: f64,
    bounds_max_z: f64,
) -> f64 {
    crate::q2_missionpack_support::medic_cable_beam_end_z(origin_z, bounds_min_z, bounds_max_z)
}

/// Medic `findDead` scan radius (TS `findDead`: 400 stand-ground, else
/// 1024). Corpse eligibility and the `now + 10` stamp stay host-bound.
pub fn missionpack_medic_find_dead_radius(stand_ground: bool) -> f64 {
    crate::q2_missionpack_support::medic_find_dead_radius(stand_ground)
}

/// Medic `findDead` pick (highest `maxHealth` beyond 32, first on ties).
pub fn missionpack_medic_find_dead_pick(distances: &[f64], max_healths: &[f64]) -> Option<usize> {
    crate::q2_missionpack_support::medic_find_dead_pick(distances, max_healths)
}

/// Medic `findDead` stamp offset (TS sets `timestamp = now + 10`).
pub const MISSIONPACK_MEDIC_FIND_DEAD_STAMP: f64 =
    crate::q2_missionpack_support::MEDIC_FIND_DEAD_STAMP;

/// Medic `abort` patient mark slot (`badMedic1`/`badMedic2`).
pub fn missionpack_medic_abort_mark_slot(previous_is_medic_claimant: bool) -> u8 {
    crate::q2_missionpack_support::medic_abort_mark_slot(previous_is_medic_claimant)
}

/// Medic `abort` gib damage (`500` vs `-threshold`).
pub fn missionpack_medic_abort_gib_damage(threshold: f64) -> f64 {
    crate::q2_missionpack_support::medic_abort_gib_damage(threshold)
}

/// Medic `checkAttack` medic branch (TS `checkAttack`): dead enemy or
/// expired timestamp aborts, inside 410 attacks, else straight.
pub fn missionpack_medic_check_attack_medic(
    enemy_alive: bool,
    timestamp_expired: bool,
    distance: f64,
) -> crate::q2_missionpack_support::MedicCheckAttack {
    crate::q2_missionpack_support::medic_check_attack_medic(
        enemy_alive,
        timestamp_expired,
        distance,
    )
}

/// Medic `checkAttack` range (TS medic branch, 410).
pub const MISSIONPACK_MEDIC_CHECK_RANGE: f64 =
    crate::q2_missionpack_support::MEDIC_CHECK_ATTACK_RANGE;

/// Medic `checkAttack` non-medic branch (TS `checkAttack`): invisible
/// player with slots > 2 goes blind; the blocked roll marks and attacks;
/// stand-ground above skill 0 attacks; else `defaultCheckAttack`.
/// The host performs the fallthrough.
pub fn missionpack_medic_check_attack_nonmedic(
    enemy_is_player: bool,
    visible: bool,
    slots: i32,
    random: f64,
    distance: f64,
    skill: i32,
    stand_ground: bool,
) -> crate::q2_missionpack_support::MedicCheckAttackNonMedic {
    crate::q2_missionpack_support::medic_check_attack_nonmedic(
        enemy_is_player,
        visible,
        slots,
        random,
        distance,
        skill,
        stand_ground,
    )
}

/// Medic summon strength (TS `medic_determine_spawn`: skill plus lucky
/// bands, clamped at 0).
pub fn missionpack_medic_summon_strength(skill: i32, lucky: f64) -> i32 {
    mp_live::medic_summon_strength(skill, lucky)
}

/// Medic reinforcement count for a strength (TS `eachSpawn`:
/// `strength == 0 ? 1 : strength - 1 + (strength % 2)`).
pub fn missionpack_medic_reinforcement_count(strength: i32) -> i32 {
    mp_live::medic_reinforcement_count(strength)
}

/// Medic spawn index for iteration `i` (TS `eachSpawn`:
/// `strength - i - (i % 2)`).
pub fn missionpack_medic_spawn_index(strength: i32, i: i32) -> i32 {
    crate::q2_missionpack_support::medic_spawn_index(strength, i)
}

/// Medic spawn-grow flag (TS `medic_spawngrows`: `index > 3`).
pub fn missionpack_medic_spawn_grow(index: i32) -> bool {
    crate::q2_missionpack_support::medic_spawn_grow(index)
}

/// Medic spawngrows manual-steering hold (TS `medic_spawngrows`: hold
/// while yaw is more than 0.1 from `ideal_yaw`).
pub fn missionpack_medic_spawngrows_hold(yaw: f64, ideal_yaw: f64) -> bool {
    crate::q2_missionpack_support::medic_spawngrows_hold(yaw, ideal_yaw)
}

/// Medic behind-spawn ideal yaw (TS `medic_determine_spawn`:
/// `angleModScaled(yaw) + 180`, wrapped down by 360 when above 360).
pub fn missionpack_medic_behind_yaw(yaw: f64) -> f64 {
    crate::q2_missionpack_support::medic_behind_ideal_yaw(yaw)
}

/// Spawn ceremony frames (TS `medic_start_spawn` -> attack48,
/// `cleanup` -> attack52, determine/spawngrows failure -> attack53).
pub const MISSIONPACK_MEDIC_ATTACK48: i32 = crate::q2_missionpack_support::MEDIC_ATTACK48_FRAME;
pub const MISSIONPACK_MEDIC_ATTACK52: i32 = crate::q2_missionpack_support::MEDIC_ATTACK52_FRAME;
pub const MISSIONPACK_MEDIC_ATTACK53: i32 = crate::q2_missionpack_support::MEDIC_ATTACK53_FRAME;

/// Medic determine-spawn failure frame (`attack53` when both spawn
/// checks fail; `None` on success).
pub fn missionpack_medic_determine_spawn_frame(spawn_ok: bool) -> Option<i32> {
    crate::q2_missionpack_support::medic_determine_spawn_frame(spawn_ok)
}

/// Medic coop target pick (TS `pickRogueCoopTarget` over the
/// host-filtered visible-player list).
pub fn missionpack_medic_coop_pick(player_count: usize, random: f64) -> Option<usize> {
    crate::q2_missionpack_support::pick_rogue_coop(player_count, random)
}

/// Medic finish-spawn coop enemy (TS `medic_finish_spawn`: repick when
/// the first pick equals the parent's enemy; fall back to it on empty).
pub fn missionpack_medic_coop_enemy(
    first: Option<u32>,
    second: Option<u32>,
    parent_enemy: Option<u32>,
) -> Option<u32> {
    crate::q2_missionpack_support::medic_coop_enemy(first, second, parent_enemy)
}

/// Medic `continue` gate (TS `medic_continue`: visible and coin lands
/// keeps hyper-blaster; the fire itself stays host-bound).
pub fn missionpack_medic_continue(visible: bool, random: f64) -> bool {
    visible && random <= 0.95
}

/// Medic `die` move (TS `die`: `medic_move_death`; the sound pattern
/// `medic/meddeth1.wav` vs `medic_commander/meddeth.wav` and the death
/// orchestration stay host-bound).
pub const MISSIONPACK_MEDIC_DIE_MOVE: &str = "medic_move_death";

// --- Fixbot (`fixbot.ts`) ---

/// Fixbot bounds and scan/weld ranges (TS species + `FIXBOT_WELD`).
pub const MISSIONPACK_FIXBOT_BOUNDS: ([f64; 3], [f64; 3]) = mp_live::FIXBOT_BOUNDS;
pub const MISSIONPACK_FIXBOT_SCAN: f64 = mp_live::FIXBOT_SCAN;
pub const MISSIONPACK_FIXBOT_WELD: f64 = mp_live::FIXBOT_WELD;

/// Fixbot `run` move (TS `run`): stand-ground vs run.
pub fn missionpack_fixbot_run(stand_ground: bool) -> &'static str {
    crate::q2_missionpack_support::fixbot_run_move(stand_ground)
}

/// Fixbot `attack` (TS `attack`): medic laserattack in range and
/// visible, else attack2. Returns `None` when the medic stays (TS
/// `return undefined`: invisible goal or beyond 128 — no move change).
/// Note: `mp_live::fixbot_attack` collapses the stay into attack2 and
/// diverges here; this leg follows TS.
pub fn missionpack_fixbot_attack(
    medic: bool,
    visible: bool,
    distance: f64,
) -> Option<&'static str> {
    if medic {
        if visible && distance <= 128.0 {
            Some("fixbot_move_laserattack")
        } else {
            None
        }
    } else {
        Some("fixbot_move_attack2")
    }
}

/// Fixbot `walk` move (TS `walk`): weld-start under 32 of
/// `object_repair`, else walk.
pub fn missionpack_fixbot_walk(goal_is_repair: bool, distance: f64) -> &'static str {
    mp_live::fixbot_walk_move(goal_is_repair, distance)
}

/// Fixbot pain move (TS `pain`: <=10 pain3, <=25 painb, else paina;
/// the 3s window and sound stay host-bound).
pub fn missionpack_fixbot_pain(damage: f64) -> &'static str {
    mp_live::fixbot_pain_move(damage)
}

/// Fixbot search pick over host-filtered candidates (highest
/// `maxHealth`, first on ties; `None` when empty).
pub fn missionpack_fixbot_search_pick(max_healths: &[f64]) -> Option<usize> {
    crate::q2_missionpack_support::fixbot_search_pick(max_healths)
}

/// Fixbot laser branch (TS `fixbot_fire_laser`): stand / resurrecting /
/// finalize over health vs `gibHealth` and `mass / 10`. The dabeam
/// effect, upward trace, `respawn`, and flag resets stay host-bound.
pub fn missionpack_fixbot_laser(
    health: f64,
    gib_health: f64,
    mass: f64,
) -> crate::q2_missionpack_support::FixbotLaser {
    crate::q2_missionpack_support::fixbot_laser(health, gib_health, mass)
}

/// Fixbot vertical-goal move after trace (landing vs takeoff).
pub fn missionpack_fixbot_vertical_move(landing: bool) -> &'static str {
    crate::q2_missionpack_support::fixbot_vertical_move(landing)
}

/// Fixbot vertical trace length (8096 landing, 128 takeoff).
pub fn missionpack_fixbot_vertical_drop(landing: bool) -> f64 {
    crate::q2_missionpack_support::fixbot_vertical_drop(landing)
}

/// Fixbot `change_to_roam` outcome when `search` finds no patient.
pub fn missionpack_fixbot_change_to_roam(
    spawnflags: i32,
    search_found: bool,
) -> crate::q2_missionpack_support::FixbotRoam {
    crate::q2_missionpack_support::fixbot_change_to_roam(spawnflags, search_found)
}

/// Fixbot `fly_vertical2` leave gate (goal distance < 32 drops the goal).
pub fn missionpack_fixbot_fly_leave(distance: f64) -> bool {
    crate::q2_missionpack_support::fixbot_fly_vertical2_leave(distance)
}

/// Fixbot roam yaw offset for ray `index` (12 rays, `+i*30` / `-(i-6)*30`).
pub fn missionpack_fixbot_roam_yaw(index: usize) -> f64 {
    crate::q2_missionpack_support::fixbot_roam_yaw_offset(index)
}

/// Fixbot `fly_vertical` shotgun spread (`500 + frame - takeoff_01`).
pub fn missionpack_fixbot_shotgun_spread(frame: i32) -> f64 {
    crate::q2_missionpack_support::fixbot_shotgun_spread(frame)
}

/// Fixbot `fly_vertical` landing-frame leave (landing_58 / takeoff_16).
pub fn missionpack_fixbot_landing_frame(frame: i32) -> bool {
    crate::q2_missionpack_support::fixbot_landing_frame_hit(frame)
}

/// Fixbot `ai_facing`: in front of the goal moves forward, else the
/// host turns (`turn()`), which is `None` here.
pub fn missionpack_fixbot_ai_facing(in_front: bool) -> Option<&'static str> {
    crate::q2_missionpack_support::fixbot_ai_facing(in_front)
}

/// Fixbot `use_scanner` fresh-scan candidacy (radius applied host-side):
/// repair objects at 100+ health that are visible.
pub fn missionpack_fixbot_scanner_candidate(health: f64, is_repair: bool, visible: bool) -> bool {
    crate::q2_missionpack_support::fixbot_scanner_candidate(health, is_repair, visible)
}

/// Fixbot `use_scanner` goal follow-up when the goal is already set.
pub fn missionpack_fixbot_scanner_goal(
    goal_is_repair: Option<bool>,
    distance: f64,
    moved: f64,
) -> crate::q2_missionpack_support::FixbotScannerMove {
    crate::q2_missionpack_support::fixbot_scanner_goal_move(goal_is_repair, distance, moved)
}

/// Fixbot `weldstate` branch: start -> weld; middle -> heal or weld-end
/// below zero health; else clear goal and stand. The heal write
/// (`setHealth`) and owner release stay host-bound.
pub fn missionpack_fixbot_weldstate(
    frame: i32,
    patient_health: f64,
) -> crate::q2_missionpack_support::FixbotWeldstate {
    crate::q2_missionpack_support::fixbot_weldstate(frame, patient_health)
}

/// Fixbot welder spark color (`0xe0 + floor(random * 8)`).
pub fn missionpack_fixbot_welder_color(random: f64) -> i32 {
    crate::q2_missionpack_support::fixbot_welder_color(random)
}

/// Fixbot welder sound (`None` off the `> 0.8` gate; thirds pick 1/2/3).
pub fn missionpack_fixbot_welder_sound(random: f64, r: f64) -> Option<&'static str> {
    crate::q2_missionpack_support::fixbot_welder_sound(random, r)
}

/// Fixbot blaster/laser shot constants (TS `fixbot_fire_blaster`:
/// blaster 15 at 1000 with 8 effects, offset 58; laser lift 48 and
/// gib write -1000).
pub const MISSIONPACK_FIXBOT_BLASTER_DAMAGE: f64 =
    crate::q2_missionpack_support::FIXBOT_BLASTER_DAMAGE;
pub const MISSIONPACK_FIXBOT_BLASTER_SPEED: f64 =
    crate::q2_missionpack_support::FIXBOT_BLASTER_SPEED;
pub const MISSIONPACK_FIXBOT_BLASTER_EFFECTS: i32 =
    crate::q2_missionpack_support::FIXBOT_BLASTER_EFFECTS;
pub const MISSIONPACK_FIXBOT_LASER_LIFT: f64 = crate::q2_missionpack_support::FIXBOT_LASER_LIFT;
pub const MISSIONPACK_FIXBOT_LASER_GIB: f64 = crate::q2_missionpack_support::FIXBOT_LASER_GIB;

/// Fixbot greeting stance: search radius (1024) and weld gate (< 32).
pub fn missionpack_fixbot_search_radius() -> f64 {
    mp_live::fixbot_search_radius()
}
pub fn missionpack_fixbot_in_weld(distance: f64) -> bool {
    mp_live::fixbot_in_weld(distance)
}

// --- Turret (`turret.ts`) ---

/// Turret yaw speed and bounds (stationary locomotion).
pub const MISSIONPACK_TURRET_YAW: f64 = mp_live::TURRET_YAW;
pub const MISSIONPACK_TURRET_BOUNDS: ([f64; 3], [f64; 3]) = mp_live::TURRET_BOUNDS;

/// Turret `run`/`walk` frame gate: below `run01` (8) the gun readies;
/// `run` then runs, `walk` seeks (TS `run`/`walk`).
pub fn missionpack_turret_run(frame: i32) -> &'static str {
    if frame < crate::q2_missionpack_support::TURRET_RUN01_FRAME {
        "turret_move_ready_gun"
    } else {
        "turret_move_run"
    }
}
pub fn missionpack_turret_walk(frame: i32) -> &'static str {
    crate::q2_missionpack_support::turret_walk_move(frame)
}

/// Turret `attack` frame gate (at/after `run01` may fire) and move
/// (TS `attack`: non-blind fires; blind fires on the host chance gate).
pub fn missionpack_turret_attack_can_fire(frame: i32) -> bool {
    crate::q2_missionpack_support::turret_attack_can_fire(frame)
}
pub fn missionpack_turret_attack_move(blind: bool, blind_fires: bool) -> Option<&'static str> {
    crate::q2_missionpack_support::turret_attack_move(blind, blind_fires)
}

/// Turret blind-fire delay advance (`delay + 3.4 + random * 4`).
pub fn missionpack_turret_blind_delay_next(delay: f64, random: f64) -> f64 {
    crate::q2_missionpack_support::turret_blind_delay_next(delay, random)
}

/// Turret blind-fire chance tiers (TS `attack` blind: < 1 -> 1,
/// < 7.5 -> 0.4, else 0.1; `None` target or `choice > chance` stays).
pub fn missionpack_turret_blind_chance(delay: f64) -> f64 {
    mp_live::turret_blind_chance(delay)
}

/// Turret `startMode` (TS: manual when spawnflag 128 is set).
pub fn missionpack_turret_start_mode(spawnflags: i32) -> &'static str {
    crate::q2_missionpack_support::turret_start_mode(spawnflags)
}

/// Turret `initialize` spawnflag normalization (no weapon bit sets
/// blaster; push bit 64 becomes blaster).
pub fn missionpack_turret_normalize_flags(spawnflags: i32) -> i32 {
    crate::q2_missionpack_support::turret_normalize_spawnflags(spawnflags)
}

/// Turret `afterSpawn` skin (bit 16 -> 1, else bit 32 -> 2, else the
/// host sets bit 8 instead).
pub fn missionpack_turret_skin(spawnflags: i32) -> Option<i32> {
    crate::q2_missionpack_support::turret_skin(spawnflags)
}

/// Turret `afterSpawn` wall orientation from body angles (pitch 90 ->
/// -1, 270 -> -2, else truncated yaw).
pub fn missionpack_turret_wall_orientation(angles_x: f64, angles_y: f64) -> i32 {
    crate::q2_missionpack_support::turret_wall_orientation(angles_x, angles_y)
}

/// Turret `afterSpawn` wall bounds per orientation (`None` builds no wall).
pub fn missionpack_turret_wall_bounds(orientation: i32) -> Option<([f64; 3], [f64; 3])> {
    crate::q2_missionpack_support::turret_wall_bounds(orientation)
}

/// Turret `initialize` body shift per orientation (`None` = no shift).
pub fn missionpack_turret_initialize_shift(
    orientation: i32,
) -> Option<([f64; 3], Option<(f64, f64)>)> {
    crate::q2_missionpack_support::turret_initialize_shift(orientation)
}

/// Turret rocket speed (TS `rocketSpeed` + skill table).
pub fn missionpack_turret_rocket_speed(skill_flag: bool, skill: i32, random: f64) -> f64 {
    mp_live::turret_rocket_speed(skill_flag, skill, random)
}

/// Turret aim-lead gate (TS `fire`: within 512 and
/// `random + (3 - skill) * 0.1 < 0.8`; spawnflags 80 suppress the lead).
/// Non-blind fire only; blind fire never leads.
pub fn missionpack_turret_lead(
    spawnflags: i32,
    distance: f64,
    random: f64,
    skill: i32,
    blind: bool,
) -> bool {
    !blind && (spawnflags & 80) == 0 && mp_live::turret_lead_check(distance, random, skill)
}

/// Turret `fire` aim gate (direction dot >= 0.98).
pub fn missionpack_turret_fire_aimed(dot: f64) -> bool {
    crate::q2_missionpack_support::turret_fire_aimed(dot)
}

/// Turret `fire` trace gate (`targetOrWorld`; blind fire skips it).
pub fn missionpack_turret_trace_at_target(
    hit_is_none_or_world: bool,
    hit_is_world_actor: bool,
    hit_is_enemy: bool,
) -> bool {
    crate::q2_missionpack_support::turret_trace_at_target(
        hit_is_none_or_world,
        hit_is_world_actor,
        hit_is_enemy,
    )
}

/// Turret `fire` weapon kind (TS `fire`: blaster 8 outranks bullet 16
/// direct-only, which outranks rocket 32). `None` fires nothing. Note:
/// `mp_live::turret_weapon` defaults to Rocket and drops the blind and
/// proximity gates; this leg follows TS via the support kernel. The
/// rocket `distance * fraction > 72` gate stays host-bound and is
/// supplied as `rocket_clear` to [`missionpack_turret_fire`].
pub fn missionpack_turret_fire_kind(
    spawnflags: i32,
    blind: bool,
) -> Option<crate::q2_missionpack_support::TurretFireKind> {
    crate::q2_missionpack_support::turret_fire_kind(spawnflags, blind)
}

/// Turret `fire` shot parameters for one shot (TS `fire` call args).
pub struct MissionpackTurretFireParams {
    pub kind: crate::q2_missionpack_support::TurretFireKind,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub effects: i32,
    pub flash: i32,
}

/// Compose `TurretFire` / `TurretFireBlind` (TS `fire`): returns `None`
/// when the aim gate fails, the trace is blocked, or no weapon is
/// selected. `rocket_clear` is the host's `trace == null ||
/// distance * fraction > 72` evaluation; `speed` is the host's
/// [`missionpack_turret_rocket_speed`] / skill-table value (blaster
/// blind overrides to 1000 inside the params kernel).
pub fn missionpack_turret_fire(
    spawnflags: i32,
    blind: bool,
    dot: f64,
    trace_at_target: bool,
    rocket_clear: bool,
    speed: f64,
) -> Option<MissionpackTurretFireParams> {
    if !missionpack_turret_fire_aimed(dot) {
        return None;
    }
    if !blind && !trace_at_target {
        return None;
    }
    let kind = missionpack_turret_fire_kind(spawnflags, blind)?;
    if kind == crate::q2_missionpack_support::TurretFireKind::Rocket && !rocket_clear {
        return None;
    }
    let params = crate::q2_missionpack_support::turret_fire_params(kind, speed, blind);
    Some(MissionpackTurretFireParams {
        kind: params.kind,
        damage: params.damage,
        speed: params.speed,
        radius: params.radius,
        radius_damage: params.radius_damage,
        effects: params.effects,
        flash: params.flash,
    })
}

/// Turret `aim` ideal-angle clamp per `turretOrientation` (TS `aim`
/// switch; other orientations leave pitch/yaw unchanged).
pub fn missionpack_turret_aim_clamp(orientation: i32, pitch: f64, yaw: f64) -> (f64, f64) {
    fn clamp(value: f64, low: f64, high: f64) -> f64 {
        value.max(low).min(high)
    }
    let (pitch, yaw) = match orientation {
        -1 => {
            let pitch = if pitch < -90.0 { pitch + 360.0 } else { pitch };
            (pitch.min(-5.0), yaw)
        }
        -2 => {
            let pitch = if pitch > -90.0 { pitch - 360.0 } else { pitch };
            (clamp(pitch, -355.0, -185.0), yaw)
        }
        0 => {
            let pitch = if pitch < -180.0 { pitch + 360.0 } else { pitch };
            let pitch = clamp(pitch, -85.0, 85.0);
            let yaw = if yaw > 180.0 { yaw - 360.0 } else { yaw };
            (pitch, clamp(yaw, -85.0, 85.0))
        }
        90 => {
            let pitch = if pitch < -180.0 { pitch + 360.0 } else { pitch };
            let pitch = clamp(pitch, -85.0, 85.0);
            let yaw = if yaw > 270.0 { yaw - 360.0 } else { yaw };
            (pitch, clamp(yaw, 5.0, 175.0))
        }
        180 => {
            let pitch = if pitch < -180.0 { pitch + 360.0 } else { pitch };
            let pitch = clamp(pitch, -85.0, 85.0);
            (pitch, clamp(yaw, 95.0, 265.0))
        }
        270 => {
            let pitch = if pitch < -180.0 { pitch + 360.0 } else { pitch };
            let pitch = clamp(pitch, -85.0, 85.0);
            let yaw = if yaw < 90.0 { yaw + 360.0 } else { yaw };
            (pitch, clamp(yaw, 185.0, 355.0))
        }
        _ => (pitch, yaw),
    };
    (pitch, yaw)
}

/// Turret `aim` per-frame body step (TS `aim`: clamped ideal moves
/// toward the body by at most `yaw_speed` through `angleModScaled`).
pub fn missionpack_turret_aim_step(
    body_pitch: f64,
    body_yaw: f64,
    ideal_pitch: f64,
    ideal_yaw: f64,
    yaw_speed: f64,
) -> (f64, f64) {
    crate::q2_missionpack_support::turret_angle_step(
        body_pitch,
        body_yaw,
        ideal_pitch,
        ideal_yaw,
        yaw_speed,
    )
}

/// Turret `activate` push direction (TS `activate`: pitch 270 -> up,
/// 90 -> down, yaw cardinals -> axis units, else zero).
pub fn missionpack_turret_activate_forward(angles_x: f64, angles_y: f64) -> [f64; 3] {
    crate::q2_missionpack_support::turret_activate_forward(angles_x, angles_y)
}

/// Turret `checkAttack` base chance by weapon spawnflags (TS
/// `checkAttack`: rocket 0.1, blaster 0.35, else 0.5).
pub fn missionpack_turret_check_chance(spawnflags: i32) -> f64 {
    mp_live::turret_check_chance(spawnflags)
}

/// Turret `checkAttack` cooldown by weapon spawnflags (TS
/// `checkAttack`: rocket `1.8 - 0.2 * skill`, blaster
/// `1.2 - 0.2 * skill`, else `0.8 - 0.1 * skill`).
pub fn missionpack_turret_check_cooldown(spawnflags: i32, skill: i32) -> f64 {
    mp_live::turret_check_cooldown(spawnflags, skill)
}

/// Turret `wake` randomized initial frame (`floor(random * 2)`).
pub fn missionpack_turret_wake_frame(random: f64) -> i32 {
    crate::q2_missionpack_support::turret_wake_frame(random)
}

/// Turret `die` debris launch speeds (four `debris1` chunks).
pub fn missionpack_turret_debris_speeds() -> [f64; 4] {
    crate::q2_missionpack_support::turret_debris_speeds()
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
/// `in_window` is the `guardian.ts` frame block (`atk1_spin`, `atk2_fire`,
/// `kick_in` windows via [`guardian_pain_frame_blocked`]); the
/// `painTime` window (`now + 3`) and `reactsToPain` (chainfist leg via
/// [`guardian_reacts`]) stay host-bound like the director seam.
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

/// Guardian `reactsToPain` (`!ducked && !combatPoint && (skill<3 || chainfist)`).
/// Callers must thread the live `chainfist(context)` result.
pub fn guardian_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    rr_guardian_reacts(ducked, combat_point, skill, chainfist)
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
/// `in_window` is the `shambler.ts` melee frame block (`smash/swing`
/// windows, skill-gated host-side via [`shambler_pain_frame_blocked`]);
/// the `entity.timestamp + 0.001` throttle, `painTime +2` window and
/// `reactsToPain` (chainfist leg via [`shambler_reacts`]) stay
/// host-bound like the director seam.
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

/// Shambler `reactsToPain` (`!ducked && !combatPoint && (skill<3 || chainfist)`).
/// Callers must thread the live `chainfist(context)` result.
pub fn shambler_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    rr_shambler_reacts(ducked, combat_point, skill, chainfist)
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

/// Shambler species definition (TS `shamblerDefinition`; kernels in
/// [`crate::q2_rerelease_gunner`], [`crate::q2_rerelease_variant_defs`]
/// and [`crate::q2_rerelease_species`]). The `shamblerDefinition`
/// descriptor itself lives in [`crate::q2_rerelease_variant_defs`]
/// (`shambler_definition`); these re-export its pure values so live
/// callers never restate them.
pub const SHAMBLER_CLASSNAME: &str = crate::q2_rerelease_gunner::SHAMBLER_CLASSNAME;
/// Shambler kind.
pub const SHAMBLER_KIND: &str = crate::q2_rerelease_gunner::SHAMBLER_KIND;
/// Shambler model.
pub const SHAMBLER_MODEL: &str = crate::q2_rerelease_gunner::SHAMBLER_MODEL;
/// Shambler health (`600`, also the melee smash force).
pub const SHAMBLER_HEALTH: f64 = crate::q2_rerelease_gunner::SHAMBLER_HEALTH;
/// Shambler gib threshold (`-60`).
pub const SHAMBLER_GIB: f64 = crate::q2_rerelease_gunner::SHAMBLER_GIB;
/// Shambler mass (`500`).
pub const SHAMBLER_MASS: f64 = crate::q2_rerelease_gunner::SHAMBLER_MASS;
/// Shambler scale (`1`).
pub const SHAMBLER_SCALE: f64 = crate::q2_rerelease_gunner::SHAMBLER_SCALE;
/// Shambler bounds (`min -32 -32 -24`, `max 32 32 64`).
pub const SHAMBLER_BOUNDS_MIN: [f64; 3] = crate::q2_rerelease_variant_defs::SHAMBLER_BOUNDS_MIN;
/// Shambler bounds max.
pub const SHAMBLER_BOUNDS_MAX: [f64; 3] = crate::q2_rerelease_variant_defs::SHAMBLER_BOUNDS_MAX;
/// Shambler `walk` move (`walk: move("shambler_move_walk")`).
pub fn shambler_walk_move() -> &'static str {
    "shambler_move_walk"
}
/// Shambler `sight` / `idle` sounds (definition slots).
pub const SHAMBLER_SIGHT_SOUND: &str = crate::q2_rerelease_gunner::SHAMBLER_SIGHT_SOUND;
/// Shambler idle sound.
pub const SHAMBLER_IDLE_SOUND: &str = crate::q2_rerelease_gunner::SHAMBLER_IDLE_SOUND;
/// Shambler pain / death sounds (`pain` / `die` slots).
pub const SHAMBLER_PAIN_SOUND: &str = crate::q2_rerelease_gunner::SHAMBLER_PAIN_SOUND;
/// Shambler death sound.
pub const SHAMBLER_DEATH_SOUND: &str = crate::q2_rerelease_gunner::SHAMBLER_DEATH_SOUND;
/// Shambler pain throttle (`entity.timestamp = now + 0.001`).
pub const SHAMBLER_PAIN_STAMP: f64 = crate::q2_rerelease_gunner::SHAMBLER_PAIN_STAMP;
/// Shambler pain window (`painTime = now + 2`).
pub const SHAMBLER_PAIN_WINDOW: f64 = crate::q2_rerelease_gunner::SHAMBLER_PAIN_WINDOW;
/// Shambler pain throttle stamp (TS `entity.timestamp = now + 0.001`).
pub fn shambler_pain_stamp(now: f64) -> f64 {
    now + SHAMBLER_PAIN_STAMP
}
/// Shambler pain window end (TS `painTime = now + 2`).
pub fn shambler_pain_window_until(now: f64) -> f64 {
    now + SHAMBLER_PAIN_WINDOW
}
/// Shambler lightning hand tables (TS `leftHand` / `rightHand`).
pub const SHAMBLER_LEFT_HAND: [[f64; 3]; 5] = crate::q2_rerelease_gunner::SHAMBLER_LEFT_HAND;
/// Shambler right hand table.
pub const SHAMBLER_RIGHT_HAND: [[f64; 3]; 5] = crate::q2_rerelease_gunner::SHAMBLER_RIGHT_HAND;
/// Shambler lightning frame index (`lightningUpdate`: `frame - magic01`).
pub fn shambler_lightning_index(frame: i32, magic01: i32) -> i32 {
    frame - magic01
}
/// Shambler lightning hands for an index (`None` outside 0..5; the host
/// projects them and moves/emits the beam).
pub fn shambler_lightning_hands(index: usize) -> Option<([f64; 3], [f64; 3])> {
    Some((
        SHAMBLER_LEFT_HAND.get(index).copied()?,
        SHAMBLER_RIGHT_HAND.get(index).copied()?,
    ))
}
/// Shambler lightning clear (`frame - magic01 >= 5` ends the beam via
/// `clearBeam`; negative indices are a no-op in TS).
pub fn shambler_lightning_clear(index: i32) -> bool {
    index >= SHAMBLER_LEFT_HAND.len() as i32
}
/// Shambler beam width for `clearBeam` / `freeBolt` hides (`2`).
pub const SHAMBLER_BEAM_WIDTH: f64 = crate::q2_rerelease_gunner::SHAMBLER_BEAM_WIDTH;
/// Shambler bolt lifetime (`0.1`, host `schedule(bolt, 0.1, freeBolt)`).
pub const SHAMBLER_BOLT_LIFETIME: f64 = crate::q2_rerelease_gunner::SHAMBLER_BOLT_LIFETIME;
/// Shambler `shambler_maybe_idle` sound roll (`random > 0.8`).
pub fn shambler_maybe_idle(random: f64) -> bool {
    rr_shambler_maybe_idle(random)
}
/// Shambler cast `fireBullet` spread / kick (`15`, `45`).
pub const SHAMBLER_CAST_SPREAD: f64 = crate::q2_rerelease_gunner::SHAMBLER_CAST_SPREAD;
/// Shambler cast kick.
pub const SHAMBLER_CAST_KICK: f64 = crate::q2_rerelease_gunner::SHAMBLER_CAST_KICK;
/// Shambler cast trace length / mask (`8192`, `0x46004003 | 8 | 16`).
pub const SHAMBLER_CAST_TRACE_LEN: f64 = crate::q2_rerelease_gunner::SHAMBLER_CAST_TRACE_LEN;
/// Shambler cast trace mask.
pub const SHAMBLER_CAST_TRACE_MASK: i32 = crate::q2_rerelease_gunner::SHAMBLER_CAST_TRACE_MASK;
/// Shambler `ShamblerCastLightning` predicted-direction deviation
/// (`spawnflags & 1 != 0 ? 0 : 0.1`). The trace and `fireBullet` stay
/// host-bound.
pub fn shambler_cast_deviation(spawnflags: i32) -> f64 {
    if spawnflags & 1 != 0 {
        0.0
    } else {
        0.1
    }
}
/// Shambler `ShamblerCastLightning` fallback offset scan (`z = 48 - i*4`).
/// `clear_index` is the host's first clear shot over `0..8` (`None` = `48`).
pub fn shambler_cast_offset(clear_index: Option<usize>) -> [f64; 3] {
    rr_shambler_cast_offset(clear_index)
}
/// Shambler `ShamblerCastLightning` bullet damage (`8 + floor(rand * 4)`).
pub fn shambler_cast_damage(random: f64) -> f64 {
    rr_shambler_cast_damage(random)
}
/// Shambler `claw` charge distance (smash `0`, claw `10`). The `runAi`
/// step and `fireHit` stay host-bound.
pub fn shambler_claw_charge(smash: bool) -> f64 {
    rr_shambler_claw_charge(smash)
}
/// Shambler `claw` damage (smash `110 + floor(rand*10)`, claw `70 + ...`).
pub fn shambler_claw_damage(smash: bool, random: f64) -> f64 {
    rr_shambler_claw_damage(smash, random)
}
/// Shambler `claw` kick (smash `120`, claw `80`).
pub fn shambler_claw_kick(smash: bool) -> f64 {
    rr_shambler_claw_kick(smash)
}
/// Shambler `claw` hit offset (`[80, bounds.min.x, -4]`).
pub fn shambler_claw_offset(min_x: f64) -> [f64; 3] {
    rr_shambler_claw_offset(min_x)
}
/// Shambler `sham_swingl9` / `sham_swingr9` follow-up move (opposite hand).
pub fn shambler_swing_followup(from_left: bool) -> &'static str {
    rr_shambler_swing_followup(from_left)
}
/// Shambler `shambler_shrink` bounds max z (`0`).
pub const SHAMBLER_SHRINK_MAX_Z: f64 = crate::q2_rerelease_gunner::SHAMBLER_SHRINK_MAX_Z;
/// Shambler `shambler_dead` corpse bounds (`-16..16`, `z 0`; `corpse`
/// toss stays host-bound).
pub const SHAMBLER_DEAD_BOUNDS: ([f64; 3], [f64; 3]) =
    crate::q2_rerelease_gunner::SHAMBLER_DEAD_BOUNDS;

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
/// Pure damage-banded move; the full `pain` gate (jumping, `painTime`,
/// `reactsToPain` chainfist leg) lives in [`gunner_pain`].
pub fn gunner_pain_move(damage: f64) -> &'static str {
    rr_gunner_pain(damage)
}

/// Rerelease gunner `reactsToPain` (`!ducked && !combatPoint && (skill<3 || chainfist)`).
/// The `chainfist` leg is the `meansOfDeath == 40` cause gate; callers
/// must thread the live `chainfist(context)` result (TS `common.ts`
/// `chainfist`). The director seam has no last-attack cause and passes
/// `false`; executor callers with a cause must forward it.
pub fn gunner_reacts(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    rr_gunner_reacts(ducked, combat_point, skill, chainfist)
}

/// Rerelease gunner `pain`: gated move (TS `gunner.ts` `pain`).
/// `jumping` mirrors `jumping(context)` (`gunner_move_jump`/`jump2`),
/// `in_window` is `now < painTime` (`painTime = now + 3` stamped after the
/// jumping check). The skin stamp (`health < maxHealth/2`), `finishDodge`,
/// pain sound, `manualSteering = false` and `setDuck(false)` stay
/// host-bound; the move selection (`<=10` pain3, `<=25` pain2, else pain1)
/// matches [`gunner_pain_move`].
pub fn gunner_pain(
    chainfist: bool,
    damage: f64,
    jumping: bool,
    in_window: bool,
    ducked: bool,
    combat_point: bool,
    skill: i32,
) -> Option<&'static str> {
    if jumping || in_window {
        return None;
    }
    if !gunner_reacts(ducked, combat_point, skill, chainfist) {
        return None;
    }
    Some(rr_gunner_pain(damage))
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
/// TS adds the `entity.enemy === null` gate (`gunner_fidget`);
// the host supplies `has_enemy` (`enemy !== null`).
pub fn gunner_fidget(stand_ground: bool, has_enemy: bool, random: f64) -> bool {
    !stand_ground && !has_enemy && random <= 0.05
}

/// Rerelease gunner grenade flash id (frame banded).
/// TS `grenade` bands are 53/54/55/56 over `attak105/309`, `108/312`,
/// `111/315` (either band matches), else 56; the `attak301..attak324`
/// band remaps via `256 + 56 - id` (`rereleaseFlash.GUNNER_GRENADE2_1`).
/// The passed `attak105/108/111` keep the legacy signature; the full
/// bands are resolved through the frame map so the `309/312/315` and
/// grenade2 legs match TS exactly.
pub fn gunner_grenade_flash(frame: i32, attak105: i32, attak108: i32, attak111: i32) -> i32 {
    let _ = (attak105, attak108, attak111);
    let base = crate::q2_rerelease_gunner::gunner_grenade_flash(frame);
    use crate::q2_rerelease_frames::GUNNER_FRAME_MAP;
    fn frame_of(map: &[(&str, i32)], name: &str) -> i32 {
        map.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| *v)
            .unwrap_or(i32::MIN)
    }
    if frame >= frame_of(GUNNER_FRAME_MAP, "attak301")
        && frame <= frame_of(GUNNER_FRAME_MAP, "attak324")
    {
        return crate::q2_rerelease_gunner::gunner_grenade2_flash(base);
    }
    base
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
pub fn supertank_reattack(visible: bool, timestamp: f64, now: f64, random: f64) -> &'static str {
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
    _stage: i32,
    _count: i32,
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

/// Missionpack leg classnames (`medic.ts`, `fixbot.ts`, `turret.ts`).
pub const MISSIONPACK_LEG_CLASSNAMES: &[&str] = &[
    "monster_medic",
    "monster_medic_commander",
    "monster_fixbot",
    "monster_turret",
];

/// Whether a classname has a missionpack leg in this module.
pub fn is_missionpack_leg(classname: &str) -> bool {
    MISSIONPACK_LEG_CLASSNAMES.contains(&classname)
}

/// Missionpack leg registration rows: (classname, think seed, initial move).
/// Think seeds mirror TS (`medic_run`, `fixbot_run`, `turret_run`).
pub fn missionpack_leg_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_medic", "medic_run", "medic_move_stand"),
        ("monster_medic_commander", "medic_run", "medic_move_stand"),
        ("monster_fixbot", "fixbot_run", "fixbot_move_stand"),
        ("monster_turret", "turret_run", "turret_move_stand"),
    ]
}

/// Think callbacks for a missionpack leg classname (empty otherwise).
pub fn missionpack_leg_think_callbacks(classname: &str) -> Vec<&'static str> {
    match classname {
        "monster_medic" | "monster_medic_commander" => MISSIONPACK_MEDIC_THINK.to_vec(),
        "monster_fixbot" => MISSIONPACK_FIXBOT_THINK.to_vec(),
        "monster_turret" => MISSIONPACK_TURRET_THINK.to_vec(),
        _ => Vec::new(),
    }
}

/// Register missionpack leg classnames into a foundation.
pub fn register_missionpack_legs<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = missionpack_leg_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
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
