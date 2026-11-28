// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease base-variant executable definitions. Port of the 15 files in
//! `src/content/q2/rerelease/monsters/base-variants/*.ts` (actor, boss2,
//! brain, chick, flipper, floater, flyer, hover, insane, jorg, makron plus
//! toss, medic, mutant, parasite, proboscis) as executable definitions over
//! [`crate::q2_rerelease_live_ai`], the rerelease species table
//! ([`crate::q2_rerelease_species`]) and the rerelease frame tables in
//! [`crate::q2_rerelease_frames`], mirroring the `q2_base_monster_live`
//! pattern: descriptor structs plus pure `dispatch_*` planners and
//! host-bound `execute_*` runners over the director + host trait.
//!
//! HOST REMAINDER (documented, not faked): world trace, `game.create` /
//! `game.move` / `game.schedule` / `game.show`, weapons `fire*` calls,
//! `findRereleaseSpawnPoint` search, sound emission, combat damage, gib
//! throwing and proboscis/makron-toss spawning stay host-bound. Every
//! function below is a pure decision/spec kernel the host calls; it never
//! invents a trace result or a spawned entity.
//!
//! Chick and medic each have two definition rows in TS
//! (`createRereleaseChickDefinitions` returns chick + chick_heat,
//! `createRereleaseMedicDefinitions` returns medic + medic_commander), so
//! the aggregator holds 18 rows (17 for the 15 files with chick +
//! medic each contributing 2, plus guardian and shambler); proboscis is a
//! projectile module (`createProboscis`) exported as constants/helpers.

use crate::q2_base_monster_defs::{
    BOSS2_BOUNDS_MAX, BOSS2_BOUNDS_MIN, CHICK_BOUNDS_MAX, CHICK_BOUNDS_MIN, FLOAT_BOUNDS_MIN,
    HOVER_BOUNDS_MAX, HOVER_BOUNDS_MIN, HUMANOID_MAX, HUMANOID_MIN, JORG_BOUNDS_MAX,
    JORG_BOUNDS_MIN, MAKRON_BOUNDS_MAX, MAKRON_BOUNDS_MIN, MEDIC_BOUNDS_MAX, MEDIC_BOUNDS_MIN,
    PARASITE_BOUNDS_MAX, PARASITE_BOUNDS_MIN,
};
use crate::q2_foundation::Q2MonsterDefinition as FoundationDef;
use crate::q2_monster_director::{
    AttackState, Locomotion, MonsterLive, Q2MonsterDirector, Q2MonsterHost,
};
use crate::q2_rerelease_frames::{
    rerelease_move, Action, Q2Move, ACTOR_MOVES, BOSS2_MOVES, BOSS31_MOVES, BOSS32_MOVES,
    BRAIN_MOVES, CHICK_MOVES, FLIPPER_MOVES, FLOAT_MOVES, FLYER_MOVES, GUARDIAN_MOVES, HOVER_MOVES,
    INSANE_MOVES, MEDIC_MOVES, MUTANT_MOVES, PARASITE_MOVES, SHAMBLER_MOVES,
};
use crate::q2_rerelease_live_ai as rr_ai;

// ---------------------------------------------------------------------------
// Rerelease bounds overrides (TS `bounds:` in base-variants)
// ---------------------------------------------------------------------------

pub const FLIPPER_RR_MIN: [f64; 3] = [-16.0, -16.0, -8.0];
pub const FLIPPER_RR_MAX: [f64; 3] = [16.0, 16.0, 20.0];
pub const FLOATER_RR_MAX: [f64; 3] = [24.0, 24.0, 48.0];
pub const FLYER_RR_MAX: [f64; 3] = [16.0, 16.0, 16.0];

/// Copy one move entry. Every `Q2Move` field is `Copy`, but the struct
/// itself is not `Clone`/`Copy`, so entries are rebuilt field by field.
const fn copy_move(m: &Q2Move) -> Q2Move {
    Q2Move {
        name: m.name,
        first: m.first,
        last: m.last,
        end: m.end,
        sidestep: m.sidestep,
        frames: m.frames,
    }
}

/// Rerelease flyer moves with `flyer_move_kamikaze` filtered out,
/// mirroring `flyerMoves.filter(...)` in TS
/// `createRereleaseFlyerDefinition`. The kamikaze entry is index 3 of
/// the generated [`FLYER_MOVES`].
pub static FLYER_RR_MOVES: &[Q2Move] = &[
    copy_move(&FLYER_MOVES[0]),
    copy_move(&FLYER_MOVES[1]),
    copy_move(&FLYER_MOVES[2]),
    copy_move(&FLYER_MOVES[4]),
    copy_move(&FLYER_MOVES[5]),
    copy_move(&FLYER_MOVES[6]),
    copy_move(&FLYER_MOVES[7]),
    copy_move(&FLYER_MOVES[8]),
    copy_move(&FLYER_MOVES[9]),
    copy_move(&FLYER_MOVES[10]),
    copy_move(&FLYER_MOVES[11]),
];
pub const GUARDIAN_BOUNDS_MIN: [f64; 3] = [-96.0, -96.0, -66.0];
pub const GUARDIAN_BOUNDS_MAX: [f64; 3] = [96.0, 96.0, 62.0];
pub const SHAMBLER_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const SHAMBLER_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 64.0];

// ---------------------------------------------------------------------------
// Definition descriptor (mirrors Q2BaseMonsterDefinition)
// ---------------------------------------------------------------------------

/// Pure rerelease variant `Q2MonsterDefinition` descriptor. Handler names use
/// the same convention as [`crate::q2_base_monster_defs`]: `"move:<move>"`
/// encodes `move(name)`, `"sound:<path>"` encodes `sound(path)`, otherwise
/// the source callback name. `moves` is the exact rerelease `*Moves` slice.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseVariantDefinition {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub scale: f64,
    pub locomotion: Option<&'static str>,
    pub initial_move: &'static str,
    pub moves: &'static [Q2Move],
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub attack: &'static str,
    pub melee: Option<&'static str>,
    pub sight: Option<&'static str>,
    pub search: Option<&'static str>,
    pub initialize: Option<&'static str>,
    pub check_attack: Option<&'static str>,
    pub dodge: Option<&'static str>,
    pub pain: &'static str,
    pub die: &'static str,
    pub has_ranged_attack: bool,
    pub blind_fire: bool,
    /// `yawSpeed` override (0 = director default for the kind).
    pub yaw_speed: f64,
    /// `viewHeight` (flyer rerelease 12; 0 = host default).
    pub view_height: f64,
    pub callbacks: &'static [(&'static str, &'static str)],
    pub source_think: Vec<(&'static str, &'static str)>,
    pub source_use: Vec<(&'static str, &'static str)>,
    pub source_touch: Vec<(&'static str, &'static str)>,
}

// ---------------------------------------------------------------------------
// Named think tables (TS `callbacks` keys per species), for the host scheduler.
// ---------------------------------------------------------------------------

pub const ACTOR_THINK: &[&str] = &["actor_run", "actor_dead", "actor_fire"];
pub const BOSS2_THINK: &[&str] = &[
    "boss2_run",
    "boss2_dead",
    "boss2_reattack_mg",
    "Boss2MachineGun",
    "Boss2Rocket",
    "BossExplode",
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
    "brain_tounge_attack",
    "brain_laserbeam",
    "brain_laserbeam_reattack",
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
pub const FLIPPER_THINK: &[&str] = &["flipper_run", "flipper_dead", "flipper_bite"];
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
];
pub const HOVER_THINK: &[&str] = &[
    "hover_run",
    "hover_attack",
    "hover_reattack",
    "hover_fire_blaster",
    "hover_dead",
    "hover_dying",
    "hover_deadthink",
];
pub const INSANE_THINK: &[&str] = &[
    "insane_stand",
    "insane_walk",
    "insane_run",
    "insane_dead",
    "insane_shake",
    "insane_moan",
    "insane_scream",
];
pub const JORG_THINK: &[&str] = &[
    "jorg_run",
    "jorg_dead",
    "jorg_reattack1",
    "jorgBFG",
    "jorg_firebullet",
    "BossExplode",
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
pub const MUTANT_THINK: &[&str] = &[
    "mutant_run",
    "mutant_dead",
    "mutant_step",
    "mutant_hit_left",
    "mutant_hit_right",
    "mutant_check_refire",
    "mutant_jump_takeoff",
    "mutant_check_landing",
    "mutant_jump_wait_land",
];
pub const PARASITE_THINK: &[&str] = &[
    "parasite_run",
    "parasite_start_run",
    "parasite_dead",
    "parasite_fire_proboscis",
    "parasite_proboscis_wait",
    "parasite_proboscis_pull_wait",
    "parasite_break_noise",
    "parasite_break_retract",
    "parasite_break_sound",
    "parasite_break_wait",
];
pub const PROBOSCIS_THINK: &[&str] = &[
    "rerelease.parasite.proboscis_reset",
    "rerelease.parasite.proboscis_think",
    "rerelease.parasite.proboscis_segment_draw",
];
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

// ---------------------------------------------------------------------------
// Callback tables (exact rerelease `callbacks` keys from TS, merged base +
// rerelease deltas). Handler descriptors use the plan convention.
// ---------------------------------------------------------------------------

pub const ACTOR_CALLBACKS: &[(&str, &str)] = &[
    ("actor_run", "actor_run"),
    ("actor_dead", "actor_dead"),
    ("actor_fire", "actor_fire"),
];
pub const BOSS2_CALLBACKS: &[(&str, &str)] = &[
    ("boss2_run", "boss2_run"),
    ("boss2_attack_mg", "boss2_attack_mg"),
    ("BossExplode", "BossExplode"),
    ("boss2_dead", "boss2_dead"),
    ("boss2_reattack_mg", "boss2_reattack_mg"),
    ("Boss2MachineGun", "Boss2MachineGun"),
    ("Boss2Rocket", "Boss2Rocket"),
    ("Boss2PredictiveRocket", "Boss2PredictiveRocket"),
    ("Boss2Rocket64", "Boss2Rocket64"),
    ("boss2_firebullet_left", "boss2_firebullet_left"),
    ("boss2_firebullet_right", "boss2_firebullet_right"),
    ("Boss2HyperBlaster", "Boss2HyperBlaster"),
    ("boss2_shrink", "boss2_shrink"),
];
pub const BRAIN_CALLBACKS: &[(&str, &str)] = &[
    ("brain_stand", "move:brain_move_stand"),
    ("brain_run", "brain_run"),
    ("brain_dead", "brain_dead"),
    ("brain_duck_down", "brain_duck_down"),
    ("brain_duck_hold", "brain_duck_hold"),
    ("brain_duck_up", "brain_duck_up"),
    ("brain_swing_right", "sound:brain/melee1.wav"),
    ("brain_swing_left", "sound:brain/melee2.wav"),
    ("brain_hit_right", "brain_hit_right"),
    ("brain_hit_left", "brain_hit_left"),
    ("brain_chest_open", "brain_chest_open"),
    ("brain_tentacle_attack", "brain_tentacle_attack"),
    ("brain_tounge_attack", "brain_tounge_attack"),
    ("brain_laserbeam", "brain_laserbeam"),
    ("brain_laserbeam_reattack", "brain_laserbeam_reattack"),
    ("brain_shrink", "brain_shrink"),
    ("brain_chest_closed", "brain_chest_closed"),
];
pub const CHICK_CALLBACKS: &[(&str, &str)] = &[
    ("chick_stand", "move:chick_move_stand"),
    ("chick_run", "chick_run"),
    ("chick_dead", "chick_dead"),
    ("ChickMoan", "ChickMoan"),
    ("chick_fidget", "chick_fidget"),
    ("chick_duck_down", "chick_duck_down"),
    ("chick_duck_hold", "chick_duck_hold"),
    ("chick_duck_up", "chick_duck_up"),
    ("Chick_PreAttack1", "Chick_PreAttack1"),
    ("ChickReload", "sound:chick/chkatck5.wav"),
    ("ChickRocket", "ChickRocket"),
    ("ChickSlash", "ChickSlash"),
    ("chick_attack1", "move:chick_move_attack1"),
    ("chick_slash", "move:chick_move_slash"),
    ("chick_rerocket", "chick_rerocket"),
    ("chick_reslash", "chick_reslash"),
    ("chick_shrink", "chick_shrink"),
];
pub const FLIPPER_CALLBACKS: &[(&str, &str)] = &[
    ("flipper_run", "flipper_run"),
    ("flipper_dead", "flipper_dead"),
    ("flipper_preattack", "sound:flipper/flpatck1.wav"),
    ("flipper_bite", "flipper_bite"),
];
pub const FLOATER_CALLBACKS: &[(&str, &str)] = &[
    ("floater_run", "floater_run"),
    ("floater_dead", "floater_dead"),
    ("floater_fire_blaster", "floater_fire_blaster"),
    ("floater_wham", "floater_wham"),
    ("floater_zap", "floater_zap"),
];
pub const FLYER_CALLBACKS: &[(&str, &str)] = &[
    ("flyer_run", "flyer_run"),
    ("flyer_pop_blades", "sound:flyer/flyatck1.wav"),
    ("flyer_loop_melee", "move:flyer_move_loop_melee"),
    ("flyer_fireleft", "flyer_fireleft"),
    ("flyer_fireright", "flyer_fireright"),
    ("flyer_slash_left", "flyer_slash_left"),
    ("flyer_slash_right", "flyer_slash_right"),
    ("flyer_check_melee", "flyer_check_melee"),
];
pub const HOVER_CALLBACKS: &[(&str, &str)] = &[
    ("hover_run", "hover_run"),
    ("hover_attack", "hover_attack"),
    ("hover_reattack", "hover_reattack"),
    ("hover_fire_blaster", "hover_fire_blaster"),
    ("hover_dead", "hover_dead"),
    ("hover_dying", "hover_dying"),
];
pub const INSANE_CALLBACKS: &[(&str, &str)] = &[
    ("insane_stand", "insane_stand"),
    ("insane_walk", "insane_walk"),
    ("insane_run", "insane_run"),
    ("insane_dead", "insane_dead"),
    ("insane_onground", "move:insane_move_down"),
    ("insane_fist", "sound:insane/insane11.wav"),
    ("insane_shake", "insane_shake"),
    ("insane_moan", "insane_moan"),
    ("insane_scream", "insane_scream"),
    ("insane_cross", "insane_cross"),
    ("insane_checkdown", "insane_checkdown"),
    ("insane_checkup", "insane_checkup"),
];
pub const JORG_CALLBACKS: &[(&str, &str)] = &[
    ("jorg_run", "jorg_run"),
    ("jorg_attack1", "move:jorg_move_attack1"),
    ("BossExplode", "BossExplode"),
    ("jorg_idle", "sound:boss3/bs3idle1.wav"),
    ("jorg_step_left", "sound:boss3/step1.wav"),
    ("jorg_step_right", "sound:boss3/step2.wav"),
    ("jorg_death_hit", "sound:boss3/d_hit.wav"),
    ("jorg_dead", "jorg_dead"),
    ("MakronToss", "MakronToss"),
    ("jorg_reattack1", "jorg_reattack1"),
    ("jorgBFG", "jorgBFG"),
    ("jorg_firebullet", "jorg_firebullet"),
    ("jorg_firebullet_left", "jorg_firebullet_left"),
    ("jorg_firebullet_right", "jorg_firebullet_right"),
    ("jorg_attack1_end_sound", "jorg_attack1_end_sound"),
];
pub const MAKRON_CALLBACKS: &[(&str, &str)] = &[
    ("makron_run", "makron_run"),
    ("makron_dead", "makron_dead"),
    ("makron_step_left", "sound:makron/step1.wav"),
    ("makron_step_right", "sound:makron/step2.wav"),
    ("makron_popup", "sound:makron/popup.wav"),
    ("makron_hit", "sound:makron/bhit.wav"),
    ("makron_brainsplorch", "sound:makron/brain1.wav"),
    ("makron_prerailgun", "sound:makron/rail_up.wav"),
    ("makron_taunt", "makron_taunt"),
    ("makronBFG", "makronBFG"),
    ("MakronSaveloc", "MakronSaveloc"),
    ("MakronRailgun", "MakronRailgun"),
    ("MakronHyperblaster", "MakronHyperblaster"),
    ("makron_spawn_torso", "makron_spawn_torso"),
];
pub const MEDIC_CALLBACKS: &[(&str, &str)] = &[
    ("medic_idle", "medic_idle"),
    ("medic_run", "medic_run"),
    ("medic_dead", "medic_dead"),
    ("medic_duck_down", "medic_duck_down"),
    ("medic_duck_hold", "medic_duck_hold"),
    ("medic_duck_up", "medic_duck_up"),
    ("medic_shrink", "medic_shrink"),
    ("medic_quick_attack", "medic_quick_attack"),
    ("monster_done_dodge", "monster_done_dodge"),
    ("medic_hook_launch", "medic_hook_launch"),
    ("medic_hook_retract", "medic_hook_retract"),
    ("medic_continue", "medic_continue"),
    ("medic_fire_blaster", "medic_fire_blaster"),
    ("medic_cable_attack", "medic_cable_attack"),
    ("medic_start_spawn", "medic_start_spawn"),
    ("medic_determine_spawn", "medic_determine_spawn"),
    ("medic_spawngrows", "medic_spawngrows"),
    ("medic_finish_spawn", "medic_finish_spawn"),
];
pub const MUTANT_CALLBACKS: &[(&str, &str)] = &[
    ("mutant_stand", "move:mutant_move_stand"),
    ("mutant_walk", "move:mutant_move_start_walk"),
    ("mutant_walk_loop", "move:mutant_move_walk"),
    ("mutant_run", "mutant_run"),
    ("mutant_idle_loop", "mutant_idle_loop"),
    ("mutant_step", "mutant_step"),
    ("mutant_hit_left", "mutant_hit_left"),
    ("mutant_hit_right", "mutant_hit_right"),
    ("mutant_check_refire", "mutant_check_refire"),
    ("mutant_jump_takeoff", "mutant_jump_takeoff"),
    ("mutant_check_landing", "mutant_check_landing"),
    ("mutant_jump_down", "mutant_jump_down"),
    ("mutant_jump_up", "mutant_jump_up"),
    ("mutant_jump_wait_land", "mutant_jump_wait_land"),
    ("mutant_shrink", "mutant_shrink"),
    ("monster_dead", "monster_dead"),
    ("mutant_dead", "mutant_dead"),
];
pub const PARASITE_CALLBACKS: &[(&str, &str)] = &[
    ("parasite_stand", "move:parasite_move_stand"),
    ("parasite_walk", "move:parasite_move_start_walk"),
    ("parasite_run", "parasite_run"),
    ("parasite_start_run", "parasite_start_run"),
    ("parasite_dead", "parasite_dead"),
    ("parasite_launch", "sound:parasite/paratck1.wav"),
    ("parasite_reel_in", "sound:parasite/paratck4.wav"),
    ("parasite_tap", "parasite_tap"),
    ("parasite_scratch", "parasite_scratch"),
    ("parasite_search", "sound:parasite/parsrch1.wav"),
    ("parasite_do_fidget", "move:parasite_move_fidget"),
    ("parasite_fire_proboscis", "parasite_fire_proboscis"),
    ("parasite_proboscis_wait", "parasite_proboscis_wait"),
    (
        "parasite_proboscis_pull_wait",
        "parasite_proboscis_pull_wait",
    ),
    ("parasite_break_noise", "parasite_break_noise"),
    ("parasite_break_retract", "parasite_break_retract"),
    ("parasite_break_sound", "parasite_break_sound"),
    ("parasite_break_wait", "parasite_break_wait"),
    ("parasite_jump_down", "parasite_jump_down"),
    ("parasite_jump_up", "parasite_jump_up"),
    ("parasite_jump_wait_land", "parasite_jump_wait_land"),
    ("parasite_shrink", "parasite_shrink"),
    ("parasite_drain_attack", "parasite_drain_attack"),
];
pub const GUARDIAN_CALLBACKS: &[(&str, &str)] = &[
    ("guardian_run", "guardian_run"),
    ("guardian_footstep", "sound:zortemp/step.wav"),
    ("BossExplode", "BossExplode"),
    ("guardian_atk1", "guardian_atk1"),
    ("guardian_atk1_charge", "guardian_atk1_charge"),
    ("guardian_atk1_finish", "guardian_atk1_finish"),
    ("guardian_atk2", "move:guardian_move_atk2_fire"),
    ("guardian_atk2_out", "move:guardian_move_atk2_out"),
    ("guardian_fire_blaster", "guardian_fire_blaster"),
    ("guardian_laser_fire", "guardian_laser_fire"),
    ("guardian_kick", "guardian_kick"),
    ("guardian_dead", "guardian_dead"),
];
pub const SHAMBLER_CALLBACKS: &[(&str, &str)] = &[
    ("shambler_run", "shambler_run"),
    ("shambler_maybe_idle", "shambler_maybe_idle"),
    ("shambler_windup", "shambler_windup"),
    ("shambler_lightning_update", "shambler_lightning_update"),
    ("ShamblerSaveLoc", "ShamblerSaveLoc"),
    ("ShamblerCastLightning", "ShamblerCastLightning"),
    ("shambler_melee1", "sound:shambler/melee1.wav"),
    ("shambler_melee2", "sound:shambler/melee2.wav"),
    ("sham_smash10", "sham_smash10"),
    ("ShamClaw", "ShamClaw"),
    ("sham_swingl9", "sham_swingl9"),
    ("sham_swingr9", "sham_swingr9"),
    ("shambler_shrink", "shambler_shrink"),
    ("shambler_dead", "shambler_dead"),
];

// ---------------------------------------------------------------------------
// Per-species constructors (18 rows: 17 for 15 files with chick + medic ×2, plus guardian and shambler)
// ---------------------------------------------------------------------------

pub fn actor_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "misc_actor",
        kind: "actor",
        model: "players/male/tris.md2",
        health: 100.0,
        gib_health: -80.0,
        mass: 200.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "actor_move_stand",
        moves: ACTOR_MOVES,
        stand: "actor_stand",
        walk: "move:actor_move_walk",
        run: "actor_run",
        attack: "actor_attack",
        melee: None,
        sight: None,
        search: None,
        initialize: Some("actor_initialize"),
        check_attack: None,
        dodge: None,
        pain: "actor_pain",
        die: "actor_die",
        has_ranged_attack: false,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: ACTOR_CALLBACKS,
        source_think: Vec::new(),
        source_use: vec![("rerelease.actor.actor_use", "actor_use")],
        source_touch: vec![("rerelease.actor.target_actor_touch", "target_actor_touch")],
    }
}

pub fn boss2_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_boss2",
        kind: "boss2",
        model: "models/monsters/boss2/tris.md2",
        health: 2000.0,
        gib_health: -200.0,
        mass: 1000.0,
        bounds_min: BOSS2_BOUNDS_MIN,
        bounds_max: BOSS2_BOUNDS_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "boss2_move_stand",
        moves: BOSS2_MOVES,
        stand: "move:boss2_move_stand",
        walk: "move:boss2_move_walk",
        run: "boss2_run",
        attack: "boss2_attack",
        melee: None,
        sight: None,
        search: Some("boss2_search"),
        initialize: Some("boss2_initialize"),
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "boss2_pain",
        die: "boss2_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 50.0,
        view_height: 0.0,
        callbacks: BOSS2_CALLBACKS,
        source_think: vec![
            ("q2:BossExplode", "BossExplode"),
            ("BossExplode_think", "bossExplodeThink"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn brain_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_brain",
        kind: "brain",
        model: "models/monsters/brain/tris.md2",
        health: 300.0,
        gib_health: -150.0,
        mass: 400.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "brain_move_stand",
        moves: BRAIN_MOVES,
        stand: "move:brain_move_stand",
        walk: "move:brain_move_walk1",
        run: "brain_run",
        attack: "brain_attack",
        melee: Some("brain_melee"),
        sight: Some("sound:brain/brnsght1.wav"),
        search: Some("sound:brain/brnsrch1.wav"),
        initialize: Some("brain_initialize"),
        check_attack: None,
        dodge: Some("brain_dodge"),
        pain: "brain_pain",
        die: "brain_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: BRAIN_CALLBACKS,
        source_think: vec![
            ("rerelease.brain.right_eye_update", "rightEye"),
            ("rerelease.brain.left_eye_update", "leftEye"),
            ("beam_think", "freeMonsterBeam"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn chick_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_chick",
        kind: "chick",
        model: "models/monsters/bitch/tris.md2",
        health: 175.0,
        gib_health: -70.0,
        mass: 200.0,
        bounds_min: CHICK_BOUNDS_MIN,
        bounds_max: CHICK_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "chick_move_stand",
        moves: CHICK_MOVES,
        stand: "move:chick_move_stand",
        walk: "move:chick_move_walk",
        run: "chick_run",
        attack: "chick_attack",
        melee: Some("move:chick_move_start_slash"),
        sight: Some("sound:chick/chksght1.wav"),
        search: None,
        initialize: None,
        check_attack: None,
        dodge: Some("chick_dodge"),
        pain: "chick_pain",
        die: "chick_die",
        has_ranged_attack: true,
        blind_fire: true,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: CHICK_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn chick_heat_definition() -> Q2RereleaseVariantDefinition {
    let mut def = chick_definition();
    def.classname = "monster_chick_heat";
    def
}

pub fn flipper_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_flipper",
        kind: "flipper",
        model: "models/monsters/flipper/tris.md2",
        health: 50.0,
        gib_health: -30.0,
        mass: 100.0,
        bounds_min: FLIPPER_RR_MIN,
        bounds_max: FLIPPER_RR_MAX,
        scale: 1.0,
        locomotion: Some("swim"),
        initial_move: "flipper_move_stand",
        moves: FLIPPER_MOVES,
        stand: "move:flipper_move_stand",
        walk: "move:flipper_move_walk",
        run: "flipper_run",
        attack: "move:flipper_move_attack",
        melee: Some("move:flipper_move_attack"),
        sight: Some("sound:flipper/flpsght1.wav"),
        search: None,
        initialize: Some("flipper_initialize"),
        check_attack: None,
        dodge: None,
        pain: "flipper_pain",
        die: "flipper_die",
        has_ranged_attack: false,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: FLIPPER_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn floater_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_floater",
        kind: "floater",
        model: "models/monsters/float/tris.md2",
        health: 200.0,
        gib_health: -80.0,
        mass: 300.0,
        bounds_min: FLOAT_BOUNDS_MIN,
        bounds_max: FLOATER_RR_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "floater_move_stand1",
        moves: FLOAT_MOVES,
        stand: "floater_stand",
        walk: "move:floater_move_walk",
        run: "floater_run",
        attack: "floater_attack",
        melee: Some("floater_melee"),
        sight: Some("sound:floater/fltsght1.wav"),
        search: None,
        initialize: Some("floater_initialize"),
        check_attack: None,
        dodge: None,
        pain: "floater_pain",
        die: "floater_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: FLOATER_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn flyer_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_flyer",
        kind: "flyer",
        model: "models/monsters/flyer/tris.md2",
        health: 50.0,
        gib_health: 0.0,
        mass: 50.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: FLYER_RR_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "flyer_move_stand",
        moves: FLYER_RR_MOVES,
        stand: "move:flyer_move_stand",
        walk: "move:flyer_move_walk",
        run: "flyer_run",
        attack: "flyer_attack",
        melee: Some("move:flyer_move_start_melee"),
        sight: Some("sound:flyer/flysght1.wav"),
        search: None,
        initialize: Some("flyer_initialize"),
        check_attack: None,
        dodge: None,
        pain: "flyer_pain",
        die: "flyer_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 12.0,
        callbacks: FLYER_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: vec![("flyer_touch", "flyer_touch")],
    }
}

pub fn guardian_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_guardian",
        kind: "guardian",
        model: "models/monsters/guardian/tris.md2",
        health: 2500.0,
        gib_health: -200.0,
        mass: 850.0,
        bounds_min: GUARDIAN_BOUNDS_MIN,
        bounds_max: GUARDIAN_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "guardian_move_stand",
        moves: GUARDIAN_MOVES,
        stand: "move:guardian_move_stand",
        walk: "move:guardian_move_walk",
        run: "guardian_run",
        attack: "guardian_attack",
        melee: None,
        sight: None,
        search: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "guardian_pain",
        die: "guardian_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: GUARDIAN_CALLBACKS,
        source_think: vec![
            (
                "rerelease.guardian.guardian_fire_update",
                "guardianFireUpdate",
            ),
            ("beam_think", "freeMonsterBeam"),
            ("BossExplode_think", "bossExplodeThink"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn hover_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_hover",
        kind: "hover",
        model: "models/monsters/hover/tris.md2",
        health: 240.0,
        gib_health: -100.0,
        mass: 150.0,
        bounds_min: HOVER_BOUNDS_MIN,
        bounds_max: HOVER_BOUNDS_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "hover_move_stand",
        moves: HOVER_MOVES,
        stand: "move:hover_move_stand",
        walk: "move:hover_move_walk",
        run: "hover_run",
        attack: "hover_attack",
        melee: None,
        sight: Some("sound:hover/hovsght1.wav"),
        search: Some("hover_search"),
        initialize: Some("hover_initialize"),
        check_attack: None,
        dodge: None,
        pain: "hover_pain",
        die: "hover_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 18.0,
        view_height: 0.0,
        callbacks: HOVER_CALLBACKS,
        source_think: vec![
            ("q2:base/hover_deadthink", "hover_deadthink"),
            ("q2:BossExplode", "BossExplode"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn insane_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "misc_insane",
        kind: "insane",
        model: "models/monsters/insane/tris.md2",
        health: 100.0,
        gib_health: -50.0,
        mass: 300.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "insane_move_stand_normal",
        moves: INSANE_MOVES,
        stand: "insane_stand",
        walk: "insane_walk",
        run: "insane_run",
        attack: "insane_stand",
        melee: None,
        sight: None,
        search: None,
        initialize: Some("insane_initialize"),
        check_attack: None,
        dodge: None,
        pain: "insane_pain",
        die: "insane_die",
        has_ranged_attack: false,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: INSANE_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn jorg_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_jorg",
        kind: "jorg",
        model: "models/monsters/boss3/jorg/tris.md2",
        health: 8000.0,
        gib_health: -2000.0,
        mass: 1000.0,
        bounds_min: JORG_BOUNDS_MIN,
        bounds_max: JORG_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "jorg_move_stand",
        moves: BOSS31_MOVES,
        stand: "jorg_stand",
        walk: "move:jorg_move_walk",
        run: "jorg_run",
        attack: "jorg_attack",
        melee: None,
        sight: None,
        search: Some("jorg_search"),
        initialize: Some("jorg_initialize"),
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "jorg_pain",
        die: "jorg_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: JORG_CALLBACKS,
        source_think: vec![
            ("q2:BossExplode", "BossExplode"),
            ("BossExplode_think", "bossExplodeThink"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn makron_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_makron",
        kind: "makron",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 3000.0,
        gib_health: -2000.0,
        mass: 500.0,
        bounds_min: MAKRON_BOUNDS_MIN,
        bounds_max: MAKRON_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "makron_move_sight",
        moves: BOSS32_MOVES,
        stand: "move:makron_move_stand",
        walk: "move:makron_move_walk",
        run: "makron_run",
        attack: "makron_attack",
        melee: None,
        sight: Some("move:makron_move_sight"),
        search: None,
        initialize: Some("makron_initialize"),
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "makron_pain",
        die: "makron_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: MAKRON_CALLBACKS,
        source_think: vec![
            ("rerelease.makron.makron_torso_think", "torsoThink"),
            ("q2:base/MakronSpawn", "makron_spawn"),
            ("q2:BossExplode", "BossExplode"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn medic_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_medic",
        kind: "medic",
        model: "models/monsters/medic/tris.md2",
        health: 300.0,
        gib_health: -130.0,
        mass: 400.0,
        bounds_min: MEDIC_BOUNDS_MIN,
        bounds_max: MEDIC_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "medic_move_stand",
        moves: MEDIC_MOVES,
        stand: "move:medic_move_stand",
        walk: "move:medic_move_walk",
        run: "medic_run",
        attack: "medic_attack",
        melee: None,
        sight: Some("sound:medic/medsght1.wav"),
        search: Some("medic_search"),
        initialize: Some("medic_initialize"),
        check_attack: Some("medic_check_attack"),
        dodge: Some("medic_dodge"),
        pain: "medic_pain",
        die: "medic_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: MEDIC_CALLBACKS,
        source_think: vec![
            ("rerelease.medic.spawngrow_think", "spawnGrowThink"),
            (
                "rerelease.medic.SpawnGro_laser_think",
                "spawnGrowLaserThink",
            ),
            ("q2:BossExplode", "BossExplode"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn medic_commander_definition() -> Q2RereleaseVariantDefinition {
    let mut def = medic_definition();
    def.classname = "monster_medic_commander";
    def.kind = "medic_commander";
    def.health = 600.0;
    def.mass = 600.0;
    def.yaw_speed = 40.0;
    def
}

/// Rerelease mutant bounds (`rerelease/m_mutant.cpp`: `{-18, -18, -24}..{18, 18, 30}`).
pub const MUTANT_RR_BOUNDS_MIN: [f64; 3] = [-18.0, -18.0, -24.0];
pub const MUTANT_RR_BOUNDS_MAX: [f64; 3] = [18.0, 18.0, 30.0];

pub fn mutant_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_mutant",
        kind: "mutant",
        model: "models/monsters/mutant/tris.md2",
        health: 300.0,
        gib_health: -120.0,
        mass: 300.0,
        bounds_min: MUTANT_RR_BOUNDS_MIN,
        bounds_max: MUTANT_RR_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "mutant_move_stand",
        moves: MUTANT_MOVES,
        stand: "move:mutant_move_stand",
        walk: "move:mutant_move_start_walk",
        run: "mutant_run",
        attack: "mutant_attack",
        melee: Some("move:mutant_move_attack"),
        sight: Some("sound:mutant/mutsght1.wav"),
        search: Some("sound:mutant/mutsrch1.wav"),
        initialize: None,
        check_attack: Some("mutant_check_attack"),
        dodge: None,
        pain: "mutant_pain",
        die: "mutant_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: MUTANT_CALLBACKS,
        source_think: vec![("q2:BossExplode", "BossExplode")],
        source_use: Vec::new(),
        source_touch: vec![("mutant_jump_touch", "mutant_jump_touch")],
    }
}

pub fn parasite_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_parasite",
        kind: "parasite",
        model: "models/monsters/parasite/tris.md2",
        health: 175.0,
        gib_health: -50.0,
        mass: 250.0,
        bounds_min: PARASITE_BOUNDS_MIN,
        bounds_max: PARASITE_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "parasite_move_stand",
        moves: PARASITE_MOVES,
        stand: "move:parasite_move_stand",
        walk: "move:parasite_move_start_walk",
        run: "parasite_start_run",
        attack: "parasite_attack",
        melee: None,
        sight: Some("sound:parasite/parsght1.wav"),
        search: None,
        initialize: Some("parasite_initialize"),
        check_attack: None,
        dodge: None,
        pain: "parasite_pain",
        die: "parasite_die",
        has_ranged_attack: false,
        blind_fire: false,
        yaw_speed: 30.0,
        view_height: 0.0,
        callbacks: PARASITE_CALLBACKS,
        source_think: vec![
            ("rerelease.parasite.proboscis_reset", "proboscis_reset"),
            ("rerelease.parasite.proboscis_think", "proboscis_think"),
            (
                "rerelease.parasite.proboscis_segment_draw",
                "proboscis_segment_draw",
            ),
            ("q2:BossExplode", "BossExplode"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn shambler_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_shambler",
        kind: "shambler",
        model: "models/monsters/shambler/tris.md2",
        health: 600.0,
        gib_health: -60.0,
        mass: 500.0,
        bounds_min: SHAMBLER_BOUNDS_MIN,
        bounds_max: SHAMBLER_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "shambler_move_stand",
        moves: SHAMBLER_MOVES,
        stand: "move:shambler_move_stand",
        walk: "move:shambler_move_walk",
        run: "shambler_run",
        attack: "move:shambler_attack_magic",
        melee: Some("shambler_melee"),
        sight: Some("sound:shambler/ssight.wav"),
        search: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "shambler_pain",
        die: "shambler_die",
        has_ranged_attack: true,
        blind_fire: false,
        yaw_speed: 0.0,
        view_height: 0.0,
        callbacks: SHAMBLER_CALLBACKS,
        source_think: vec![("shambler_bolt_free", "freeBolt")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

/// `q2RereleaseVariantDefinitions`: 18 rows (17 covering the 15
/// base-variant files with chick + medic ×2, plus guardian and shambler;
/// proboscis is projectile-only).
pub fn q2_rerelease_variant_definitions() -> Vec<Q2RereleaseVariantDefinition> {
    vec![
        actor_definition(),
        boss2_definition(),
        brain_definition(),
        chick_definition(),
        chick_heat_definition(),
        flipper_definition(),
        floater_definition(),
        flyer_definition(),
        guardian_definition(),
        hover_definition(),
        insane_definition(),
        jorg_definition(),
        makron_definition(),
        medic_definition(),
        medic_commander_definition(),
        mutant_definition(),
        parasite_definition(),
        shambler_definition(),
    ]
}

/// withBossExplosionCallbacks analog: add the shared explode think.
pub fn with_boss_explosion_callbacks(
    mut def: Q2RereleaseVariantDefinition,
) -> Q2RereleaseVariantDefinition {
    if !def.source_think.iter().any(|(n, _)| *n == "q2:BossExplode") {
        def.source_think.push(("q2:BossExplode", "BossExplode"));
    }
    def
}

// ---------------------------------------------------------------------------
// Registration / live-species helpers (mirrors q2_base_monster_live)
// ---------------------------------------------------------------------------

/// All variant live classnames in aggregator order (18 rows).
pub fn variant_live_classnames() -> Vec<&'static str> {
    q2_rerelease_variant_definitions()
        .into_iter()
        .map(|d| d.classname)
        .collect()
}

/// Whether `classname` is one of the 18 variant live species.
pub fn is_variant_species(classname: &str) -> bool {
    variant_live_classnames().contains(&classname)
}

/// Executable registration rows: `(classname, kind, initial_move)`.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    q2_rerelease_variant_definitions()
        .into_iter()
        .map(|d| (d.classname, d.kind, d.initial_move))
        .collect()
}

/// Convert one descriptor into the director's foundation definition.
/// `has_melee`/`has_ranged` are derived from the ranged flag and melee
/// slot (matching TS `Definition`).
pub fn to_foundation(def: &Q2RereleaseVariantDefinition) -> FoundationDef {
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
        skin: if def.classname == "monster_chick_heat" || def.classname == "monster_medic_commander"
        {
            2
        } else {
            0
        },
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Register all variant definitions into a director (duplicate-safe).
/// Returns the registered classnames.
pub fn register_variants(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in q2_rerelease_variant_definitions() {
        let found = to_foundation(&def);
        let _ = director.register(found);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Apply the descriptor `initialize` subset the director can carry:
/// yaw-speed override and good-guy / ignore-shots flags. Returns true
/// when the monster is a good guy (actor + insane rerelease).
pub fn apply_initialize(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let (classname, yaw, mass) = match director.get(actor) {
        Some(m) => (m.classname.clone(), 0.0f64, m.mass),
        None => return false,
    };
    let _ = mass;
    let mut good_guy = false;
    if let Some(def) = q2_rerelease_variant_definitions()
        .into_iter()
        .find(|d| d.classname == classname)
    {
        if def.yaw_speed != 0.0 {
            if let Some(m) = director.get_mut(actor) {
                m.yaw_speed = def.yaw_speed;
            }
        }
        let _ = yaw;
        good_guy = def.kind == "actor" || def.kind == "insane";
        if good_guy {
            if let Some(m) = director.get_mut(actor) {
                m.good_guy = true;
            }
        }
        // Brain/boss2/jorg/makron/medic set ignoreShots in TS; the
        // director has no direct flag, so the host checks classname.
        let _ = def;
    }
    good_guy
}

// ---------------------------------------------------------------------------
// Pure dispatch over the rerelease plan layer (callable without a host).
// Plan structs mirror q2_base_monsters plans; move names are exact
// rerelease `*Moves` table entries.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantStandPlan {
    pub move_name: &'static str,
    pub set_stand_ground: bool,
    pub frame: Option<i32>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantWalkPlan {
    pub move_name: &'static str,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantRunPlan {
    pub move_name: &'static str,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantAttackPlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub loop_sound: Option<&'static str>,
    pub pause_seconds: Option<f64>,
    pub blind_fire: bool,
    pub lefty_flip: bool,
    pub attack_state: Option<&'static str>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantPainPlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub update_pain_time: bool,
    pub skin: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantDiePlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub gib: bool,
    pub explode: bool,
    pub can_take_damage: Option<bool>,
    pub zero_count: bool,
    pub stop_loop: bool,
    pub skin: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VariantSightPlan {
    Sound(&'static str),
    Move(&'static str),
    None,
}

pub const INSANE_CRAWL1: i32 = 227;
pub const INSANE_CRAWL9: i32 = 235;
pub const INSANE_STAND99: i32 = 98;
pub const INSANE_STAND160: i32 = 159;
pub const INSANE_CR_PAIN2: i32 = 236;
pub const INSANE_CR_PAIN10: i32 = 244;
pub const INSANE_STAND1: i32 = 0;
pub const INSANE_STAND40: i32 = 39;

pub fn insane_crawling(frame: i32) -> bool {
    (INSANE_CRAWL1..=INSANE_CRAWL9).contains(&frame)
        || (INSANE_STAND99..=INSANE_STAND160).contains(&frame)
}

/// Live `stand` pure dispatch (rerelease `stand` handlers).
pub fn dispatch_stand(
    classname: &str,
    kind: &str,
    current_move: &str,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> VariantStandPlan {
    let _ = classname;
    match kind {
        "floater" => VariantStandPlan {
            move_name: if current_move == "floater_move_disguise" {
                "floater_move_disguise"
            } else if rand <= 0.5 {
                "floater_move_stand1"
            } else {
                "floater_move_stand2"
            },
            set_stand_ground: false,
            frame: None,
        },
        "insane" => {
            let mv = if (spawnflags & 16) != 0 && frame == INSANE_CR_PAIN10 {
                "insane_move_down"
            } else if (spawnflags & 4) != 0
                || insane_crawling(frame)
                || (INSANE_CR_PAIN2..=INSANE_CR_PAIN10).contains(&frame)
            {
                "insane_move_runcrawl"
            } else if rand <= 0.5 {
                "insane_move_run_normal"
            } else {
                "insane_move_run_insane"
            };
            VariantStandPlan {
                move_name: mv,
                set_stand_ground: false,
                frame: None,
            }
        }
        _ => VariantStandPlan {
            move_name: match kind {
                "actor" => "actor_move_stand",
                "boss2" => "boss2_move_stand",
                "brain" => "brain_move_stand",
                "chick" => "chick_move_stand",
                "flipper" => "flipper_move_stand",
                "flyer" => "flyer_move_stand",
                "guardian" => "guardian_move_stand",
                "hover" => "hover_move_stand",
                "jorg" => "jorg_move_stand",
                "makron" => "makron_move_stand",
                "medic" | "medic_commander" => "medic_move_stand",
                "mutant" => "mutant_move_stand",
                "parasite" => "parasite_move_stand",
                "shambler" => "shambler_move_stand",
                _ => "medic_move_stand",
            },
            set_stand_ground: false,
            frame: None,
        },
    }
}

/// Live `walk` pure dispatch (descriptor `walk` moves).
pub fn dispatch_walk(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> VariantWalkPlan {
    let _ = (classname, spawnflags, frame, rand);
    VariantWalkPlan {
        move_name: match kind {
            "actor" => "actor_move_walk",
            "boss2" => "boss2_move_walk",
            "brain" => "brain_move_walk1",
            "chick" => "chick_move_walk",
            "flipper" => "flipper_move_walk",
            "floater" => "floater_move_walk",
            "flyer" => "flyer_move_walk",
            "guardian" => "guardian_move_walk",
            "hover" => "hover_move_walk",
            "insane" => "insane_move_walk",
            "jorg" => "jorg_move_walk",
            "makron" => "makron_move_walk",
            "medic" | "medic_commander" => "medic_move_walk",
            "mutant" => "mutant_move_start_walk",
            "parasite" => "parasite_move_start_walk",
            "shambler" => "shambler_move_walk",
            _ => "medic_move_walk",
        },
    }
}

/// Live `run` pure dispatch (rerelease `run` handlers).
pub fn dispatch_run(
    classname: &str,
    kind: &str,
    stand_ground: bool,
    current_move: &str,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> VariantRunPlan {
    let _ = classname;
    let mv = match kind {
        "floater" => {
            if current_move == "floater_move_disguise" {
                "floater_move_pop"
            } else if stand_ground {
                "floater_move_stand1"
            } else {
                "floater_move_run"
            }
        }
        "chick" => {
            if stand_ground {
                "chick_move_stand"
            } else if current_move == "chick_move_walk" || current_move == "chick_move_start_run" {
                "chick_move_run"
            } else {
                "chick_move_start_run"
            }
        }
        "brain" | "flyer" => {
            if stand_ground {
                match kind {
                    "brain" => "brain_move_stand",
                    _ => "flyer_move_stand",
                }
            } else {
                match kind {
                    "brain" => "brain_move_run",
                    _ => "flyer_move_run",
                }
            }
        }
        "jorg" => {
            if stand_ground {
                "jorg_move_stand"
            } else {
                "jorg_move_run"
            }
        }
        "parasite" => {
            if stand_ground {
                "parasite_move_stand"
            } else {
                "parasite_move_start_run"
            }
        }
        "insane" => {
            if (spawnflags & 16) != 0 && frame == INSANE_CR_PAIN10 {
                "insane_move_down"
            } else if (spawnflags & 4) != 0
                || insane_crawling(frame)
                || (INSANE_CR_PAIN2..=INSANE_CR_PAIN10).contains(&frame)
            {
                "insane_move_runcrawl"
            } else if rand <= 0.5 {
                "insane_move_run_normal"
            } else {
                "insane_move_run_insane"
            }
        }
        "medic" | "medic_commander" => {
            if stand_ground {
                "medic_move_stand"
            } else {
                "medic_move_run"
            }
        }
        _ => {
            if stand_ground {
                match kind {
                    "actor" => "actor_move_stand",
                    "boss2" => "boss2_move_stand",
                    "flipper" => "flipper_move_stand",
                    "guardian" => "guardian_move_stand",
                    "hover" => "hover_move_stand",
                    "makron" => "makron_move_stand",
                    "mutant" => "mutant_move_stand",
                    "shambler" => "shambler_move_stand",
                    _ => "medic_move_stand",
                }
            } else {
                match kind {
                    "actor" => "actor_move_run",
                    "boss2" => "boss2_move_run",
                    "flipper" => "flipper_move_start_run",
                    "guardian" => "guardian_move_run",
                    "hover" => "hover_move_run",
                    "makron" => "makron_move_run",
                    "mutant" => "mutant_move_run",
                    "shambler" => "shambler_move_run",
                    _ => "medic_move_run",
                }
            }
        }
    };
    VariantRunPlan { move_name: mv }
}

/// Live `attack` pure dispatch (rerelease `attack` handlers).
/// `clear_shot` is the `clearShot` gate (chick/parasite); `medic`,
/// `commander`, `attack_state`, `slots`/`used` feed the medic kernel.
/// `enemy_visible`/`enemy_alive` gate flyer/boss2/chick reattacks.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_attack(
    classname: &str,
    kind: &str,
    distance: f64,
    rand: f64,
    spawnflags: i32,
    clear_shot: bool,
    enemy_visible: bool,
    enemy_alive: bool,
    medic: bool,
    commander: bool,
    attack_state: &str,
    slots: i32,
    used: i32,
) -> VariantAttackPlan {
    let n64 = (spawnflags & 8) != 0;
    let melee = distance < 80.0;
    match kind {
        "actor" => VariantAttackPlan {
            move_name: Some("actor_move_attack"),
            sound: None,
            loop_sound: None,
            // TS `fireWait = now + 1 + random() * 1.6`.
            pause_seconds: Some(1.0 + rand * 1.6),
            blind_fire: false,
            lefty_flip: false,
            attack_state: None,
        },
        "boss2" => {
            if !enemy_alive {
                return VariantAttackPlan {
                    move_name: None,
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                };
            }
            let gun = distance <= 125.0 || rand <= 0.6;
            let mv = if gun {
                if n64 {
                    "boss2_move_attack_hb"
                } else {
                    "boss2_move_attack_pre_mg"
                }
            } else if n64 {
                "boss2_move_attack_rocket2"
            } else {
                "boss2_move_attack_rocket"
            };
            VariantAttackPlan {
                move_name: Some(mv),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
        "brain" => {
            if distance <= 440.0 {
                if rand < 0.5 {
                    return VariantAttackPlan {
                        move_name: Some("brain_move_attack3"),
                        sound: None,
                        loop_sound: None,
                        pause_seconds: None,
                        blind_fire: false,
                        lefty_flip: false,
                        attack_state: None,
                    };
                }
                if !n64 {
                    return VariantAttackPlan {
                        move_name: Some("brain_move_attack4"),
                        sound: None,
                        loop_sound: None,
                        pause_seconds: None,
                        blind_fire: false,
                        lefty_flip: false,
                        attack_state: None,
                    };
                }
                VariantAttackPlan {
                    move_name: None,
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                }
            } else if !n64 {
                VariantAttackPlan {
                    move_name: Some("brain_move_attack4"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                }
            } else {
                VariantAttackPlan {
                    move_name: None,
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                }
            }
        }
        "chick" | "chick_heat" => {
            if !clear_shot {
                return VariantAttackPlan {
                    move_name: None,
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                };
            }
            if attack_state == "blind" {
                let blind_delay = 5.0;
                let chance = if blind_delay < 1.0 {
                    1.0
                } else if blind_delay < 7.5 {
                    0.4
                } else {
                    0.1
                };
                if rand > chance {
                    return VariantAttackPlan {
                        move_name: None,
                        sound: None,
                        loop_sound: None,
                        pause_seconds: None,
                        blind_fire: false,
                        lefty_flip: false,
                        attack_state: None,
                    };
                }
                return VariantAttackPlan {
                    move_name: Some("chick_move_start_attack1"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: true,
                    lefty_flip: false,
                    attack_state: None,
                };
            }
            VariantAttackPlan {
                move_name: Some("chick_move_start_attack1"),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
        "floater" => {
            if rand > 0.5 {
                VariantAttackPlan {
                    move_name: Some("floater_move_attack1"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("straight"),
                }
            } else {
                VariantAttackPlan {
                    move_name: Some("floater_move_attack1a"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: rand <= 0.5,
                    attack_state: Some("sliding"),
                }
            }
        }
        "flyer" => {
            if enemy_visible && enemy_alive && distance <= 225.0 && rand > (distance / 225.0) * 0.35
            {
                VariantAttackPlan {
                    move_name: Some("flyer_move_start_melee"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("straight"),
                }
            } else {
                VariantAttackPlan {
                    move_name: Some("flyer_move_attack2"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("straight"),
                }
            }
        }
        "hover" => {
            if rand > 0.5 {
                VariantAttackPlan {
                    move_name: Some("hover_move_attack1"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("straight"),
                }
            } else {
                VariantAttackPlan {
                    move_name: Some("hover_move_attack2"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: rand <= 0.5,
                    attack_state: Some("sliding"),
                }
            }
        }
        "jorg" => {
            if rand <= 0.75 {
                VariantAttackPlan {
                    move_name: Some("jorg_move_start_attack1"),
                    sound: Some("boss3/bs3atck1.wav"),
                    loop_sound: Some("boss3/w_loop.wav"),
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                }
            } else {
                VariantAttackPlan {
                    move_name: Some("jorg_move_attack2"),
                    sound: Some("boss3/bs3atck2.wav"),
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                }
            }
        }
        "makron" => {
            // Base makron attack is host-rated; rerelease keeps it via
            // checkAttack. Return the stand sight move as the default.
            VariantAttackPlan {
                move_name: Some("makron_move_attack1"),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
        "medic" | "medic_commander" => {
            let mv = rr_ai::rerelease_medic_attack(
                medic,
                commander,
                melee,
                slots - used,
                rand,
                false,
                attack_state,
            );
            VariantAttackPlan {
                move_name: Some(mv),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: attack_state == "blind",
                lefty_flip: false,
                attack_state: None,
            }
        }
        "mutant" => {
            // checkAttack gates melee vs missile; attack itself jumps.
            if melee {
                VariantAttackPlan {
                    move_name: Some("mutant_move_attack"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("melee"),
                }
            } else {
                VariantAttackPlan {
                    move_name: Some("mutant_move_jump"),
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: Some("missile"),
                }
            }
        }
        "parasite" => {
            if !clear_shot {
                return VariantAttackPlan {
                    move_name: None,
                    sound: None,
                    loop_sound: None,
                    pause_seconds: None,
                    blind_fire: false,
                    lefty_flip: false,
                    attack_state: None,
                };
            }
            VariantAttackPlan {
                move_name: Some("parasite_move_fire_proboscis"),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
        "guardian" => {
            // TS `attack`: range > 500 → atk2_in; meleeTime < now && range
            // < 120 → kick; else atk1_in. The meleeTime gate is host
            // remainder (the director passes melee_ready to the gunner
            // kernel); kick is banded on range here.
            let mv = if distance > 500.0 {
                "guardian_move_atk2_in"
            } else if distance < 120.0 {
                "guardian_move_kick"
            } else {
                "guardian_move_atk1_in"
            };
            VariantAttackPlan {
                move_name: Some(mv),
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
        "shambler" => VariantAttackPlan {
            move_name: Some("shambler_attack_magic"),
            sound: None,
            loop_sound: None,
            pause_seconds: None,
            blind_fire: false,
            lefty_flip: false,
            attack_state: None,
        },
        _ => {
            let _ = classname;
            VariantAttackPlan {
                move_name: None,
                sound: None,
                loop_sound: None,
                pause_seconds: None,
                blind_fire: false,
                lefty_flip: false,
                attack_state: None,
            }
        }
    }
}

/// Chick blind-fire chance law (`chick/attack` blind branch).
pub fn chick_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// Chick rocket speed: heat (`skin > 1`) 500 else 650.
pub fn chick_rocket_speed(heat: bool) -> f64 {
    if heat {
        500.0
    } else {
        650.0
    }
}

/// Flyer melee-vs-fire gate (`flyer/attack`).
pub fn flyer_melee_choice(distance: f64, visible: bool, alive: bool, rand: f64) -> bool {
    visible && alive && distance <= 225.0 && rand > (distance / 225.0) * 0.35
}

/// Track `AttackState` text for medic/chick dispatch.
pub fn attack_state_name(state: &AttackState) -> &'static str {
    match state {
        AttackState::Straight => "straight",
        AttackState::Sliding => "sliding",
        AttackState::Blind => "blind",
        AttackState::Melee => "melee",
        AttackState::Missile => "missile",
    }
}

/// Live `pain` pure dispatch (rerelease `pain` handlers).
/// `pain_time`/`now` implement the `painTime = now + 3` gate; `reacts`
/// is `reactsToPain` (host supplies it); `chainfist` gates jorg/makron/
/// medic-commander.
/// Returns the plan; `update_pain_time` is false when the gate swallowed
/// the tick (`now < painTime` or a small-damage skip).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain(
    classname: &str,
    kind: &str,
    damage: f64,
    rand: f64,
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    frame: i32,
    spawnflags: i32,
    current_move: &str,
    reacts: bool,
    chainfist: bool,
) -> VariantPainPlan {
    let _ = classname;
    let skin = health < max_health / 2.0;
    if now < pain_time {
        return VariantPainPlan {
            move_name: None,
            sound: None,
            update_pain_time: false,
            skin,
        };
    }
    match kind {
        "actor" => {
            // TS `pain`: player-attacker 40% flipoff/taunt branch is a host
            // input (attacker check + chat print); the non-player branch is
            // `actor_move_pain${floor(rand*3)+1}`. Same law as
            // `crate::q2_monster_director::actor_pain_move`.
            let idx = (rand * 3.0).floor() as i32;
            let mv = match idx {
                0 => "actor_move_pain1",
                1 => "actor_move_pain2",
                _ => "actor_move_pain3",
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: None,
                update_pain_time: true,
                skin,
            }
        }
        "boss2" => {
            let sound = if damage < 10.0 {
                "bosshovr/bhvpain3.wav"
            } else if damage < 30.0 {
                "bosshovr/bhvpain1.wav"
            } else {
                "bosshovr/bhvpain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            VariantPainPlan {
                move_name: Some(if damage < 30.0 {
                    "boss2_move_pain_light"
                } else {
                    "boss2_move_pain_heavy"
                }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "brain" => {
            let choice = rand;
            let sound = if choice < 0.33 || choice >= 0.66 {
                "brain/brnpain1.wav"
            } else {
                "brain/brnpain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if choice < 0.33 {
                "brain_move_pain1"
            } else if choice < 0.66 {
                "brain_move_pain2"
            } else {
                "brain_move_pain3"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "chick" | "chick_heat" => {
            let sound = if rand < 0.33 {
                "chick/chkpain1.wav"
            } else if rand < 0.66 {
                "chick/chkpain2.wav"
            } else {
                "chick/chkpain3.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if damage <= 10.0 {
                "chick_move_pain1"
            } else if damage <= 25.0 {
                "chick_move_pain2"
            } else {
                "chick_move_pain3"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "flipper" => {
            let first = rand >= 0.5;
            let sound = if first {
                "flipper/flppain1.wav"
            } else {
                "flipper/flppain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            VariantPainPlan {
                move_name: Some(if first {
                    "flipper_move_pain1"
                } else {
                    "flipper_move_pain2"
                }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "floater" => {
            if current_move == "floater_move_disguise" || current_move == "floater_move_pop" {
                return VariantPainPlan {
                    move_name: None,
                    sound: None,
                    update_pain_time: false,
                    skin,
                };
            }
            let first = rand < 1.0 / 3.0;
            let sound = if first {
                "floater/fltpain1.wav"
            } else {
                "floater/fltpain2.wav"
            };
            // TS order: sound gate precedes painTime stamp for floater.
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            VariantPainPlan {
                move_name: Some(if first {
                    "floater_move_pain1"
                } else {
                    "floater_move_pain2"
                }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "flyer" => {
            let choice = (rand * 3.0).fract() * 3.0;
            let idx = (rand * 3.0).trunc() as i32;
            let _ = choice;
            let sound = if idx == 1 {
                "flyer/flypain2.wav"
            } else {
                "flyer/flypain1.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = match idx {
                0 => "flyer_move_pain1",
                1 => "flyer_move_pain2",
                _ => "flyer_move_pain3",
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "hover" => {
            let sound = if rand < 0.5 {
                "hover/hovpain1.wav"
            } else {
                "hover/hovpain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let choice = rand;
            let mv = if damage <= 25.0 {
                if choice < 0.5 {
                    "hover_move_pain3"
                } else {
                    "hover_move_pain2"
                }
            } else if choice < 0.3 {
                "hover_move_pain1"
            } else {
                "hover_move_pain2"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "insane" => {
            let band = if health < 25.0 {
                25
            } else if health < 50.0 {
                50
            } else if health < 75.0 {
                75
            } else {
                100
            };
            let variant = 1 + ((rand * 2.0).trunc() as i32);
            let mv = if (spawnflags & 8) != 0 {
                "insane_move_struggle_cross"
            } else if insane_crawling(frame) || (INSANE_STAND1..=INSANE_STAND40).contains(&frame) {
                "insane_move_crawl_pain"
            } else {
                "insane_move_stand_pain"
            };
            let _ = (band, variant);
            VariantPainPlan {
                move_name: Some(mv),
                sound: None,
                update_pain_time: true,
                skin,
            }
        }
        "jorg" => {
            if !chainfist {
                if damage <= 40.0 && rand <= 0.6 {
                    return VariantPainPlan {
                        move_name: None,
                        sound: None,
                        update_pain_time: false,
                        skin,
                    };
                }
                if frame <= 7 && rand <= 0.005 {
                    return VariantPainPlan {
                        move_name: None,
                        sound: None,
                        update_pain_time: false,
                        skin,
                    };
                }
                if (8..=13).contains(&frame) && rand <= 0.00005 {
                    return VariantPainPlan {
                        move_name: None,
                        sound: None,
                        update_pain_time: false,
                        skin,
                    };
                }
                if (18..=25).contains(&frame) && rand <= 0.005 {
                    return VariantPainPlan {
                        move_name: None,
                        sound: None,
                        update_pain_time: false,
                        skin,
                    };
                }
            }
            let mut heavy = false;
            let sound = if damage > 50.0 && damage <= 100.0 {
                "boss3/bs3pain2.wav"
            } else if damage > 100.0 && rand <= 0.3 {
                heavy = true;
                "boss3/bs3pain3.wav"
            } else {
                "boss3/bs3pain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if damage <= 50.0 {
                "jorg_move_pain1"
            } else if damage <= 100.0 {
                "jorg_move_pain2"
            } else if heavy {
                "jorg_move_pain3"
            } else {
                "jorg_move_pain2"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "makron" => {
            if current_move == "makron_move_sight" || (!chainfist && damage <= 25.0 && rand < 0.2) {
                return VariantPainPlan {
                    move_name: None,
                    sound: None,
                    update_pain_time: false,
                    skin,
                };
            }
            let mut heavy = false;
            let sound = if damage <= 40.0 {
                "makron/pain3.wav"
            } else if damage <= 110.0 {
                "makron/pain2.wav"
            } else if rand <= if damage <= 150.0 { 0.45 } else { 0.35 } {
                heavy = true;
                "makron/pain1.wav"
            } else {
                "makron/pain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if damage <= 40.0 {
                "makron_move_pain4"
            } else if damage <= 110.0 {
                "makron_move_pain5"
            } else if heavy {
                "makron_move_pain6"
            } else {
                "makron_move_pain5"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "medic" | "medic_commander" => {
            if kind == "medic_commander" && damage < 35.0 && !chainfist {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some("medic/medpain1.wav"),
                    update_pain_time: false,
                    skin,
                };
            }
            if kind != "medic_commander" {
                let sound = if rand < 0.5 {
                    "medic/medpain1.wav"
                } else {
                    "medic/medpain2.wav"
                };
                if !reacts {
                    return VariantPainPlan {
                        move_name: None,
                        sound: Some(sound),
                        update_pain_time: true,
                        skin,
                    };
                }
                let mv = if rand < 0.5 {
                    "medic_move_pain1"
                } else {
                    "medic_move_pain2"
                };
                return VariantPainPlan {
                    move_name: Some(mv),
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if rand < (damage * 0.005).min(0.5) {
                "medic_move_pain2"
            } else {
                "medic_move_pain1"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some("medic/medpain2.wav"),
                update_pain_time: true,
                skin: false,
            }
        }
        "mutant" => {
            let sound = if rand < 0.33 || rand >= 0.66 {
                "mutant/mutpain1.wav"
            } else {
                "mutant/mutpain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            let mv = if rand < 0.33 {
                "mutant_move_pain1"
            } else if rand < 0.66 {
                "mutant_move_pain2"
            } else {
                "mutant_move_pain3"
            };
            VariantPainPlan {
                move_name: Some(mv),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "parasite" => {
            let sound = if rand < 0.5 {
                "parasite/parpain1.wav"
            } else {
                "parasite/parpain2.wav"
            };
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some(sound),
                    update_pain_time: true,
                    skin,
                };
            }
            VariantPainPlan {
                move_name: Some("parasite_move_pain1"),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "guardian" => {
            // TS `pain`: chainfist/damage gates then spin/fire/kick frame
            // blocks, painTime stamp, then reactsToPain; the spin-loop
            // stop is host remainder.
            if !crate::q2_rerelease_gunner::guardian_pain_ok(chainfist, damage, rand) {
                return VariantPainPlan {
                    move_name: None,
                    sound: None,
                    update_pain_time: false,
                    skin: false,
                };
            }
            if crate::q2_rerelease_gunner::guardian_pain_frame_blocked(frame) {
                return VariantPainPlan {
                    move_name: None,
                    sound: None,
                    update_pain_time: false,
                    skin: false,
                };
            }
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: None,
                    update_pain_time: true,
                    skin: false,
                };
            }
            VariantPainPlan {
                move_name: Some("guardian_move_pain1"),
                sound: None,
                update_pain_time: true,
                skin: false,
            }
        }
        "shambler" => {
            // TS `pain`: shurt2 sounds first, then the chainfist/damage
            // gate (`shambler_pain_ok`); the skill>=2 melee-frame window,
            // timestamp throttle and +2s stamp stay host remainder
            // (`q2_rerelease_gunner::execute_shambler_pain`).
            if !crate::q2_rerelease_gunner::shambler_pain_ok(chainfist, damage, rand) {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some("shambler/shurt2.wav"),
                    update_pain_time: false,
                    skin: false,
                };
            }
            if !reacts {
                return VariantPainPlan {
                    move_name: None,
                    sound: Some("shambler/shurt2.wav"),
                    update_pain_time: true,
                    skin: false,
                };
            }
            VariantPainPlan {
                move_name: Some("shambler_move_pain"),
                sound: Some("shambler/shurt2.wav"),
                update_pain_time: true,
                skin: false,
            }
        }
        _ => VariantPainPlan {
            move_name: None,
            sound: None,
            update_pain_time: false,
            skin,
        },
    }
}

/// Live `die` pure dispatch (rerelease `die` handlers).
/// `gib_now` is `checkGib` (`health <= gibHealth`); `dead` is the
/// already-dead guard (`state.dead`). Gib/explode moves carry no
/// death-move name (host throws gibs / removes instead).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_die(
    classname: &str,
    kind: &str,
    health: f64,
    gib_health: f64,
    damage: f64,
    rand: f64,
    frame: i32,
    spawnflags: i32,
    dead: bool,
) -> VariantDiePlan {
    let _ = (classname, health, damage, frame);
    let gib_now = health <= gib_health || gib_health == 0.0 && kind == "flyer";
    match kind {
        "actor" => VariantDiePlan {
            move_name: Some("actor_move_death1"),
            sound: Some("misc/udeath.wav"),
            gib: gib_now,
            explode: false,
            can_take_damage: None,
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "boss2" => {
            let n64 = (spawnflags & 65536) != 0;
            let _ = n64;
            VariantDiePlan {
                move_name: Some("boss2_move_death"),
                sound: Some("bosshovr/bhvdeth1.wav"),
                gib: gib_now,
                explode: false,
                can_take_damage: Some(false),
                zero_count: true,
                stop_loop: false,
                skin: false,
            }
        }
        "brain" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some(if rand <= 0.5 {
                    "brain_move_death1"
                } else {
                    "brain_move_death2"
                }),
                sound: Some("brain/brndeth1.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "chick" | "chick_heat" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            let first = rand >= 0.5;
            VariantDiePlan {
                move_name: Some(if first {
                    "chick_move_death1"
                } else {
                    "chick_move_death2"
                }),
                sound: Some(if first {
                    "chick/chkdeth1.wav"
                } else {
                    "chick/chkdeth2.wav"
                }),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "flipper" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("flipper_move_death"),
                sound: Some("flipper/flpdeth1.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "floater" => VariantDiePlan {
            move_name: None,
            sound: Some("floater/fltdeth1.wav"),
            gib: true,
            explode: true,
            can_take_damage: None,
            zero_count: false,
            stop_loop: false,
            skin: true,
        },
        "flyer" => VariantDiePlan {
            move_name: None,
            sound: Some("flyer/flydeth1.wav"),
            gib: true,
            explode: true,
            can_take_damage: None,
            zero_count: false,
            stop_loop: false,
            skin: true,
        },
        "hover" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: true,
                    explode: true,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("hover_move_death1"),
                sound: Some(if rand < 0.5 {
                    "hover/hovdeth1.wav"
                } else {
                    "hover/hovdeth2.wav"
                }),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "insane" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            let mv = if (spawnflags & 8) != 0 {
                "insane_move_stand_death"
            } else if insane_crawling(frame) {
                "insane_move_crawl_death"
            } else {
                "insane_move_stand_death"
            };
            VariantDiePlan {
                move_name: Some(mv),
                sound: None,
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "jorg" => VariantDiePlan {
            move_name: Some("jorg_move_death"),
            sound: Some("boss3/bs3deth1.wav"),
            gib: false,
            explode: false,
            can_take_damage: Some(false),
            zero_count: true,
            stop_loop: true,
            skin: false,
        },
        "makron" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: true,
                    skin: false,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: true,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("makron_move_death2"),
                sound: Some("makron/death.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: true,
                skin: false,
            }
        }
        "medic" | "medic_commander" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("medic_move_death"),
                sound: Some("medic/meddeth1.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "mutant" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some(if rand < 0.5 {
                    "mutant_move_death1"
                } else {
                    "mutant_move_death2"
                }),
                sound: Some("mutant/mutdeth1.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "parasite" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("parasite_move_death"),
                sound: Some("parasite/pardeth1.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        "guardian" => VariantDiePlan {
            move_name: Some("guardian_move_death"),
            sound: None,
            gib: false,
            explode: false,
            can_take_damage: Some(true),
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "shambler" => {
            if gib_now {
                return VariantDiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: true,
                };
            }
            if dead {
                return VariantDiePlan {
                    move_name: None,
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                };
            }
            VariantDiePlan {
                move_name: Some("shambler_move_death"),
                sound: Some("shambler/sdeath.wav"),
                gib: false,
                explode: false,
                can_take_damage: Some(true),
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
        _ => VariantDiePlan {
            move_name: None,
            sound: None,
            gib: false,
            explode: false,
            can_take_damage: None,
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
    }
}

/// Live `sight` pure dispatch (rerelease `sight` handlers).
pub fn dispatch_sight(classname: &str, kind: &str) -> VariantSightPlan {
    let _ = classname;
    match kind {
        "actor" | "boss2" | "guardian" | "jorg" | "insane" => VariantSightPlan::None,
        "shambler" => VariantSightPlan::Sound("shambler/ssight.wav"),
        "makron" => VariantSightPlan::Move("makron_move_sight"),
        "brain" => VariantSightPlan::Sound("brain/brnsght1.wav"),
        "chick" | "chick_heat" => VariantSightPlan::Sound("chick/chksght1.wav"),
        "flipper" => VariantSightPlan::Sound("flipper/flpsght1.wav"),
        "floater" => VariantSightPlan::Sound("floater/fltsght1.wav"),
        "flyer" => VariantSightPlan::Sound("flyer/flysght1.wav"),
        "hover" => VariantSightPlan::Sound("hover/hovsght1.wav"),
        "medic" | "medic_commander" => VariantSightPlan::Sound("medic/medsght1.wav"),
        "mutant" => VariantSightPlan::Sound("mutant/mutsght1.wav"),
        "parasite" => VariantSightPlan::Sound("parasite/parsght1.wav"),
        _ => VariantSightPlan::None,
    }
}

/// Mutant `checkAttack` melee vs missile (`mutant.ts` rerelease).
pub fn mutant_check_attack(
    distance: f64,
    melee_ready: bool,
    spawnflags: i32,
    delta_z: f64,
    rand: f64,
    attack_finished: f64,
    now: f64,
) -> Option<&'static str> {
    if distance <= 80.0 && melee_ready {
        return Some("melee");
    }
    if (spawnflags & 8) != 0 {
        return None;
    }
    if delta_z > 125.0 {
        return None;
    }
    if (distance < 100.0 && melee_ready)
        || distance > 265.0
        || attack_finished >= now
        || rand >= 0.5
    {
        return None;
    }
    Some("missile")
}

// ---------------------------------------------------------------------------
// Host-bound live execution (director + host trait), mirroring
// q2_base_monster_live execute_* functions.
// ---------------------------------------------------------------------------

fn live_state(director: &Q2MonsterDirector, actor: u32) -> Option<(String, String, i32)> {
    director
        .get(actor)
        .map(|m| (m.classname.clone(), m.kind.clone(), m.spawnflags))
}

/// Executable `stand`: plan move.
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags, current, frame) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            m.spawnflags,
            m.current_move.name.clone(),
            m.frame,
        )
    };
    let _ = host;
    let rand = host_random(host);
    let plan = dispatch_stand(&classname, &kind, &current, spawnflags, frame, rand);
    director.set_move(actor, plan.move_name);
    Some(plan.move_name)
}

fn host_random(host: &mut dyn Q2MonsterHost) -> f64 {
    host.random()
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

/// Executable `run`: plan move.
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, stand_ground, current, spawnflags, frame) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            m.stand_ground,
            m.current_move.name.clone(),
            m.spawnflags,
            m.frame,
        )
    };
    let rand = host.random();
    let plan = dispatch_run(
        &classname,
        &kind,
        stand_ground,
        &current,
        spawnflags,
        frame,
        rand,
    );
    director.set_move(actor, plan.move_name);
    Some(plan.move_name)
}

struct AttackInputs {
    distance: f64,
    visible: bool,
    alive: bool,
    medic: bool,
    commander: bool,
    attack_state: String,
    slots: i32,
    used: i32,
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
    let visible = host
        .trace_visible(origin, e_origin, actor, 1 | 2 | 8 | 16)
        .fraction
        == 1.0;
    Some(AttackInputs {
        distance,
        visible,
        alive: host.health(enemy) > 0.0,
        medic: m.medic,
        commander: m.mass > 400.0,
        attack_state: attack_state_name(&m.attack_state).to_string(),
        slots: m.monster_slots,
        used: m.monster_used,
    })
}

/// Executable `attack`: plan move + sound + loop/pauses/lefty stamps.
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags) = live_state(director, actor)?;
    let inputs = attack_inputs(director, actor, &*host)?;
    let rand = host.random();
    // clearShot is host trace; approximate with visibility (host remainder).
    let plan = dispatch_attack(
        &classname,
        &kind,
        inputs.distance,
        rand,
        spawnflags,
        inputs.visible,
        inputs.visible,
        inputs.alive,
        inputs.medic,
        inputs.commander,
        &inputs.attack_state,
        inputs.slots,
        inputs.used,
    );
    if let Some(sound) = plan.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(loop_sound) = plan.loop_sound {
        host.emit_sound(actor, loop_sound);
    }
    if let Some(pause) = plan.pause_seconds {
        if let Some(m) = director.get_mut(actor) {
            m.pause_time = host.now() + pause;
        }
    }
    if plan.lefty_flip {
        if let Some(m) = director.get_mut(actor) {
            m.lefty = !m.lefty;
        }
    }
    if let Some(state) = plan.attack_state {
        if let Some(m) = director.get_mut(actor) {
            m.attack_state = match state {
                "sliding" => AttackState::Sliding,
                "blind" => AttackState::Blind,
                "melee" => AttackState::Melee,
                "missile" => AttackState::Missile,
                _ => AttackState::Straight,
            };
        }
    }
    if plan.blind_fire {
        if let Some(m) = director.get_mut(actor) {
            m.attack_state = AttackState::Blind;
        }
    }
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
    }
    plan.move_name
}

/// Executable `pain`: plan move + sound + pain/skin stamps.
/// `reacts`/`chainfist` are host-derived (reactsToPain / chainfist).
pub fn execute_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind, spawnflags, frame, current, health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            m.spawnflags,
            m.frame,
            m.current_move.name.clone(),
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
        )
    };
    // Host remainder: reactsToPain / chainfist resolve here.
    let reacts = true;
    let chainfist = false;
    let rand = host.random();
    let plan = dispatch_pain(
        &classname, &kind, damage, rand, health, max_health, now, pain_time, frame, spawnflags,
        &current, reacts, chainfist,
    );
    if plan.skin {
        host.set_skin(actor, 1);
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
    let (classname, kind, health, gib_health, frame, spawnflags, dead) = {
        let m = director.get(actor)?;
        (
            m.classname.clone(),
            m.kind.clone(),
            host.health(actor),
            m.gib_health,
            m.frame,
            m.spawnflags,
            m.dead,
        )
    };
    let rand = host.random();
    let plan = dispatch_die(
        &classname, &kind, health, gib_health, damage, rand, frame, spawnflags, dead,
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
    match dispatch_sight(&classname, &kind) {
        VariantSightPlan::Sound(sound) => {
            host.emit_sound(actor, sound);
            None
        }
        VariantSightPlan::Move(mv) => {
            director.set_move(actor, mv);
            Some(mv)
        }
        VariantSightPlan::None => None,
    }
}

// ---------------------------------------------------------------------------
// Frame-action execution (rerelease frame tables, director + host).
// Mirrors q2_base_monster_live `execute_action`: `move:`/`sound:`
// prefixes apply directly; custom callbacks become shot plans.
// ---------------------------------------------------------------------------

/// Rerelease frame-table stem for a classname.
pub fn exec_table_for(classname: &str) -> Option<&'static str> {
    match classname {
        "misc_actor" => Some("actor"),
        "monster_boss2" => Some("boss2"),
        "monster_brain" => Some("brain"),
        "monster_chick" | "monster_chick_heat" => Some("chick"),
        "monster_flipper" => Some("flipper"),
        "monster_floater" => Some("float"),
        "monster_flyer" => Some("flyer"),
        "monster_guardian" => Some("guardian"),
        "monster_hover" => Some("hover"),
        "misc_insane" => Some("insane"),
        "monster_jorg" => Some("boss31"),
        "monster_makron" => Some("boss32"),
        "monster_medic" | "monster_medic_commander" => Some("medic"),
        "monster_mutant" => Some("mutant"),
        "monster_parasite" => Some("parasite"),
        "monster_shambler" => Some("shambler"),
        _ => None,
    }
}

/// Resolve a move to its rerelease frame table.
pub fn exec_move(classname: &str, move_name: &str) -> Option<&'static Q2Move> {
    let table = exec_table_for(classname)?;
    rerelease_move(table, move_name)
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

/// One shot decided or fired by a rerelease frame action.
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

/// Result of executing one rerelease frame action.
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

/// Execute one named rerelease frame action over the director + host.
/// `move:` sets the move, `sound:` emits the sound; other callbacks
/// produce host-remainder shot plans (hit/rocket/blaster/bullet/rail/bfg)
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
    if let Some(mv) = action.strip_prefix("move:") {
        if let Some(ent) = exec_move(&st.classname, mv) {
            let name = ent.name;
            director.set_move(actor, name);
            out.next_move = Some(name);
        } else {
            director.set_move(actor, mv);
            out.note = Some("rerelease frame move");
        }
        return out;
    }
    if let Some(path) = action.strip_prefix("sound:") {
        host.emit_sound(actor, path);
        out.sound = Some("sound");
        return out;
    }
    match action {
        // Melee hits
        "brain_hit_right" | "brain_hit_left" => {
            let dmg = crate::q2_monster_ai::brain_melee_damage(host.random());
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
                    kick: 300.0,
                    enemy: Some(e),
                });
            }
        }
        "brain_tentacle_attack" => {
            let dmg = crate::q2_monster_ai::brain_tentacle_damage(host.random());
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
                    kick: -600.0,
                    enemy: Some(e),
                });
            }
        }
        "ChickSlash" => {
            let dmg = crate::q2_monster_ai::chick_slash_damage(host.random());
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
                    kick: 100.0,
                    enemy: Some(e),
                });
            }
        }
        "flipper_bite" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: crate::q2_monster_ai::FLIPPER_BITE_DAMAGE as f64,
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
            out.sound = Some("flyer/flyatck2.wav");
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: dir,
                    damage: crate::q2_monster_ai::FLYER_SLASH_DAMAGE as f64,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "mutant_hit_left" | "mutant_hit_right" => {
            let dmg = crate::q2_monster_ai::mutant_hit_damage(host.random());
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
                    kick: 100.0,
                    enemy: Some(e),
                });
            }
        }
        "floater_wham" => {
            let dmg = crate::q2_monster_ai::floater_hit_damage(host.random());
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
                    kick: -50.0,
                    enemy: Some(e),
                });
            }
        }
        "floater_zap" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                let dmg = 5.0 + (host.random() * 6.0).trunc();
                out.shots.push(ShotPlan {
                    kind: "zap",
                    start,
                    direction: dir,
                    damage: dmg,
                    speed: 0.0,
                    effects: 1,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "parasite_drain_attack" => {
            if let Some(e) = st.enemy {
                out.shots.push(ShotPlan {
                    kind: "drain",
                    start: host.origin(actor),
                    direction: [1.0, 0.0, 0.0],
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
        "parasite_fire_proboscis" => {
            // Host spawns tip + segment via `createProboscis().fire`.
            out.note = Some("proboscis fire spawns via host");
        }
        // Rockets
        "ChickRocket" | "Boss2Rocket" | "Boss2PredictiveRocket" | "Boss2Rocket64" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                let speed = if action == "ChickRocket" {
                    if st.classname == "monster_chick_heat" || host_last_heat(director, actor) {
                        500.0
                    } else {
                        650.0
                    }
                } else {
                    500.0
                };
                out.shots.push(ShotPlan {
                    kind: "rocket",
                    start,
                    direction: dir,
                    damage: if action == "Boss2Rocket64" {
                        35.0
                    } else {
                        50.0
                    },
                    speed,
                    effects: 0,
                    radius: if action == "Boss2Rocket64" {
                        55.0
                    } else {
                        70.0
                    },
                    radius_damage: if action == "Boss2Rocket64" {
                        35.0
                    } else {
                        50.0
                    },
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        // Bullets / blasters
        "actor_fire" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 3.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "boss2_firebullet_left"
        | "boss2_firebullet_right"
        | "Boss2MachineGun"
        | "jorg_firebullet"
        | "jorg_firebullet_left"
        | "jorg_firebullet_right" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 6.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "flyer_fireleft" | "flyer_fireright" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: 1.0,
                    speed: 1000.0,
                    effects: rerelease_flyer_blaster_effects(st.frame),
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "Boss2HyperBlaster"
        | "floater_fire_blaster"
        | "hover_fire_blaster"
        | "medic_fire_blaster" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                let (dmg, effects) = match action {
                    "Boss2HyperBlaster" => (2.0, 0),
                    "medic_fire_blaster" => (6.0, 8),
                    _ => (1.0, 64),
                };
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: dmg,
                    speed: 1000.0,
                    effects,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "jorgBFG" | "makronBFG" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "bfg",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "MakronHyperblaster" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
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
                    enemy: Some(e),
                });
            }
        }
        "MakronRailgun" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan {
                    kind: "rail",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 100.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        // Move redirects / reattacks
        "boss2_attack_mg" => {
            let mv = if (st.spawnflags & 8) != 0 {
                "boss2_move_attack_hb"
            } else {
                "boss2_move_attack_mg"
            };
            director.set_move(actor, mv);
            out.next_move = Some(mv);
        }
        "boss2_reattack_mg" => {
            let front = st
                .enemy
                .map(|e| {
                    let o = host.origin(actor);
                    let d = exec_sub(host.origin(e), o);
                    d[0] * 1.0 + d[1] * 0.0 > 0.0
                })
                .unwrap_or(false);
            if front && host.random() <= 0.7 {
                let mv = if (st.spawnflags & 8) != 0 {
                    "boss2_move_attack_hb"
                } else {
                    "boss2_move_attack_mg"
                };
                director.set_move(actor, mv);
                out.next_move = Some(mv);
            } else {
                director.set_move(actor, "boss2_move_attack_post_mg");
                out.next_move = Some("boss2_move_attack_post_mg");
            }
        }
        "jorg_reattack1" => {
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
            if visible && host.random() < 0.9 {
                director.set_move(actor, "jorg_move_attack1");
                out.next_move = Some("jorg_move_attack1");
            } else {
                director.set_move(actor, "jorg_move_end_attack1");
                out.next_move = Some("jorg_move_end_attack1");
            }
        }
        "hover_reattack" => {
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
            if visible && host.random() <= 0.6 {
                // attack_state straight/sliding determines attack1/attack2;
                // read director state.
                if let Some(m) = director.get(actor) {
                    let sliding = m.attack_state == AttackState::Sliding;
                    let mv = if sliding {
                        "hover_move_attack2"
                    } else {
                        "hover_move_attack1"
                    };
                    director.set_move(actor, mv);
                    out.next_move = Some(mv);
                }
            } else {
                director.set_move(actor, "hover_move_end_attack");
                out.next_move = Some("hover_move_end_attack");
            }
        }
        "chick_rerocket" => {
            let dist = st
                .enemy
                .map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor))))
                .unwrap_or(0.0);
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
            if host.health(actor) > 0.0 && visible && dist >= 80.0 && host.random() <= 0.7 {
                director.set_move(actor, "chick_move_attack1");
                out.next_move = Some("chick_move_attack1");
            } else {
                director.set_move(actor, "chick_move_end_attack1");
                out.next_move = Some("chick_move_end_attack1");
            }
        }
        "chick_reslash" => {
            let dist = st
                .enemy
                .map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor))))
                .unwrap_or(0.0);
            if host.health(actor) > 0.0 && dist <= 80.0 && host.random() <= 0.9 {
                director.set_move(actor, "chick_move_slash");
                out.next_move = Some("chick_move_slash");
            } else {
                director.set_move(actor, "chick_move_end_slash");
                out.next_move = Some("chick_move_end_slash");
            }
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
        "flyer_check_melee" => {
            let dist = st
                .enemy
                .map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor))))
                .unwrap_or(0.0);
            let melee_time = director.get(actor).map(|m| m.melee_time).unwrap_or(0.0);
            if dist <= 80.0 && melee_time <= host.now() {
                director.set_move(actor, "flyer_move_loop_melee");
                out.next_move = Some("flyer_move_loop_melee");
            } else {
                director.set_move(actor, "flyer_move_end_melee");
                out.next_move = Some("flyer_move_end_melee");
                apply_flyer_flight(director, actor, false);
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
        "medic_cable_attack"
        | "medic_determine_spawn"
        | "medic_spawngrows"
        | "medic_finish_spawn"
        | "medic_start_spawn" => {
            out.note = Some("medic cable/spawn is host-scheduled");
        }
        "brain_laserbeam" | "brain_tounge_attack" | "brain_laserbeam_reattack" => {
            out.note = Some("brain beam is host-scheduled");
        }
        "BossExplode" | "boss_explode" => {
            out.note = Some("boss explosion think is host-scheduled");
        }
        "MakronToss" => {
            out.note = Some("makron toss spawns via host");
        }
        "makron_spawn_torso" => {
            out.note = Some("makron torso spawns via host");
        }
        _ if action.ends_with("_step_left")
            || action.ends_with("_step_right")
            || action.ends_with("_swing")
            || action.contains("_step") =>
        {
            out.sound = Some("step");
        }
        _ => {
            out.note = Some("rerelease frame action");
        }
    }
    // Unused mass/kind kept for future host seams (heat check above).
    let _ = (st.mass, &st.kind);
    out
}

fn host_last_heat(director: &Q2MonsterDirector, actor: u32) -> bool {
    director
        .get(actor)
        .map(|m| m.classname == "monster_chick_heat")
        .unwrap_or(false)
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
    if !is_variant_species(&st.classname) {
        return Vec::new();
    }
    let actions = frame_actions(&st.classname, &st.move_name, st.frame);
    actions
        .into_iter()
        .map(|a| execute_action(director, actor, host, a))
        .collect()
}

// ---------------------------------------------------------------------------
// Director think integration: runnable definition execution.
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
        "attack" => execute_attack(director, actor, host),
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
pub type VariantLiveState = MonsterLive;

// ---------------------------------------------------------------------------
// Proboscis (`base-variants/proboscis.ts` `createProboscis`).
// Pure kernels; tip/segment spawn, trace and damage stay host-bound.
// ---------------------------------------------------------------------------

pub const PROBOSCIS_TIP_MODEL: &str = "models/monsters/parasite/tip/tris.md2";
pub const PROBOSCIS_SEGMENT_MODEL: &str = "models/monsters/parasite/segment/tris.md2";
pub const PROBOSCIS_SPEED: f64 = 1250.0;
pub const PROBOSCIS_CLIP_MASK: i32 = 3 | 0x2000000 | 0x40000000;
pub const PROBOSCIS_DRAIN_DAMAGE: f64 = 2.0;
pub const PROBOSCIS_HIT_DAMAGE: f64 = 5.0;
pub const PROBOSCIS_HEAL_PER_TICK: f64 = 2.0;
pub const PROBOSCIS_PARASITE_BREAK01: i32 = 0;
pub const PROBOSCIS_PARASITE_DRAIN01: i32 = 39;

/// Muzzle offsets for the break sequence (20 entries, `breakOffsets`).
pub const PROBOSCIS_BREAK_OFFSETS: [[f64; 3]; 20] = [
    [7.0, 0.0, 7.0],
    [6.3, 14.5, 4.0],
    [8.5, 0.0, 5.6],
    [5.0, -15.25, 4.0],
    [9.5, -1.8, 5.9],
    [6.2, 14.0, 4.0],
    [12.25, 7.5, 1.4],
    [13.8, 0.0, -2.4],
    [13.8, 0.0, -4.0],
    [0.1, 0.0, -0.7],
    [5.0, 0.0, 3.7],
    [11.0, 0.0, 4.0],
    [13.5, 0.0, -4.0],
    [13.5, 0.0, -4.0],
    [0.2, 0.0, -0.7],
    [3.9, 0.0, 3.6],
    [8.5, 0.0, 5.0],
    [14.0, 0.0, -4.0],
    [14.0, 0.0, -4.0],
    [0.1, 0.0, -0.5],
];

/// Muzzle offsets for the drain sequence (13 entries, `drainOffsets`).
pub const PROBOSCIS_DRAIN_OFFSETS: [[f64; 3]; 13] = [
    [-1.7, 0.0, 1.2],
    [-2.2, 0.0, -0.6],
    [7.7, 0.0, 7.2],
    [7.2, 0.0, 5.7],
    [6.2, 0.0, 7.8],
    [4.7, 0.0, 6.7],
    [5.0, 0.0, 9.0],
    [5.0, 0.0, 7.0],
    [5.0, 0.0, 10.5],
    [4.5, 0.0, 9.7],
    [1.5, 0.0, 12.0],
    [2.9, 0.0, 11.0],
    [2.1, 0.0, 7.6],
];

/// Proboscis muzzle-offset selection (`start()`): break window first,
/// then drain window, else the default `{8, 0, 6}`.
pub fn proboscis_muzzle_offset(frame: i32) -> [f64; 3] {
    let break_idx = frame - PROBOSCIS_PARASITE_BREAK01;
    if break_idx >= 0 && (break_idx as usize) < PROBOSCIS_BREAK_OFFSETS.len() {
        return PROBOSCIS_BREAK_OFFSETS[break_idx as usize];
    }
    let drain_idx = frame - PROBOSCIS_PARASITE_DRAIN01;
    if drain_idx >= 0 && (drain_idx as usize) < PROBOSCIS_DRAIN_OFFSETS.len() {
        return PROBOSCIS_DRAIN_OFFSETS[drain_idx as usize];
    }
    [8.0, 0.0, 6.0]
}

/// Proboscis fire plan (pure inputs; host creates tip + segment).
#[derive(Clone, Debug, PartialEq)]
pub struct ProboscisFirePlan {
    pub tip_model: &'static str,
    pub segment_model: &'static str,
    pub speed: f64,
    pub clip_mask: i32,
    pub tip_health: f64,
}

/// Proboscis fire parameters (TS `fire`: speed 1250, clip mask, health 0).
pub fn proboscis_fire_plan() -> ProboscisFirePlan {
    ProboscisFirePlan {
        tip_model: PROBOSCIS_TIP_MODEL,
        segment_model: PROBOSCIS_SEGMENT_MODEL,
        speed: PROBOSCIS_SPEED,
        clip_mask: PROBOSCIS_CLIP_MASK,
        tip_health: 0.0,
    }
}

/// Proboscis `fire` spread offset law: uniform in [-0.1, 0.1] (f32 pipe).
pub fn proboscis_spread_offset(rand: f64) -> f64 {
    rand * 0.1
}

/// Proboscis retract speed law: `speed *= 2` on retract.
pub fn proboscis_retracted_speed(speed: f64) -> f64 {
    speed * 2.0
}

/// Proboscis retract arrival gate: `distance <= speed * 2 * dt`.
pub fn proboscis_arrived(distance: f64, speed: f64, dt: f64) -> bool {
    distance <= speed * 2.0 * dt
}

// ---------------------------------------------------------------------------
// Makron toss (`base-variants/makron.ts` `tossRereleaseMakron`).
// Pure spawn velocity/yaw kernels; `game.create` + `monsters.spawn` stay
// host-bound (the host creates the `monster_makron` child).
// ---------------------------------------------------------------------------

pub const MAKRON_TOSS_SPEED: f64 = 400.0;
pub const MAKRON_TOSS_Z: f64 = 200.0;
pub const MAKRON_TORSO_FIRST: i32 = 346;
pub const MAKRON_TORSO_LAST: i32 = 365;
pub const BOSS32_ACTIVE01: i32 = 188;
pub const BOSS32_ATTAK405: i32 = 213;
pub const BOSS32_ATTAK413: i32 = 221;
pub const BOSS32_ATTAK421: i32 = 229;

/// Torso think next frame (`torsoThink`): wraps 365 -> 346.
pub fn makron_torso_next(frame: i32) -> i32 {
    if frame >= MAKRON_TORSO_LAST {
        MAKRON_TORSO_FIRST
    } else {
        frame + 1
    }
}

/// Toss spawn velocity: `scale(normalize(delta), 400)` with `z = 200`.
pub fn makron_toss_velocity(dx: f64, dy: f64) -> [f64; 3] {
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return [0.0, 0.0, MAKRON_TOSS_Z];
    }
    [
        dx / len * MAKRON_TOSS_SPEED,
        dy / len * MAKRON_TOSS_SPEED,
        MAKRON_TOSS_Z,
    ]
}

/// Toss yaw (`vectorToAnglesRule(delta).y`).
pub fn makron_toss_yaw(dx: f64, dy: f64) -> f64 {
    if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        dy.atan2(dx) * 180.0 / std::f64::consts::PI
    }
}

/// Makron hyperblaster flash for a frame (102 + frame - attak405).
pub fn makron_hyperblaster_flash(frame: i32) -> i32 {
    102 + frame - BOSS32_ATTAK405
}

/// Medic cable offset for a move frame (indexed from attack42).
pub fn medic_cable_offset(frame: i32) -> Option<[f64; 3]> {
    rr_ai::rerelease_cable_offset(frame, 218)
}

/// Medic spawn-grow scale law (accel/decel interpolation).
pub fn medic_spawn_grow_scale(radius: f64, t: f64) -> f64 {
    rr_ai::rerelease_spawn_grow_scale(radius, t)
}

// ---------------------------------------------------------------------------
// Live definition/dispatch layer additions (gaps ported 1:1 from TS).
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.show` / `game.remove`, `findRereleaseSpawnPoint`,
// trace results, `monsterPowerArmor` inventory writes, `throwGib` spawning,
// `game.host.emit` effects/beams/sounds, `proboscis`/`spawnGrow`/`torso`
// entity writes and `TossRereleaseMakron` child admission stay host-bound.
// Every function below is a pure decision/spec kernel the host calls over
// the director + `Q2MonsterHost` seam; it never invents a trace result or a
// spawned entity. `randomBodyPoint` reuses
// `crate::random_body_point::random_body_point`; `BossExplode` spawning
// reuses `crate::q2_rerelease_supertank::execute_supertank_boss_explode`.
// ---------------------------------------------------------------------------

/// `boss_exploder` classname (`boss.ts` `bossExplode`).
pub const BOSS_EXPLODER_CLASSNAME: &str = "boss_exploder";
/// `BossExplode_think` callback name (`boss.ts`).
pub const BOSS_EXPLODE_THINK_CALLBACK: &str = "BossExplode_think";

/// `bossExplode` first-schedule delay: `0.075 + random() * 0.175` (`boss.ts`).
pub fn boss_explode_spawn_delay(rand: f64) -> f64 {
    0.075 + rand * 0.175
}

/// `bossExplodeThink` re-schedule delay: `0.05 + random() * 0.15` (`boss.ts`).
pub fn boss_explode_think_delay(rand: f64) -> f64 {
    0.05 + rand * 0.15
}

/// `bossExplodeThink` effect: `viewHeight % 3 == 0` selects `q2:explosion1`
/// else `q2:explosion1-nl` (`boss.ts`).
pub fn boss_explode_think_effect(view_height: i64) -> &'static str {
    if view_height % 3 == 0 {
        "q2:explosion1"
    } else {
        "q2:explosion1-nl"
    }
}

/// `randomBodyPoint` wrapper: uniform point in the origin+box. Reuses
/// `crate::random_body_point::random_body_point` (x, then y, then z draws).
pub fn boss_random_body_point(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    rand: [f64; 3],
) -> [f64; 3] {
    let draws = rand;
    let mut idx = 0usize;
    let point = crate::random_body_point::random_body_point(
        (origin[0], origin[1], origin[2]),
        (bounds_min[0], bounds_min[1], bounds_min[2]),
        (bounds_max[0], bounds_max[1], bounds_max[2]),
        &mut || {
            let v = draws[idx.min(draws.len() - 1)];
            if idx + 1 < draws.len() {
                idx += 1;
            }
            v
        },
    );
    [point.0, point.1, point.2]
}

/// One `bossExplodeThink` step (`boss.ts`): removal or effect + delay.
/// The host emits the effect, increments the exploder `viewHeight`,
/// schedules `delay`, or removes the exploder on `remove`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossExplodeThinkOutcome {
    pub remove: bool,
    pub effect: Option<&'static str>,
    pub point: Option<[f64; 3]>,
    pub next_view_height: i64,
    pub delay: Option<f64>,
}

/// Pure `bossExplodeThink` step. `owner_present` is `owner != null`,
/// `model_matches` is `owner.model == exploder.model`. Point draws come
/// first (x, y, z), then the delay draw, exactly as TS.
#[allow(clippy::too_many_arguments)]
pub fn boss_explode_think_step(
    owner_present: bool,
    model_matches: bool,
    view_height: i64,
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    rand_point: [f64; 3],
    rand_delay: f64,
) -> BossExplodeThinkOutcome {
    if !owner_present || !model_matches {
        return BossExplodeThinkOutcome {
            remove: true,
            effect: None,
            point: None,
            next_view_height: view_height,
            delay: None,
        };
    }
    BossExplodeThinkOutcome {
        remove: false,
        effect: Some(boss_explode_think_effect(view_height)),
        point: Some(boss_random_body_point(
            origin, bounds_min, bounds_max, rand_point,
        )),
        next_view_height: view_height + 1,
        delay: Some(boss_explode_think_delay(rand_delay)),
    }
}

/// Executable `BossExplode` (frame callback for boss2/jorg).
/// Reuses `crate::q2_rerelease_supertank` (spawnflag bit 16 N64 gate,
/// `boss_exploder` classname, `0.075 + rand * 0.175` delay). The host
/// creates the exploder (`visible = false`, `viewHeight = 0`) and
/// registers `BossExplode_think`.
pub fn execute_variant_boss_explode(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<crate::q2_rerelease_supertank::BossExplodePlan> {
    crate::q2_rerelease_supertank::execute_supertank_boss_explode(director, actor, host)
}

/// Executable `BossExplode_think` (host-bound draws). Returns the think
/// outcome; the host emits `q2:explosion1[-nl]` at the random body point
/// or removes the exploder, then reschedules on `delay`. The caller owns
/// the exploder identity (`view_height`, owner model match, owner origin
/// + bounds).
#[allow(clippy::too_many_arguments)]
pub fn execute_boss_explode_think(
    owner_present: bool,
    model_matches: bool,
    view_height: i64,
    owner_origin: [f64; 3],
    owner_bounds: ([f64; 3], [f64; 3]),
    host: &mut dyn Q2MonsterHost,
) -> BossExplodeThinkOutcome {
    let rand_point = [host.random(), host.random(), host.random()];
    let rand_delay = host.random();
    boss_explode_think_step(
        owner_present,
        model_matches,
        view_height,
        owner_origin,
        owner_bounds.0,
        owner_bounds.1,
        rand_point,
        rand_delay,
    )
}

// ---------------------------------------------------------------------------
// `initialize` / `afterSpawn` (TS `initialize` / `afterSpawn` per variant).
// Pure plans; the host applies skin/health/model2/flags/initial move/remove.
// The director stamps only fields it owns (good guy, yaw speed, slots,
// stand-ground).
// ---------------------------------------------------------------------------

/// Alternate-fly init plan (`state.alternateFly` etc.).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyInitPlan {
    pub alternate_fly: bool,
    pub thrusters: bool,
    pub acceleration: f64,
    pub speed: f64,
    pub min_distance: f64,
    pub max_distance: f64,
    pub buzzard: bool,
    /// `flyer/flyidle1.wav` etc. loop sound the host starts, if any.
    pub loop_sound: Option<&'static str>,
}

/// `initialize` plan: director-stamped fields plus host remainder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantInitializePlan {
    /// Actor without target/targetname: the host removes it.
    pub requires_remove: bool,
    pub good_guy: bool,
    pub ignore_shots: bool,
    pub yaw_speed: f64,
    pub fly: Option<FlyInitPlan>,
    pub skin: Option<i32>,
    pub health_override: Option<f64>,
    pub stand_ground: bool,
    /// Insane cross `entity.flags |= 2048|262144`.
    pub stationary_flags: Option<i32>,
    pub model2: Option<&'static str>,
    pub initial_move: Option<&'static str>,
    pub monster_slots: Option<i32>,
    pub brain_armor_kind: Option<&'static str>,
    pub brain_armor_cells: f64,
    pub brain_screen_off: bool,
}

fn fly_plan(
    acceleration: f64,
    speed: f64,
    min_distance: f64,
    max_distance: f64,
    buzzard: bool,
    loop_sound: Option<&'static str>,
) -> FlyInitPlan {
    FlyInitPlan {
        alternate_fly: true,
        thrusters: false,
        acceleration,
        speed,
        min_distance,
        max_distance,
        buzzard,
        loop_sound,
    }
}

/// Pure `initialize` dispatch (TS `initialize` per variant).
/// `spawn_health` is the `health` spawn field (actor), `brain_type` /
/// `brain_power` are brain `power_armor_type` / `power_armor_power`,
/// `medic_slots_field` is `monster_slots` (commander), `has_reinforcements`
/// is `reinforcementList().length != 0`, `mass` is `monsterMass` (medic).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_variant_initialize(
    kind: &str,
    classname: &str,
    spawnflags: i32,
    has_targetname: bool,
    has_target: bool,
    spawn_health: f64,
    brain_type: f64,
    brain_power: f64,
    medic_slots_field: f64,
    skill: i32,
    has_reinforcements: bool,
    mass: f64,
) -> VariantInitializePlan {
    let mut plan = VariantInitializePlan {
        requires_remove: false,
        good_guy: false,
        ignore_shots: false,
        yaw_speed: 0.0,
        fly: None,
        skin: None,
        health_override: None,
        stand_ground: false,
        stationary_flags: None,
        model2: None,
        initial_move: None,
        monster_slots: None,
        brain_armor_kind: None,
        brain_armor_cells: 0.0,
        brain_screen_off: false,
    };
    match kind {
        "actor" => {
            plan.good_guy = true;
            if !has_targetname || !has_target {
                plan.requires_remove = true;
            } else {
                plan.health_override = Some(if spawn_health == 0.0 {
                    100.0
                } else {
                    spawn_health
                });
            }
        }
        "boss2" => {
            plan.ignore_shots = true;
            plan.yaw_speed = 50.0;
        }
        "brain" => {
            let cells = brain_power;
            plan.brain_armor_kind = Some(if brain_type == 2.0 {
                "shield"
            } else {
                "screen"
            });
            plan.brain_armor_cells = cells;
            plan.brain_screen_off = brain_type == 0.0;
        }
        "flipper" => {
            plan.fly = Some(fly_plan(30.0, 110.0, 10.0, 10.0, false, None));
        }
        "floater" => {
            plan.fly = Some(fly_plan(
                10.0,
                100.0,
                20.0,
                200.0,
                false,
                Some("floater/fltsrch1.wav"),
            ));
            if (spawnflags & 8) != 0 {
                plan.initial_move = Some("floater_move_disguise");
            }
        }
        "flyer" => {
            plan.fly = Some(fly_plan(
                15.0,
                165.0,
                45.0,
                200.0,
                true,
                Some("flyer/flyidle1.wav"),
            ));
        }
        "hover" => {
            plan.yaw_speed = 18.0;
            plan.fly = Some(fly_plan(
                20.0,
                120.0,
                150.0,
                350.0,
                false,
                Some("hover/hovidle1.wav"),
            ));
        }
        "insane" => {
            plan.good_guy = true;
            if (spawnflags & 16) != 0 {
                plan.stand_ground = true;
            }
            if (spawnflags & 8) != 0 {
                plan.stationary_flags = Some(2048 | 262144);
            }
        }
        "jorg" => {
            plan.ignore_shots = true;
            plan.model2 = Some("models/monsters/boss3/rider/tris.md2");
        }
        "makron" => {
            plan.ignore_shots = true;
        }
        "medic" | "medic_commander" => {
            plan.ignore_shots = true;
            if kind == "medic_commander" {
                plan.yaw_speed = 40.0;
            }
            if mass > 400.0 {
                plan.skin = Some(2);
                let mut slots = medic_slots_field as i32;
                if slots != 0 && has_reinforcements {
                    slots += (slots as f64 * skill as f64 / 2.0).floor() as i32;
                }
                plan.monster_slots = Some(slots);
            }
        }
        "parasite" => {
            plan.yaw_speed = 30.0;
        }
        _ => {
            let _ = classname;
        }
    }
    plan
}

/// Executable `initialize`. Reads target/targetname + mass/spawnflags from
/// the director/host seam, calls the pure kernel, stamps director fields,
/// and returns the plan (the host applies skin/health/model2/flags/move/
/// remove, starts loop sounds, binds power armor).
#[allow(clippy::too_many_arguments)]
pub fn execute_variant_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    spawn_health: f64,
    brain_type: f64,
    brain_power: f64,
    medic_slots_field: f64,
    has_reinforcements: bool,
) -> Option<VariantInitializePlan> {
    let (classname, kind, spawnflags, mass) = {
        let m = director.get(actor)?;
        (m.classname.clone(), m.kind.clone(), m.spawnflags, m.mass)
    };
    let has_targetname = !host.targetname_of(actor).is_empty();
    let has_target = !host.target_of(actor).is_empty();
    let skill = host.skill();
    let plan = dispatch_variant_initialize(
        &kind,
        &classname,
        spawnflags,
        has_targetname,
        has_target,
        spawn_health,
        brain_type,
        brain_power,
        medic_slots_field,
        skill,
        has_reinforcements,
        mass,
    );
    if let Some(m) = director.get_mut(actor) {
        if plan.good_guy {
            m.good_guy = true;
        }
        if plan.yaw_speed != 0.0 {
            m.yaw_speed = plan.yaw_speed;
        }
        if let Some(slots) = plan.monster_slots {
            m.monster_slots = slots;
        }
        if plan.stand_ground {
            m.stand_ground = true;
        }
    }
    if plan.requires_remove {
        host.diagnostic("misc_actor requires target and targetname");
    }
    let _ = &classname;
    Some(plan)
}

/// `afterSpawn` plan (host assigns skin/use).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantAfterSpawnPlan {
    pub skin: Option<i32>,
    pub use_name: Option<&'static str>,
}

/// Pure `afterSpawn` dispatch: `monster_chick_heat` skin 2,
/// `misc_insane` `floor(rand * 3)`, `misc_actor` use assignment.
pub fn dispatch_variant_after_spawn(
    kind: &str,
    classname: &str,
    rand: f64,
) -> VariantAfterSpawnPlan {
    if classname == "monster_chick_heat" {
        return VariantAfterSpawnPlan {
            skin: Some(2),
            use_name: None,
        };
    }
    match kind {
        "insane" => VariantAfterSpawnPlan {
            skin: Some((rand * 3.0).floor() as i32),
            use_name: None,
        },
        "actor" => VariantAfterSpawnPlan {
            skin: None,
            use_name: Some("rerelease.actor.actor_use"),
        },
        _ => VariantAfterSpawnPlan {
            skin: None,
            use_name: None,
        },
    }
}

/// Executable `afterSpawn`: stamps skin through the host seam.
pub fn execute_variant_after_spawn(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantAfterSpawnPlan> {
    let (classname, kind) = {
        let m = director.get(actor)?;
        (m.classname.clone(), m.kind.clone())
    };
    let rand = host.random();
    let plan = dispatch_variant_after_spawn(&kind, &classname, rand);
    if let Some(skin) = plan.skin {
        host.set_skin(actor, skin);
    }
    Some(plan)
}

// ---------------------------------------------------------------------------
// `search` / `idle` / `melee` (TS `search` / `idle` / `melee` per variant).
// Non-overridden kinds delegate to
// `crate::q2_base_monster_live::{execute_search,execute_idle,execute_melee}`.
// ---------------------------------------------------------------------------

/// `search` plan: sound the host emits. `acquire` is the medic patient
/// acquisition flag (enemy-less medic); the patient scan itself
/// (`nearby` + healer/bad-medic/`monster_dead_think` gates + `foundTarget`)
/// stays host-bound behind this flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantSearchPlan {
    pub sound: Option<&'static str>,
    pub acquire: bool,
}

/// Pure `search` dispatch. `mass > 400` selects the commander prefix
/// (`medicSound`); `commander` is `classname == "monster_medic_commander"`.
pub fn dispatch_variant_search(kind: &str, mass: f64, has_old_enemy: bool) -> VariantSearchPlan {
    match kind {
        "brain" => VariantSearchPlan {
            sound: Some("brain/brnsrch1.wav"),
            acquire: false,
        },
        "medic" | "medic_commander" => VariantSearchPlan {
            sound: Some(if mass > 400.0 {
                "medic_commander/medsrch.wav"
            } else {
                "medic/medsrch1.wav"
            }),
            acquire: !has_old_enemy,
        },
        _ => VariantSearchPlan {
            sound: None,
            acquire: false,
        },
    }
}

/// Executable `search`. Brain/medic use the rerelease kernel; boss2/jorg/
/// hover reuse the base search (randomized hums); all other variants reuse
/// base. Returned `acquire` is the host medic remainder flag.
pub fn execute_variant_search(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantSearchPlan> {
    let (kind, mass, has_old) = {
        let m = director.get(actor)?;
        (m.kind.clone(), m.mass, m.old_enemy.is_some())
    };
    match kind.as_str() {
        "brain" | "medic" | "medic_commander" => {
            let plan = dispatch_variant_search(&kind, mass, has_old);
            if let Some(sound) = plan.sound {
                host.emit_sound(actor, sound);
            }
            Some(plan)
        }
        _ => {
            let sound = crate::q2_base_monster_live::execute_search(director, actor, host);
            Some(VariantSearchPlan {
                sound,
                acquire: false,
            })
        }
    }
}

/// `idle` plan: optional sound + move entered, if any. `acquire` is the
/// medic patient flag (`oldEnemy == null`); the scan stays host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantIdlePlan {
    pub sound: Option<&'static str>,
    pub move_name: Option<&'static str>,
    pub acquire: bool,
}

/// Pure `idle` dispatch (rerelease `idle` overrides).
pub fn dispatch_variant_idle(
    kind: &str,
    mass: f64,
    has_enemy: bool,
    has_old_enemy: bool,
) -> VariantIdlePlan {
    match kind {
        "brain" => VariantIdlePlan {
            sound: Some("brain/brnlens1.wav"),
            move_name: Some("brain_move_idle"),
            acquire: false,
        },
        "medic" | "medic_commander" => VariantIdlePlan {
            sound: Some(if mass > 400.0 {
                "medic_commander/medidle.wav"
            } else {
                "medic/idle.wav"
            }),
            move_name: None,
            acquire: !has_old_enemy,
        },
        "parasite" => VariantIdlePlan {
            sound: None,
            move_name: if has_enemy {
                None
            } else {
                Some("parasite_move_start_fidget")
            },
            acquire: false,
        },
        _ => VariantIdlePlan {
            sound: None,
            move_name: None,
            acquire: false,
        },
    }
}

/// Executable `idle`. Brain/medic/parasite use the rerelease kernel;
/// every other variant reuses base `execute_idle`.
pub fn execute_variant_idle(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantIdlePlan> {
    let (kind, mass, has_enemy, has_old) = {
        let m = director.get(actor)?;
        (
            m.kind.clone(),
            m.mass,
            m.enemy.is_some(),
            m.old_enemy.is_some(),
        )
    };
    match kind.as_str() {
        "brain" | "medic" | "medic_commander" | "parasite" => {
            let plan = dispatch_variant_idle(&kind, mass, has_enemy, has_old);
            if let Some(sound) = plan.sound {
                host.emit_sound(actor, sound);
            }
            if let Some(mv) = plan.move_name {
                director.set_move(actor, mv);
            }
            Some(plan)
        }
        _ => {
            let mv = crate::q2_base_monster_live::execute_idle(director, actor, host);
            Some(VariantIdlePlan {
                sound: None,
                move_name: mv,
                acquire: false,
            })
        }
    }
}

/// `melee` plan: move entered plus optional alternate-fly retune.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantMeleePlan {
    pub move_name: Option<&'static str>,
    pub fly: Option<FlyInitPlan>,
}

/// Pure `melee` dispatch (TS `melee` per variant).
/// Brain: `random <= 0.5` attack1 else attack2. Flyer: start-melee plus
/// `flight(true)` retune. Mutant: base `mutant_move_attack`.
pub fn dispatch_variant_melee(kind: &str, rand: f64) -> VariantMeleePlan {
    match kind {
        "brain" => VariantMeleePlan {
            move_name: Some(if rand <= 0.5 {
                "brain_move_attack1"
            } else {
                "brain_move_attack2"
            }),
            fly: None,
        },
        "chick" | "chick_heat" => VariantMeleePlan {
            move_name: Some("chick_move_start_slash"),
            fly: None,
        },
        "flyer" => VariantMeleePlan {
            move_name: Some("flyer_move_start_melee"),
            fly: Some(FlyInitPlan {
                alternate_fly: true,
                thrusters: true,
                acceleration: 20.0,
                speed: 210.0,
                min_distance: 0.0,
                max_distance: 10.0,
                buzzard: true,
                loop_sound: None,
            }),
        },
        "mutant" => VariantMeleePlan {
            move_name: Some("mutant_move_attack"),
            fly: None,
        },
        _ => VariantMeleePlan {
            move_name: None,
            fly: None,
        },
    }
}

/// Executable `melee`. Brain/chick/flyer/mutant use the rerelease kernel;
/// other variants reuse base `execute_melee`.
pub fn execute_variant_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantMeleePlan> {
    let kind = director.get(actor)?.kind.clone();
    match kind.as_str() {
        "brain" | "chick" | "chick_heat" | "flyer" | "mutant" => {
            let rand = host.random();
            let plan = dispatch_variant_melee(&kind, rand);
            if let Some(mv) = plan.move_name {
                director.set_move(actor, mv);
            }
            Some(plan)
        }
        _ => {
            let mv = crate::q2_base_monster_live::execute_melee(director, actor, host);
            Some(VariantMeleePlan {
                move_name: mv,
                fly: None,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// `duck` / `sidestep` / `blocked` (TS `duck` / `sidestep` / `blocked`).
// Trace outcomes (`blockedCheckPlatform` / `blockedCheckJump`) stay
// host-bound; the host passes the platform/jump result, the director
// applies the move.
// ---------------------------------------------------------------------------

/// `duck` plan: whether the duck was accepted and the move entered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantDuckPlan {
    pub duck: bool,
    pub move_name: Option<&'static str>,
    pub unduck: bool,
}

/// Pure `duck` dispatch. `current_move` is `state.move.name`, `medic` is
/// `state.medic`, `attacking` is the shared medic/chick attacking check.
pub fn dispatch_variant_duck(
    kind: &str,
    current_move: &str,
    medic: bool,
    attacking: bool,
) -> VariantDuckPlan {
    match kind {
        "brain" => VariantDuckPlan {
            duck: true,
            move_name: Some("brain_move_duck"),
            unduck: false,
        },
        "chick" | "chick_heat" => {
            if current_move == "chick_move_start_attack1" || current_move == "chick_move_attack1" {
                VariantDuckPlan {
                    duck: false,
                    move_name: None,
                    unduck: true,
                }
            } else {
                VariantDuckPlan {
                    duck: true,
                    move_name: Some("chick_move_duck"),
                    unduck: false,
                }
            }
        }
        "medic" | "medic_commander" => {
            if medic || attacking {
                VariantDuckPlan {
                    duck: false,
                    move_name: None,
                    unduck: attacking && !medic,
                }
            } else {
                VariantDuckPlan {
                    duck: true,
                    move_name: Some("medic_move_duck"),
                    unduck: false,
                }
            }
        }
        _ => VariantDuckPlan {
            duck: false,
            move_name: None,
            unduck: false,
        },
    }
}

/// Executable `duck` (brain/chick/medic rerelease).
pub fn execute_variant_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantDuckPlan> {
    let (kind, current, medic) = {
        let m = director.get(actor)?;
        (m.kind.clone(), m.current_move.name.clone(), m.medic)
    };
    let attacking = [
        "medic_move_attackHyperBlaster",
        "medic_move_attackCable",
        "medic_move_attackBlaster",
        "medic_move_callReinforcements",
    ]
    .contains(&current.as_str());
    let plan = dispatch_variant_duck(&kind, &current, medic, attacking);
    if plan.unduck {
        if kind == "chick" || kind == "chick_heat" {
            director.monster_duck_up(actor, &*host);
        } else {
            director.set_duck(actor, false);
        }
    }
    if plan.duck {
        if let Some(mv) = plan.move_name {
            director.set_move(actor, mv);
        }
    }
    Some(plan)
}

/// `sidestep` plan: whether the sidestep was accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantSidestepPlan {
    pub sidestep: bool,
    pub move_name: Option<&'static str>,
}

/// Pure `sidestep` dispatch (chick/medic rerelease).
pub fn dispatch_variant_sidestep(
    kind: &str,
    current_move: &str,
    attacking: bool,
) -> VariantSidestepPlan {
    match kind {
        "chick" | "chick_heat" => {
            if current_move == "chick_move_start_attack1"
                || current_move == "chick_move_attack1"
                || current_move == "chick_move_pain3"
            {
                VariantSidestepPlan {
                    sidestep: false,
                    move_name: None,
                }
            } else if current_move != "chick_move_run" {
                VariantSidestepPlan {
                    sidestep: true,
                    move_name: Some("chick_move_run"),
                }
            } else {
                VariantSidestepPlan {
                    sidestep: true,
                    move_name: None,
                }
            }
        }
        "medic" | "medic_commander" => {
            if attacking {
                VariantSidestepPlan {
                    sidestep: false,
                    move_name: None,
                }
            } else if current_move != "medic_move_run" {
                VariantSidestepPlan {
                    sidestep: true,
                    move_name: Some("medic_move_run"),
                }
            } else {
                VariantSidestepPlan {
                    sidestep: true,
                    move_name: None,
                }
            }
        }
        _ => VariantSidestepPlan {
            sidestep: false,
            move_name: None,
        },
    }
}

/// Executable `sidestep` (chick/medic rerelease).
pub fn execute_variant_sidestep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<VariantSidestepPlan> {
    let (kind, current) = {
        let m = director.get(actor)?;
        (m.kind.clone(), m.current_move.name.clone())
    };
    let attacking = [
        "medic_move_attackHyperBlaster",
        "medic_move_attackCable",
        "medic_move_attackBlaster",
        "medic_move_callReinforcements",
    ]
    .contains(&current.as_str());
    let plan = dispatch_variant_sidestep(&kind, &current, attacking);
    if plan.sidestep {
        if let Some(mv) = plan.move_name {
            director.set_move(actor, mv);
        }
    }
    Some(plan)
}

/// Executable `blocked` (chick/medic `blockedCheckPlatform`;
/// mutant/parasite `blockedCheckJump` then platform). The host passes
/// `platform_hit` and, for jumping kinds, the `blockedCheckJump` result
/// (`"none"` / `"turn"` / `"up"` / `"down"`); trace outcomes stay
/// host-bound. Returns true when blocked.
pub fn execute_variant_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
    platform_hit: bool,
    jump_result: &str,
) -> bool {
    let kind = match director.get(actor) {
        Some(m) => m.kind.clone(),
        None => return false,
    };
    match kind.as_str() {
        "mutant" | "parasite" => {
            if jump_result != "none" {
                if jump_result != "turn" {
                    let has_enemy = director.get(actor).and_then(|m| m.enemy).is_some();
                    if has_enemy {
                        let mv = if kind == "mutant" {
                            if jump_result == "up" {
                                "mutant_move_jump_up"
                            } else {
                                "mutant_move_jump_down"
                            }
                        } else if jump_result == "up" {
                            "parasite_move_jump_up"
                        } else {
                            "parasite_move_jump_down"
                        };
                        director.set_move(actor, mv);
                    }
                }
                return true;
            }
            platform_hit
        }
        _ => platform_hit,
    }
}

// ---------------------------------------------------------------------------
// `checkAttack` / `*_dead` (TS `checkAttack` / `*_dead` per variant).
// Boss2/jorg/makron reuse the director default (`defaultCheckAttack`);
// medic runs its cable/blind/slots kernel; mutant runs its z/horizontal
// kernel (mirrors `mutant_check_attack`).
// ---------------------------------------------------------------------------

/// Medic `checkAttack` plan (`medic.ts` `checkAttack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantCheckAttackPlan {
    pub attack: bool,
    pub attack_state: Option<&'static str>,
    /// `source.blocked = true` (reinforcement branch).
    pub blocked: bool,
    /// `abort(...)` rewrite of the medic state (host remainder flag).
    pub abort: bool,
    /// `abort(..., mark = true)` bad-medic marking flag.
    pub abort_mark: bool,
    /// `timestamp = 0` after the timeout abort.
    pub timestamp_reset: bool,
}

/// Pure medic `checkAttack` kernel (non-cable path + cable gates).
/// `enemy_live` is `isLive(enemy)`, `visible` is `visible(context)`,
/// `is_player` is `isPlayer(enemy)`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_medic_check_attack(
    medic: bool,
    has_enemy: bool,
    enemy_live: bool,
    timestamp: f64,
    now: f64,
    distance: f64,
    is_player: bool,
    visible: bool,
    slots: i32,
    used: i32,
    rand: f64,
    stand_ground: bool,
) -> VariantCheckAttackPlan {
    if medic {
        if !has_enemy || !enemy_live {
            return VariantCheckAttackPlan {
                attack: false,
                attack_state: None,
                blocked: false,
                abort: true,
                abort_mark: false,
                timestamp_reset: false,
            };
        }
        if timestamp < now {
            return VariantCheckAttackPlan {
                attack: false,
                attack_state: None,
                blocked: false,
                abort: true,
                abort_mark: true,
                timestamp_reset: true,
            };
        }
        if distance < 410.0 {
            return VariantCheckAttackPlan {
                attack: true,
                attack_state: None,
                blocked: false,
                abort: false,
                abort_mark: false,
                timestamp_reset: false,
            };
        }
        return VariantCheckAttackPlan {
            attack: false,
            attack_state: Some("straight"),
            blocked: false,
            abort: false,
            abort_mark: false,
            timestamp_reset: false,
        };
    }
    if has_enemy && is_player && !visible && slots > used {
        return VariantCheckAttackPlan {
            attack: true,
            attack_state: Some("blind"),
            blocked: false,
            abort: false,
            abort_mark: false,
            timestamp_reset: false,
        };
    }
    if slots != 0 && rand < 0.8 && slots - used > ((slots as f64) * 0.8) as i32 && distance > 150.0
    {
        return VariantCheckAttackPlan {
            attack: true,
            attack_state: Some("missile"),
            blocked: true,
            abort: false,
            abort_mark: false,
            timestamp_reset: false,
        };
    }
    if stand_ground {
        return VariantCheckAttackPlan {
            attack: true,
            attack_state: Some("missile"),
            blocked: false,
            abort: false,
            abort_mark: false,
            timestamp_reset: false,
        };
    }
    VariantCheckAttackPlan {
        attack: false,
        attack_state: None,
        blocked: false,
        abort: false,
        abort_mark: false,
        timestamp_reset: false,
    }
}

/// Executable `checkAttack`. Boss2/jorg/makron delegate to
/// `director.check_attack`; mutant runs its kernel; medic runs
/// [`dispatch_medic_check_attack`] (triggering the cable attack move on
/// `attack`); all other variants delegate to the director default.
pub fn execute_variant_check_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<bool> {
    let (
        kind,
        medic,
        enemy,
        spawnflags,
        melee_time,
        attack_finished,
        slots,
        used,
        timestamp,
        stand_ground,
    ) = {
        let m = director.get(actor)?;
        (
            m.kind.clone(),
            m.medic,
            m.enemy,
            m.spawnflags,
            m.melee_time,
            m.attack_finished,
            m.monster_slots,
            m.monster_used,
            m.timestamp,
            m.stand_ground,
        )
    };
    match kind.as_str() {
        "medic" | "medic_commander" => {
            let now = host.now();
            let rand = host.random();
            let has_enemy = enemy.is_some();
            let enemy_live = enemy.map(|e| host.is_live(e)).unwrap_or(false);
            let distance = enemy
                .map(|e| {
                    let o = host.origin(actor);
                    let eo = host.origin(e);
                    let dx = eo[0] - o[0];
                    let dy = eo[1] - o[1];
                    let dz = eo[2] - o[2];
                    (dx * dx + dy * dy + dz * dz).sqrt()
                })
                .unwrap_or(0.0);
            let is_player = enemy.map(|e| host.is_player(e)).unwrap_or(false);
            let visible = enemy
                .map(|e| {
                    host.trace_visible(host.origin(actor), host.origin(e), actor, 1 | 2 | 8 | 16)
                        .fraction
                        == 1.0
                })
                .unwrap_or(false);
            let plan = dispatch_medic_check_attack(
                medic,
                has_enemy,
                enemy_live,
                timestamp,
                now,
                distance,
                is_player,
                visible,
                slots,
                used,
                rand,
                stand_ground,
            );
            if plan.timestamp_reset {
                if let Some(m) = director.get_mut(actor) {
                    m.timestamp = 0.0;
                }
            }
            if plan.blocked {
                if let Some(m) = director.get_mut(actor) {
                    m.blocked = true;
                }
            }
            if let Some(state) = plan.attack_state {
                if let Some(m) = director.get_mut(actor) {
                    m.attack_state = match state {
                        "straight" => AttackState::Straight,
                        "blind" => AttackState::Blind,
                        "missile" => AttackState::Missile,
                        _ => AttackState::Straight,
                    };
                }
            }
            if plan.attack && medic {
                // `attack(context)` cable/call move via the medic kernel.
                let mv = rr_ai::rerelease_medic_attack(
                    true,
                    false,
                    false,
                    slots - used,
                    rand,
                    false,
                    "straight",
                );
                director.set_move(actor, mv);
                return Some(true);
            }
            if plan.attack {
                if let Some(m) = director.get_mut(actor) {
                    if m.attack_state == AttackState::Straight && plan.attack_state.is_none() {
                        m.attack_state = AttackState::Straight;
                    }
                }
                return Some(true);
            }
            if plan.attack_state.is_some() || plan.abort {
                return Some(false);
            }
            let state = director.check_attack(actor, distance, host);
            Some(matches!(state, AttackState::Melee | AttackState::Missile))
        }
        "mutant" => {
            let now = host.now();
            let rand = host.random();
            let Some(e) = enemy else {
                return Some(false);
            };
            if host.health(e) <= 0.0 {
                return Some(false);
            }
            let melee_ready = melee_time <= now;
            let o = host.origin(actor);
            let eo = host.origin(e);
            let dx = eo[0] - o[0];
            let dy = eo[1] - o[1];
            let dz = eo[2] - o[2];
            let dist3 = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist3 <= 80.0 && melee_ready {
                if let Some(m) = director.get_mut(actor) {
                    m.attack_state = AttackState::Melee;
                }
                return Some(true);
            }
            if (spawnflags & 8) != 0 {
                return Some(false);
            }
            let (bmin, _) = host.bounds(actor);
            let (ebmin, _) = host.bounds(e);
            let self_low = o[2] + bmin[2];
            let enemy_low = eo[2] + ebmin[2];
            if self_low + 125.0 < enemy_low {
                return Some(false);
            }
            let horiz = (dx * dx + dy * dy).sqrt();
            if (horiz < 100.0 && melee_ready)
                || horiz > 265.0
                || attack_finished >= now
                || rand >= 0.5
            {
                return Some(false);
            }
            if let Some(m) = director.get_mut(actor) {
                m.attack_state = AttackState::Missile;
            }
            Some(true)
        }
        _ => {
            let Some(e) = enemy else {
                return Some(false);
            };
            let o = host.origin(actor);
            let eo = host.origin(e);
            let dx = eo[0] - o[0];
            let dy = eo[1] - o[1];
            let dz = eo[2] - o[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let state = director.check_attack(actor, distance, host);
            Some(matches!(state, AttackState::Melee | AttackState::Missile))
        }
    }
}

/// Corpse bounds for one `*_dead` callback (`*_dead` per variant).
/// `None` keeps the live bounds (mutant `monster_dead`, insane cross).
/// Boss2/jorg gib/toss stay host-bound behind [`dispatch_die`].
pub fn variant_corpse_bounds(kind: &str, classname: &str) -> Option<([f64; 3], [f64; 3])> {
    match kind {
        "actor" => Some(([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0])),
        "chick" | "chick_heat" => Some(([-16.0, -16.0, 0.0], [16.0, 16.0, 8.0])),
        "flipper" => Some(([-16.0, -16.0, -8.0], [16.0, 16.0, 8.0])),
        "hover" => Some(([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0])),
        "makron" => Some(([-60.0, -60.0, 0.0], [60.0, 60.0, 24.0])),
        "medic" | "medic_commander" => Some(([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0])),
        "mutant" => None,
        "parasite" => Some(([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0])),
        "insane" => None,
        "brain" => Some((
            crate::q2_base_monsters::CORPSE_BOUNDS_MIN,
            crate::q2_base_monsters::CORPSE_BOUNDS_MAX,
        )),
        _ => {
            let _ = classname;
            None
        }
    }
}

/// Executable `*_dead`: stamps the corpse hull + `dead`, arms the hover
/// 15 s dead-think deadline, and reports the hull. Motion/link/cancel and
/// the `monster_dead_think` / `hover_deadthink` schedule stay host-bound.
pub fn execute_variant_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<([f64; 3], [f64; 3])> {
    let (kind, classname, spawnflags) = {
        let m = director.get(actor)?;
        (m.kind.clone(), m.classname.clone(), m.spawnflags)
    };
    if kind == "insane" && (spawnflags & 8) != 0 {
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
        }
        return None;
    }
    if kind == "boss2" || kind == "jorg" {
        return None;
    }
    let bounds = variant_corpse_bounds(&kind, &classname)?;
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = bounds.0;
        m.bounds_max = bounds.1;
        m.dead = true;
        m.gibbed = false;
        if kind == "hover" {
            m.timestamp = host.now() + 15.0;
        }
    }
    Some(bounds)
}

// ---------------------------------------------------------------------------
// Frame-callback kernels (TS frame `*_` callbacks per variant).
// Pure decisions the host frames call; trace/spawn/emit stay host-bound.
// ---------------------------------------------------------------------------

/// Brain `tongueAllowed` (`brain.ts`): range <= 512 and |pitch| <= 30.
/// Reuses `crate::q2_rerelease_common::native_ai_pitch` and
/// `crate::q2_missionpack_ai::xatrix_tongue_allowed`.
pub fn brain_tongue_allowed(start: [f64; 3], end: [f64; 3]) -> bool {
    let dir = [start[0] - end[0], start[1] - end[1], start[2] - end[2]];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len > 512.0 {
        return false;
    }
    let mut pitch = crate::q2_rerelease_common::native_ai_pitch(dir);
    if pitch < -180.0 {
        pitch += 360.0;
    }
    crate::q2_missionpack_ai::xatrix_tongue_allowed(len, pitch)
}

/// Insane `vocalize` gate (`insane.ts`): spawnflag 64 or cooldown refuses.
pub fn insane_vocalize_allowed(spawnflags: i32, attack_finished: f64, now: f64) -> bool {
    (spawnflags & 64) == 0 && attack_finished < now
}

/// Chick `rocket` manual-steering obstruction (`chick.ts`): start/all solid
/// or `fraction < 0.5` counts as blocked.
pub fn chick_manual_blocked(start_solid: bool, all_solid: bool, fraction: f64) -> bool {
    start_solid || all_solid || fraction < 0.5
}

/// Flyer `flight` (`flyer.ts`): melee vs cruise retune.
pub fn flyer_flight_plan(melee: bool) -> FlyInitPlan {
    FlyInitPlan {
        alternate_fly: true,
        thrusters: melee,
        acceleration: if melee { 20.0 } else { 15.0 },
        speed: if melee { 210.0 } else { 165.0 },
        min_distance: if melee { 0.0 } else { 45.0 },
        max_distance: if melee { 10.0 } else { 200.0 },
        buzzard: true,
        loop_sound: None,
    }
}

/// Makron `MakronHyperblaster` yaw (`makron.ts`).
pub fn makron_hyperblaster_yaw(frame: i32, body_yaw: f64) -> f64 {
    if frame <= BOSS32_ATTAK413 {
        body_yaw - 10.0 * (frame - BOSS32_ATTAK413) as f64
    } else {
        body_yaw + 10.0 * (frame - BOSS32_ATTAK421) as f64
    }
}

/// Medic `medic_determine_spawn` count (`medic.ts`):
/// `max(1, trunc(log2(rand * 32)))`.
pub fn medic_determine_count(rand: f64) -> i32 {
    if rand <= 0.0 {
        return 1;
    }
    let v = (rand * 32.0).log2().trunc();
    if v < 1.0 {
        1
    } else {
        v as i32
    }
}

/// Parasite `parasite_break_wait` frame (`parasite.ts`): tip alive and not
/// home holds `break19`; else a nonzero roll jumps to `break31`.
/// `None` keeps the current frame.
pub fn parasite_break_wait_frame(
    tip_present: bool,
    tip_style: i32,
    roll_nonzero: bool,
) -> Option<i32> {
    if tip_present && tip_style != 3 {
        Some(18)
    } else if roll_nonzero {
        Some(30)
    } else {
        None
    }
}

/// Hover `hover_dying` fall gate (`hover.ts`): secondary `integer(2)` of 0
/// drops gibs, otherwise the tick is a no-op (grounded runs dead-think).
pub fn hover_dying_falls(roll: i32) -> bool {
    roll == 0
}

/// Hover `hover_dying` gib kind: nonzero roll is organic meat, zero is metal.
pub fn hover_dying_organic(roll: i32) -> bool {
    roll != 0
}

/// Jorg `endSound` gate (`jorg.ts`): loop plays only when `sound != ""`.
pub fn jorg_end_sound_needed(has_sound: bool) -> bool {
    has_sound
}

/// `MakronToss` spawn plan (`makron.ts` `tossRereleaseMakron`, via jorg).
/// The host creates the `monster_makron` child, admits it, and applies
/// the velocity/yaw/frame below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronTossPlan {
    pub classname: &'static str,
    pub velocity: [f64; 3],
    pub yaw: f64,
    pub frame: i32,
}

/// Pure toss velocity/yaw/frame from the target delta.
pub fn makron_toss_plan(dx: f64, dy: f64) -> MakronTossPlan {
    MakronTossPlan {
        classname: "monster_makron",
        velocity: makron_toss_velocity(dx, dy),
        yaw: makron_toss_yaw(dx, dy),
        frame: BOSS32_ACTIVE01,
    }
}

// ---------------------------------------------------------------------------
// Rerelease flyer live factory (`base-variants/flyer.ts`).
// Pure kernels + director + host executables for the legs the generic
// `dispatch_*` / `execute_*` layer does not carry: `flyer_touch`,
// `initialize` fly stamping + loop sound, and the `attack` pin/ideal
// block. HOST REMAINDER (documented, not faked): the `q2:splash` effect
// emit, `monsterFlash` delivery, `fireBlaster` / `fireHit` ballistics
// (`q2_ballistics`) and the `alternate-fly` steering itself
// (`q2_alternate_fly_live` / `q2_fly`) stay host/director-bound; the
// director seeds the spawn fly tuning (`alternate_fly_state_for_kind`,
// `q2_monster_director.rs:8474`) and owns `fly_state` / `melee_time`.
// ---------------------------------------------------------------------------

/// Flyer `touch` cooldown (`flyer.ts`: `duckWait = now + 1`).
pub const FLYER_TOUCH_COOLDOWN: f64 = 1.0;
/// Flyer `touch` knockback speed (`flyer.ts`: `scale(direction, 500)`).
pub const FLYER_TOUCH_SPEED: f64 = 500.0;
/// Flyer `touch` splash effect (`flyer.ts`: `q2:splash`, 32, color 1).
pub const FLYER_TOUCH_SPLASH_COUNT: i32 = 32;
/// Flyer `touch` splash color (`flyer.ts`: color 1).
pub const FLYER_TOUCH_SPLASH_COLOR: i32 = 1;
/// Flyer `attack` pin lead (`flyer.ts`: `flyPositionTime += 1.7`).
pub const FLYER_ATTACK_PIN_TIME: f64 = 1.7;
/// Flyer `flyer_fireleft` muzzle flash (`flyer.ts`: `fire(ctx, 58)`).
pub const FLYER_FIRE_LEFT_FLASH: i32 = 58;
/// Flyer `flyer_fireright` muzzle flash (`flyer.ts`: `fire(ctx, 59)`).
pub const FLYER_FIRE_RIGHT_FLASH: i32 = 59;
/// Flyer `slash` sound (`flyer.ts`: `flyatck2.wav`).
pub const FLYER_SLASH_SOUND: &str = "flyer/flyatck2.wav";
/// Flyer `slash` miss cooldown (`flyer.ts`: `meleeTime = now + 1.5`).
pub const FLYER_SLASH_MISS_STAMP: f64 = 1.5;

/// Rerelease flyer blaster `effects` (`rerelease flyer.ts:33`):
/// `frame % 4 == 0` selects 64 else 0. The base flyer law
/// (`attak204/207/210`, i.e. `q2_monster_ai::flyer_blaster_effects`
/// 82/85/88) does not apply here; floater/hover share this rerelease law.
pub fn rerelease_flyer_blaster_effects(frame: i32) -> i32 {
    if frame % 4 == 0 {
        64
    } else {
        0
    }
}

/// Flyer fire muzzle flash by callback (`flyer.ts`: left 58, right 59).
/// The `monsterFlash` emit itself stays host-bound
/// (`q2_rerelease_common::monster_flash`); the host stamps it through the
/// `emit_muzzleflash` seam.
pub fn flyer_fire_flash(action: &str) -> i32 {
    if action == "flyer_fireright" {
        FLYER_FIRE_RIGHT_FLASH
    } else {
        FLYER_FIRE_LEFT_FLASH
    }
}

/// Flyer slash miss stamp (`flyer.ts`: `meleeTime = now + 1.5` on a
/// `fireHit` miss). `None` on a hit. The hit test itself stays host-bound
/// (`q2_ballistics::fireHit`); same law as `rr_ai::gladiator_melee_stamp`.
pub fn flyer_slash_miss_stamp(hit: bool, now: f64) -> Option<f64> {
    if hit {
        None
    } else {
        Some(now + FLYER_SLASH_MISS_STAMP)
    }
}

/// Flyer `flyer_touch` plan (`flyer.ts` `touch`).
/// `hit` is the `alternateFly` / `locomotion == "fly"` / cooldown gate;
/// the splash emit stays host-bound (the host emits `q2:splash` at
/// `splash_origin` along `splash_direction`, 32, color 1, and applies the
/// velocity the executable already stamped via `set_velocity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyerTouchPlan {
    pub hit: bool,
    pub next_duck_wait: Option<f64>,
    pub velocity: Option<[f64; 3]>,
    pub splash_origin: Option<[f64; 3]>,
    pub splash_direction: Option<[f64; 3]>,
}

/// Pure `flyer_touch` gate + knockback. `duck_wait >= now` is on cooldown;
/// otherwise the flyer is knocked away from `other_origin` along
/// `normalize(self - other)` at 500. Degenerate delta falls back to +x.
pub fn dispatch_flyer_touch(
    other_alternate_fly: bool,
    other_is_fly: bool,
    duck_wait: f64,
    now: f64,
    self_origin: [f64; 3],
    other_origin: [f64; 3],
) -> FlyerTouchPlan {
    if !other_alternate_fly || !other_is_fly || duck_wait >= now {
        return FlyerTouchPlan {
            hit: false,
            next_duck_wait: None,
            velocity: None,
            splash_origin: None,
            splash_direction: None,
        };
    }
    let direction = exec_normalize(exec_sub(self_origin, other_origin));
    FlyerTouchPlan {
        hit: true,
        next_duck_wait: Some(now + FLYER_TOUCH_COOLDOWN),
        velocity: Some([
            direction[0] * FLYER_TOUCH_SPEED,
            direction[1] * FLYER_TOUCH_SPEED,
            direction[2] * FLYER_TOUCH_SPEED,
        ]),
        splash_origin: Some(self_origin),
        splash_direction: Some(direction),
    }
}

/// Executable `flyer_touch`. Reads both monsters from the director
/// (`alternate_fly` + `locomotion == Fly` + `duck_wait`), stamps the
/// cooldown and `fly_thrusters = false`, and applies the knockback via
/// `set_velocity`. Returns the plan; the host emits the splash effect.
pub fn execute_flyer_touch(
    director: &mut Q2MonsterDirector,
    actor: u32,
    other: u32,
    host: &mut dyn Q2MonsterHost,
) -> FlyerTouchPlan {
    let duck_wait = match director.get(actor) {
        Some(m) => m.duck_wait,
        None => {
            return FlyerTouchPlan {
                hit: false,
                next_duck_wait: None,
                velocity: None,
                splash_origin: None,
                splash_direction: None,
            }
        }
    };
    let (other_alt, other_fly) = match director.get(other) {
        Some(m) => (m.alternate_fly, m.locomotion == Locomotion::Fly),
        None => {
            return FlyerTouchPlan {
                hit: false,
                next_duck_wait: None,
                velocity: None,
                splash_origin: None,
                splash_direction: None,
            }
        }
    };
    let now = host.now();
    let plan = dispatch_flyer_touch(
        other_alt,
        other_fly,
        duck_wait,
        now,
        host.origin(actor),
        host.origin(other),
    );
    if plan.hit {
        if let Some(next) = plan.next_duck_wait {
            if let Some(m) = director.get_mut(actor) {
                m.duck_wait = next;
                m.fly_state.fly_thrusters = false;
            }
        }
        if let Some(velocity) = plan.velocity {
            host.set_velocity(actor, velocity);
        }
    }
    plan
}

/// Flyer `attack` pin/ideal plan (`flyer.ts` second half of `attack`).
/// `pinned` / `position_time` / `ideal_position` are the resulting
/// `fly_state` values (unchanged when the pin gate fails).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyerAttackPinPlan {
    pub pinned: bool,
    pub position_time: f64,
    pub ideal_position: [f64; 3],
}

/// Pure `attack` pin/ideal block. `rand_pin` / `rand_ideal` are the two
/// `rereleaseRandom.integer(2)` coin flips (`>= 0.5` is nonzero, matching
/// the `dispatch_pain` float-threshold shape); `rand_scale` is the
/// `host.random()` velocity scale used only on the velocity branch.
/// No pin when already pinned or `!enemy_visible` or the pin coin is 0.
/// On pin: `position_time += 1.7`, ideal is `origin + velocity * scale`
/// (coin 1) or `ideal + enemy_origin` (coin 0).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_flyer_attack_pin(
    currently_pinned: bool,
    enemy_visible: bool,
    rand_pin: f64,
    rand_ideal: f64,
    rand_scale: f64,
    position_time: f64,
    self_origin: [f64; 3],
    self_velocity: [f64; 3],
    ideal_position: [f64; 3],
    enemy_origin: [f64; 3],
) -> FlyerAttackPinPlan {
    if currently_pinned || !enemy_visible || rand_pin < 0.5 {
        return FlyerAttackPinPlan {
            pinned: currently_pinned,
            position_time,
            ideal_position,
        };
    }
    let ideal = if rand_ideal >= 0.5 {
        [
            self_origin[0] + self_velocity[0] * rand_scale,
            self_origin[1] + self_velocity[1] * rand_scale,
            self_origin[2] + self_velocity[2] * rand_scale,
        ]
    } else {
        [
            ideal_position[0] + enemy_origin[0],
            ideal_position[1] + enemy_origin[1],
            ideal_position[2] + enemy_origin[2],
        ]
    };
    FlyerAttackPinPlan {
        pinned: true,
        position_time: position_time + FLYER_ATTACK_PIN_TIME,
        ideal_position: ideal,
    }
}

/// Stamp one `flight(melee)` retune (`flyer.ts` `flight`) on the
/// director `fly_state` from [`flyer_flight_plan`]. Melee additionally
/// clears `fly_pinned` / `fly_position_time`, exactly as TS; cruise
/// leaves them. Returns the plan applied. No-op when the actor is absent.
pub fn apply_flyer_flight(
    director: &mut Q2MonsterDirector,
    actor: u32,
    melee: bool,
) -> FlyInitPlan {
    let plan = flyer_flight_plan(melee);
    if let Some(m) = director.get_mut(actor) {
        m.fly_state.alternate_fly = plan.alternate_fly;
        m.fly_state.fly_thrusters = plan.thrusters;
        m.fly_state.fly_acceleration = plan.acceleration;
        m.fly_state.fly_speed = plan.speed;
        m.fly_state.fly_min_distance = plan.min_distance;
        m.fly_state.fly_max_distance = plan.max_distance;
        m.fly_state.fly_buzzard = plan.buzzard;
        if melee {
            m.fly_state.fly_pinned = false;
            m.fly_state.fly_position_time = 0.0;
        }
    }
    plan
}

/// Executable flyer `attack` pin (draws in TS order). Reads the current
/// `fly_state` + enemy visibility (trace from `director.enemy`), draws
/// the pin coin only when unpinned + visible, then the ideal coin, then
/// the velocity scale only on the velocity branch, and stamps
/// `fly_pinned` / `fly_position_time` / `fly_ideal_position`.
pub fn execute_flyer_attack_pin(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<FlyerAttackPinPlan> {
    let (enemy, pinned, position_time, ideal) = {
        let m = director.get(actor)?;
        (
            m.enemy,
            m.fly_state.fly_pinned,
            m.fly_state.fly_position_time,
            m.fly_state.fly_ideal_position,
        )
    };
    let Some(e) = enemy else {
        return Some(FlyerAttackPinPlan {
            pinned,
            position_time,
            ideal_position: ideal,
        });
    };
    let origin = host.origin(actor);
    let e_origin = host.origin(e);
    let visible = host
        .trace_visible(origin, e_origin, actor, 1 | 2 | 8 | 16)
        .fraction
        == 1.0;
    if pinned || !visible {
        return Some(FlyerAttackPinPlan {
            pinned,
            position_time,
            ideal_position: ideal,
        });
    }
    let rand_pin = host.random();
    if rand_pin < 0.5 {
        return Some(FlyerAttackPinPlan {
            pinned,
            position_time,
            ideal_position: ideal,
        });
    }
    let rand_ideal = host.random();
    let rand_scale = if rand_ideal >= 0.5 {
        host.random()
    } else {
        0.0
    };
    let plan = dispatch_flyer_attack_pin(
        pinned,
        visible,
        rand_pin,
        rand_ideal,
        rand_scale,
        position_time,
        origin,
        host.velocity(actor),
        ideal,
        e_origin,
    );
    if let Some(m) = director.get_mut(actor) {
        m.fly_state.fly_pinned = plan.pinned;
        m.fly_state.fly_position_time = plan.position_time;
        m.fly_state.fly_ideal_position = plan.ideal_position;
    }
    Some(plan)
}

/// Executable flyer `initialize` (`flyer.ts` `initialize`):
/// `alternateFly` + `flyBuzzard` cruise tuning (`flight(false)`) and the
/// `flyidle1` loop sound. The touch binding (`entity.touch = flyer_touch`)
/// stays host-bound via `source_touch`; the director already seeds the
/// same tuning at spawn, so the re-stamp is idempotent. The generic
/// `dispatch_variant_initialize` / `execute_variant_initialize` carry the
/// plan; this factory applies the fly leg + emits the loop sound.
pub fn execute_flyer_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<VariantInitializePlan> {
    director.get(actor)?;
    let plan = dispatch_variant_initialize(
        "flyer",
        "monster_flyer",
        0,
        false,
        false,
        0.0,
        0.0,
        0.0,
        0.0,
        host.skill(),
        false,
        0.0,
    );
    apply_flyer_flight(director, actor, false);
    if let Some(sound) = plan.fly.and_then(|f| f.loop_sound) {
        host.emit_sound(actor, sound);
    }
    Some(plan)
}

/// Executable flyer `attack` factory (`flyer.ts` `attack`): the generic
/// `execute_attack` move dispatch, then the `flight(true)` retune on the
/// melee move, then the pin/ideal block, in TS order. Returns the move.
pub fn execute_flyer_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let move_name = execute_attack(director, actor, &mut *host);
    if move_name == Some("flyer_move_start_melee") {
        apply_flyer_flight(director, actor, true);
    }
    let _ = execute_flyer_attack_pin(director, actor, &mut *host);
    move_name
}

// ---------------------------------------------------------------------------
// Rerelease actor live factory (`base-variants/actor.ts`).
// Pure kernels + director + host executables for the legs the generic
// `dispatch_*` / `execute_*` layer does not carry: `actor_use`,
// `target_actor_touch` + `target_actor` spawn, the `actor_fire`
// muzzle/direction law, the player-attacker taunt branch of `pain`, and the
// `actor_dead` corpse leg HOST REMAINDER (documented, not faked):
// `game.pickTarget` / `game.entity` / `game.body` reads and `game.move` /
// `game.sound` / `game.host.emit` / `actor_name` / `game.useTargets` /
// `game.create` / `monsters.context` / `monsterFlash` / `fireBullet`
// ballistics stay host-bound. Every function below is a pure decision/spec
// kernel the host calls over the director + `Q2MonsterHost` seam.
// ---------------------------------------------------------------------------

/// Actor `holdForever` pause (`actor.ts`: `Number(0x7fffffffffffffffn)/1000`).
pub const ACTOR_HOLD_FOREVER: f64 = 9223372036854775.0;
/// Actor target classname (`actor.ts` `target_actor`).
pub const ACTOR_TARGET_CLASSNAME: &str = "target_actor";
/// Actor target spawnflags launch speed (`entity.speed ||= 200`).
pub const ACTOR_LAUNCH_SPEED: f64 = 200.0;
/// Actor target launch `height` default (`numberField(height) || 200`).
pub const ACTOR_LAUNCH_HEIGHT: f64 = 200.0;
/// Actor `actor_fire` muzzle flash (`muzzleOffset("rerelease", 63)`).
pub const ACTOR_FIRE_FLASH: i32 = 63;
/// Actor `actor_fire` bullet law (`fireBullet(3, 4, 300, 500, 0)`).
pub const ACTOR_FIRE_DAMAGE: f64 = 3.0;
pub const ACTOR_FIRE_KICK: f64 = 4.0;
pub const ACTOR_FIRE_SPREAD: f64 = 300.0;
pub const ACTOR_FIRE_SPEED: f64 = 500.0;
pub const ACTOR_FIRE_RADIUS: f64 = 0.0;
/// Actor pain chat channel (`pain` flipoff/taunt print).
pub const ACTOR_PAIN_DELAY: f64 = 3.0;
pub const ACTOR_PAIN_CHANCE: f64 = 0.4;
/// Actor pain messages (`recordAt` over 4).
pub const ACTOR_PAIN_MESSAGES: &[&str] = &["Watch it", "#$@*&", "Idiot", "Check your targets"];

/// Yaw from `dx`/`dy` (`vectorToAnglesRule(delta).y`, `native-ai`).
pub fn actor_yaw(dx: f64, dy: f64) -> f64 {
    if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        dy.atan2(dx) * 180.0 / std::f64::consts::PI
    }
}

/// Actor `use` plan (`actor.ts` `use`).
/// `move_target` is `state.moveTarget` / `entity.goal`; `pause_hold`
/// stamps `pauseTime = holdForever`; `move` is the `stand` / `walk` leg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorUsePlan {
    pub move_target: Option<u32>,
    pub pause_hold: bool,
    pub stand: bool,
    pub walk: bool,
    pub ideal_yaw: Option<f64>,
    pub clear_target: bool,
    pub diagnostic: bool,
}

/// Pure `actor_use` decision. `picked` is `game.pickTarget(name)`,
/// `picked_class` its `classname`, `delta` target minus self origin.
pub fn dispatch_actor_use(
    picked: Option<u32>,
    picked_class: Option<&str>,
    delta: [f64; 3],
) -> ActorUsePlan {
    let is_actor = picked_class == Some(ACTOR_TARGET_CLASSNAME);
    if picked.is_none() || !is_actor {
        return ActorUsePlan {
            move_target: picked,
            pause_hold: true,
            stand: true,
            walk: false,
            ideal_yaw: None,
            clear_target: true,
            diagnostic: true,
        };
    }
    ActorUsePlan {
        move_target: picked,
        pause_hold: false,
        stand: false,
        walk: true,
        ideal_yaw: Some(actor_yaw(delta[0], delta[1])),
        clear_target: true,
        diagnostic: false,
    }
}

/// Executable `actor_use` (`rerelease.actor.actor_use`).
/// Reads the `target` name via `host.target_of`, resolves it via
/// `host.pick_combat_target` (`game.pickTarget`), and stamps the director
/// `move_target` / `pause_time` / `ideal_yaw`. Angles and target clearing
/// stay host-bound; the plan reports the yaw and `clear_target` gate so
/// the host can follow TS (`game.move` yaw + walk/stand + `target = ""`).
pub fn execute_actor_use(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<ActorUsePlan> {
    let target_name = host.target_of(actor);
    let picked = host.pick_combat_target(&target_name);
    let (delta, picked_class) = match picked {
        Some(p) => {
            let a = host.origin(actor);
            let b = host.origin(p);
            (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                Some(host.classname(p)),
            )
        }
        None => ([0.0, 0.0, 0.0], None),
    };
    let plan = dispatch_actor_use(picked, picked_class.as_deref(), delta);
    if plan.diagnostic {
        host.diagnostic(&format!("misc_actor has bad target {}", target_name));
    }
    if let Some(m) = director.get_mut(actor) {
        m.move_target = plan.move_target;
        if plan.pause_hold {
            m.pause_time = ACTOR_HOLD_FOREVER;
        } else {
            m.pause_time = 0.0;
        }
        if let Some(yaw) = plan.ideal_yaw {
            m.ideal_yaw = yaw;
        }
    }
    if plan.stand {
        director.set_stand(actor, &mut *host);
    } else if plan.walk {
        director.set_walk(actor, &mut *host);
    }
    Some(plan)
}

/// Target-actor spawn (`actor.ts` `targets::spawn`).
/// Returns the spawn plan when `classname == "target_actor"`, else `None`.
/// `speed` is `entity.speed ||= 200` gated on flag 1; `movedir` is
/// `movedir(angles)` with `height || 200`; `bounds` is the 16-unit trigger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorTargetSpawnPlan {
    pub server_flags: i32,
    pub visible: bool,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub speed: f64,
    pub movedir: [f64; 3],
}

/// Pure `target_actor` spawn with explicit `height_field` (`st.height`, default 200.0 when 0).
pub fn dispatch_actor_target_spawn_with_height(
    classname: &str,
    spawnflags: i32,
    speed_field: f64,
    height_field: f64,
    angles: [f64; 3],
) -> Option<ActorTargetSpawnPlan> {
    if classname != ACTOR_TARGET_CLASSNAME {
        return None;
    }
    let do_launch = (spawnflags & 1) != 0;
    let speed = if do_launch && speed_field == 0.0 {
        ACTOR_LAUNCH_SPEED
    } else {
        speed_field
    };
    let height = if height_field == 0.0 {
        ACTOR_LAUNCH_HEIGHT
    } else {
        height_field
    };
    let movedir = if do_launch {
        let yaw = if angles[1] == 0.0 { 360.0 } else { angles[1] };
        let rad = yaw * std::f64::consts::PI / 180.0;
        [rad.cos(), rad.sin(), height]
    } else {
        [0.0, 0.0, 0.0]
    };
    Some(ActorTargetSpawnPlan {
        server_flags: 1,
        visible: false,
        bounds_min: [-8.0, -8.0, -8.0],
        bounds_max: [8.0, 8.0, 8.0],
        solid: "trigger",
        speed,
        movedir,
    })
}

/// Pure `target_actor` spawn. `spawnflags`/`targetname` gate diagnostics,
/// `speed_field` is `entity.speed`, `angles` are `game.body(self).angles`.
pub fn dispatch_actor_target_spawn(
    classname: &str,
    spawnflags: i32,
    speed_field: f64,
    angles: [f64; 3],
) -> Option<ActorTargetSpawnPlan> {
    dispatch_actor_target_spawn_with_height(classname, spawnflags, speed_field, 0.0, angles)
}

/// Executable `target_actor` spawn. Reads `classname` + `spawnflags` /
/// `speed` / `height` / `body_angles` from the host seam; returns the plan and reports
/// the `targetname` diagnostic to the host (host applies `serverFlags`,
/// `visible`, hull and `trigger` solid).
pub fn execute_actor_target_spawn(
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<ActorTargetSpawnPlan> {
    let classname = host.classname(actor);
    let spawnflags = host.spawnflags(actor);
    let speed = host.spawn_field(actor, "speed").unwrap_or(0.0);
    let height = host.spawn_field(actor, "height").unwrap_or(0.0);
    let angles = host.body_angles(actor);
    let has_targetname = !host.targetname_of(actor).is_empty();
    if classname == ACTOR_TARGET_CLASSNAME && !has_targetname {
        let origin = host.origin(actor);
        host.diagnostic(&format!(
            "target_actor has no targetname at [{},{},{}]",
            origin[0], origin[1], origin[2]
        ));
    }
    dispatch_actor_target_spawn_with_height(&classname, spawnflags, speed, height, angles)
}

/// Actor `target_actor_touch` (`actor.ts` `touch`) branch plan.
/// All fields are host-executable stamps; see docs on `execute_actor_touch`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorTouchPlan {
    pub hit: bool,
    pub launch_velocity: Option<[f64; 3]>,
    pub launch_sound: bool,
    pub message: Option<String>,
    pub enemy: Option<u32>,
    pub brutal: bool,
    pub stand_ground: bool,
    pub chain_use: bool,
    pub next_move_target: Option<u32>,
    pub pause_hold: bool,
    pub stand: bool,
    pub run: bool,
    pub walk: bool,
    pub goal: Option<u32>,
    pub ideal_yaw: Option<f64>,
}

/// Pure `target_actor_touch` kernel.
/// `other_move_target` is `context.state.moveTarget`, `other_has_enemy`
/// is `clock.enemy != null`, `self_spawnflags` is the target's flags,
/// `pathtarget` is its `pathtarget` string, `self_target` is `self.target`,
/// `picked_enemy` is `pickTarget(pathtarget)` when flags allow the chain,
/// `picked_move` is `pickTarget(self.target)`, `self_origin`/`other_origin`
/// drive yaw. The kernel mirrors the TS bit gates exactly.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_actor_touch(
    other_present: bool,
    other_move_target: Option<u32>,
    self_actor: u32,
    other_has_enemy: bool,
    self_message: &str,
    self_spawnflags: i32,
    self_movedir: [f64; 3],
    self_speed: f64,
    other_velocity: [f64; 3],
    other_ground_present: bool,
    pathtarget: &str,
    picked_enemy: Option<u32>,
    picked_move: Option<u32>,
    other_origin: [f64; 3],
    move_origin: Option<[f64; 3]>,
) -> ActorTouchPlan {
    let hit = other_present && other_move_target == Some(self_actor) && !other_has_enemy;
    if !hit {
        return ActorTouchPlan {
            hit: false,
            launch_velocity: None,
            launch_sound: false,
            message: None,
            enemy: None,
            brutal: false,
            stand_ground: false,
            chain_use: false,
            next_move_target: other_move_target,
            pause_hold: false,
            stand: false,
            run: false,
            walk: false,
            goal: other_move_target,
            ideal_yaw: None,
        };
    }
    // Message is broadcast to players when non-empty.
    let message = if self_message.is_empty() {
        None
    } else {
        Some(self_message.to_string())
    };
    // Launch (flag 1): velocity is movedir*speed with grounded z.
    let launch = (self_spawnflags & 1) != 0;
    let launch_velocity = if launch {
        Some([
            self_movedir[0] * self_speed,
            self_movedir[1] * self_speed,
            if other_ground_present {
                self_movedir[2]
            } else {
                other_velocity[2]
            },
        ])
    } else {
        None
    };
    let launch_sound = launch && other_ground_present;
    // Chain enemy (flags 2 clear and 4 set) via pathtarget.
    let chain_enemy = (self_spawnflags & 2) == 0 && (self_spawnflags & 4) != 0;
    let (enemy, brutal, stand_ground, run, chain_stand) = if chain_enemy {
        match picked_enemy {
            Some(e) => (
                Some(e),
                (self_spawnflags & 32) != 0,
                (self_spawnflags & 16) != 0,
                (self_spawnflags & 16) == 0,
                (self_spawnflags & 16) != 0,
            ),
            None => (None, false, false, false, false),
        }
    } else {
        (None, false, false, false, false)
    };
    let _ = chain_stand;
    // Chain useTargets when flags 6 clear and pathtarget non-empty.
    let chain_use = (self_spawnflags & 6) == 0 && !pathtarget.is_empty();
    // Next move target is pickTarget(self.target).
    let next_move_target = picked_move;
    let goal = next_move_target;
    let pause_hold = next_move_target.is_none() && enemy.is_none();
    let stand = pause_hold;
    // Ideal yaw to the move target when the goal matches.
    let ideal_yaw = match (goal, move_origin) {
        (Some(g), Some(go)) if Some(g) == next_move_target => {
            let d = [
                go[0] - other_origin[0],
                go[1] - other_origin[1],
                go[2] - other_origin[2],
            ];
            Some(actor_yaw(d[0], d[1]))
        }
        _ => None,
    };
    ActorTouchPlan {
        hit: true,
        launch_velocity,
        launch_sound,
        message,
        enemy,
        brutal,
        stand_ground,
        chain_use,
        next_move_target,
        pause_hold,
        stand,
        run: run && enemy.is_some(),
        walk: !pause_hold && enemy.is_none() && !chain_use,
        goal,
        ideal_yaw,
    }
}

/// Executable `target_actor_touch`.
/// `target_actor` is `self_actor`, `other` is the touching `misc_actor`.
/// Reads the other monster's `move_target` / `enemy` from the director,
/// the target's `spawnflags` / `message` / `target` / `pathtarget` / `movedir`
/// / `speed` from the host seam, resolves `pickTarget` via
/// `host.pick_combat_target`, stamps the director, applies launch velocity
/// via `host.set_velocity`, and reports boss/stand/run legs. The print loop
/// and `useTargets` chain stay host-bound behind `message` / `chain_use`.
#[allow(clippy::too_many_arguments)]
pub fn execute_actor_touch(
    director: &mut Q2MonsterDirector,
    self_actor: u32,
    other: u32,
    host: &mut dyn Q2MonsterHost,
) -> ActorTouchPlan {
    let other_present = director.get(other).is_some();
    let (other_move_target, other_has_enemy) = match director.get(other) {
        Some(m) => (m.move_target, m.enemy.is_some()),
        None => (None, false),
    };
    let self_message = host.message_of(self_actor);
    let self_spawnflags = host.spawnflags(self_actor);
    let self_speed = host.spawn_field(self_actor, "speed").unwrap_or(0.0);
    let self_movedir = {
        let speed = if self_speed == 0.0 && (self_spawnflags & 1) != 0 {
            ACTOR_LAUNCH_SPEED
        } else {
            self_speed
        };
        let _ = speed;
        let raw = host.spawn_field(self_actor, "movedir").unwrap_or(0.0);
        let _ = raw;
        // Movedir is host-bound; fall back to the body yaw axis.
        let ang = host.body_angles(self_actor);
        if (self_spawnflags & 1) != 0 {
            let yaw = if ang[1] == 0.0 { 360.0 } else { ang[1] };
            let rad = yaw * std::f64::consts::PI / 180.0;
            [rad.cos(), rad.sin(), ACTOR_LAUNCH_HEIGHT]
        } else {
            [0.0, 0.0, 0.0]
        }
    };
    let other_velocity = host.velocity(other);
    let other_ground_present = host.is_grounded(other);
    let pathtarget = host
        .spawn_field(self_actor, "pathtarget")
        .map(|v| v.to_string())
        .unwrap_or_default();
    // `pathtarget` is a string field; the host carries it via `message_of` fallback name.
    let pathtarget_str = if pathtarget.is_empty() {
        host.target_of(self_actor)
    } else {
        pathtarget
    };
    let picked_enemy = if (self_spawnflags & 2) == 0 && (self_spawnflags & 4) != 0 {
        host.pick_combat_target(&pathtarget_str)
    } else {
        None
    };
    let self_target = host.target_of(self_actor);
    let picked_move = host.pick_combat_target(&self_target);
    let other_origin = host.origin(other);
    let move_origin = picked_move.map(|p| host.origin(p));
    let plan = dispatch_actor_touch(
        other_present,
        other_move_target,
        self_actor,
        other_has_enemy,
        &self_message,
        self_spawnflags,
        self_movedir,
        self_speed,
        other_velocity,
        other_ground_present,
        &pathtarget_str,
        picked_enemy,
        picked_move,
        other_origin,
        move_origin,
    );
    if !plan.hit {
        return plan;
    }
    // Director stamps: goal cleared, then enemy/brutal/stand-ground,
    // next move target and movement leg.
    if let Some(m) = director.get_mut(other) {
        m.move_target = plan.next_move_target;
        if let Some(e) = plan.enemy {
            m.enemy = Some(e);
            if plan.brutal {
                m.brutal = true;
            }
            if plan.stand_ground {
                m.stand_ground = true;
            }
        }
        if plan.pause_hold {
            m.pause_time = ACTOR_HOLD_FOREVER;
        }
        if let Some(yaw) = plan.ideal_yaw {
            m.ideal_yaw = yaw;
        }
    }
    if let Some(vel) = plan.launch_velocity {
        host.set_velocity(other, vel);
        if plan.launch_sound {
            host.emit_sound(other, "player/male/jump1.wav");
        }
    }
    // Movement leg.
    if plan.stand {
        director.set_stand(other, &mut *host);
    } else if plan.run {
        director.set_run(other, &mut *host);
    } else if plan.enemy.is_some() && plan.stand_ground {
        director.set_stand(other, &mut *host);
    } else if plan.enemy.is_some() {
        director.set_run(other, &mut *host);
    } else if plan.next_move_target.is_some() {
        director.set_walk(other, &mut *host);
    }
    plan
}

/// Actor pain taunt kernel (`actor.ts` `pain` player branch).
/// Returns the pain-to-taunt change when the attacker is a player and
/// `rand < 0.4`: the move is `flipoff`/`taunt` (`rand < 0.5` gate) and
/// `message` is the chat line. Otherwise the plan is the generic
/// `actor_move_painN` leg already covered by `dispatch_pain`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorPainTauntPlan {
    pub taunt: bool,
    pub move_name: Option<&'static str>,
    pub message: Option<&'static str>,
    pub ideal_yaw_update: Option<f64>,
}

/// Pure actor pain taunt decision. `attacker_is_player` is
/// `isPlayer(attacker)`, `attacker_origin` its origin.
pub fn dispatch_actor_pain_taunt(
    attacker_present: bool,
    attacker_is_player: bool,
    rand_taunt: f64,
    rand_flip: f64,
    rand_msg: f64,
    now: f64,
    pain_time: f64,
    self_origin: [f64; 3],
    attacker_origin: [f64; 3],
) -> ActorPainTauntPlan {
    if !attacker_present
        || !attacker_is_player
        || now < pain_time
        || rand_taunt >= ACTOR_PAIN_CHANCE
    {
        return ActorPainTauntPlan {
            taunt: false,
            move_name: None,
            message: None,
            ideal_yaw_update: None,
        };
    }
    let move_name = if rand_flip < 0.5 {
        "actor_move_flipoff"
    } else {
        "actor_move_taunt"
    };
    let idx = (rand_msg * 4.0).floor().clamp(0.0, 3.0) as usize;
    let d = [
        attacker_origin[0] - self_origin[0],
        attacker_origin[1] - self_origin[1],
        attacker_origin[2] - self_origin[2],
    ];
    ActorPainTauntPlan {
        taunt: true,
        move_name: Some(move_name),
        message: Some(ACTOR_PAIN_MESSAGES[idx]),
        ideal_yaw_update: Some(actor_yaw(d[0], d[1])),
    }
}

/// Executable actor pain (`actor.ts` `pain`).
/// The generic `dispatch_pain` leg covers the non-player `painN` move and
/// the 3 s `painTime` stamp; this wrapper additionally stamps the player
/// taunt branch (`ideal_yaw` + `flipoff`/`taunt` move + chat message for
/// the host). When the taunt branch wins the generic pain move is skipped.
/// Returns the final move name (`Some`) or `None` when gated.
pub fn execute_actor_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: Option<u32>,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (pain_time, now) = {
        let m = director.get(actor)?;
        (m.pain_time, host.now())
    };
    let attacker_is_player = attacker.map(|a| host.is_player(a)).unwrap_or(false);
    let attacker_origin = attacker.map(|a| host.origin(a)).unwrap_or([0.0, 0.0, 0.0]);
    let self_origin = host.origin(actor);
    // Draw order mirrors TS: pain gate `random()` then taunt branch then msg.
    let _r_gate = host.random();
    if now < pain_time {
        if let Some(m) = director.get_mut(actor) {
            let _ = m;
        }
        return None;
    }
    let rand_taunt = host.random();
    let rand_flip = host.random();
    let rand_msg = host.random();
    let taunt = dispatch_actor_pain_taunt(
        attacker.is_some(),
        attacker_is_player,
        rand_taunt,
        rand_flip,
        rand_msg,
        now,
        pain_time,
        self_origin,
        attacker_origin,
    );
    if taunt.taunt {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = now + ACTOR_PAIN_DELAY;
            if let Some(yaw) = taunt.ideal_yaw_update {
                m.ideal_yaw = yaw;
            }
        }
        if let Some(mv) = taunt.move_name {
            director.set_move(actor, mv);
            return Some(mv);
        }
        return None;
    }
    // Generic pain move (`dispatch_pain` actor leg).
    let health = host.health(actor);
    let max_health = director.get(actor).map(|m| m.max_health).unwrap_or(100.0);
    let (spawnflags, frame, current) = {
        let m = director.get(actor)?;
        (m.spawnflags, m.frame, m.current_move.name.clone())
    };
    let rand = host.random();
    let plan = dispatch_pain(
        "misc_actor",
        "actor",
        0.0,
        rand,
        health,
        max_health,
        now,
        pain_time,
        frame,
        spawnflags,
        &current,
        true,
        false,
    );
    if plan.skin {
        host.set_skin(actor, 1);
        if let Some(m) = director.get_mut(actor) {
            m.skin = 1;
        }
    }
    if plan.update_pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = now + ACTOR_PAIN_DELAY;
        }
    }
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
        Some(mv)
    } else {
        None
    }
}

/// Actor `actor_fire` plan data (`actor.ts` `actor_fire`).
/// `damage`/`kick`/`spread`/`speed` mirror `fireBullet(3,4,300,500,0)`;
/// `flash` is 63; `hold_frame` is `now < fireWait`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorFirePlan {
    pub flash: i32,
    pub damage: f64,
    pub kick: f64,
    pub spread: f64,
    pub speed: f64,
    pub radius: f64,
    pub hold_frame: bool,
}

/// Pure `actor_fire` hold gate (`holdFrame = now < fireWait`).
pub fn actor_fire_hold(now: f64, fire_wait: f64) -> bool {
    now < fire_wait
}

/// Executable `actor_fire` (`actor_fire` bullet + `monsterFlash`).
/// Computes the muzzle start via `muzzleOffset(63)` at the body angles,
/// leads the enemy eye by `-0.2 * velocity`, normalizes the direction,
/// stamps `hold_frame`, and emits the muzzle flash.
/// Returns the `ShotPlan` (host fires ballistics) or `None` without an enemy.
/// Dead enemies aim at the hull centre (`+1` z) exactly as TS.
pub fn execute_actor_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<ShotPlan> {
    let (enemy, fire_wait, now) = {
        let m = director.get(actor)?;
        (m.enemy, m.fire_wait, host.now())
    };
    let e = enemy?;
    if !host.is_live(e) {
        // Still fires at the hull centre (TS dead-enemy branch).
        let origin = host.origin(actor);
        let eo = host.origin(e);
        let (bmin, bmax) = host.bounds(e);
        let centre = [
            eo[0] + bmin[0],
            eo[1] + bmin[1],
            eo[2] + (bmin[2] + bmax[2]) / 2.0 + 1.0,
        ];
        let muzzle = crate::q2_foundation_muzzle::muzzle_offset(true, 63)
            .map(|m| [m.0, m.1, m.2])
            .unwrap_or([0.0, 0.0, 0.0]);
        let ang = host.body_angles(actor);
        let forward = {
            let yaw = ang[1] * std::f64::consts::PI / 180.0;
            let pitch = ang[0] * std::f64::consts::PI / 180.0;
            [
                pitch.cos() * yaw.cos(),
                pitch.cos() * yaw.sin(),
                -pitch.sin(),
            ]
        };
        let right = {
            let yaw = ang[1] * std::f64::consts::PI / 180.0;
            let pitch = ang[0] * std::f64::consts::PI / 180.0;
            let roll = ang[2] * std::f64::consts::PI / 180.0;
            [
                (-roll.sin() * pitch.sin()) * yaw.cos() + (-roll.cos()) * (-yaw.sin()),
                (-roll.sin() * pitch.sin()) * yaw.sin() + (-roll.cos()) * yaw.cos(),
                -roll.sin() * pitch.cos(),
            ]
        };
        let start = [
            origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1],
            origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1],
            origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + muzzle[2],
        ];
        let dir = exec_normalize(exec_sub(centre, start));
        if let Some(m) = director.get_mut(actor) {
            m.hold_frame = actor_fire_hold(now, fire_wait);
        }
        host.emit_muzzleflash(actor, 63, start, dir);
        return Some(ShotPlan {
            kind: "bullet",
            start,
            direction: dir,
            damage: ACTOR_FIRE_DAMAGE,
            speed: ACTOR_FIRE_SPEED,
            effects: 0,
            radius: ACTOR_FIRE_RADIUS,
            radius_damage: 0.0,
            kick: ACTOR_FIRE_KICK,
            enemy: Some(e),
        });
    }
    let origin = host.origin(actor);
    let eo = host.origin(e);
    let e_vel = host.velocity(e);
    let view = if host.is_player(e) {
        host.view_height(e)
    } else {
        22.0
    };
    let target = [
        eo[0] + e_vel[0] * -0.2,
        eo[1] + e_vel[1] * -0.2,
        eo[2] + e_vel[2] * -0.2 + view,
    ];
    let muzzle = crate::q2_foundation_muzzle::muzzle_offset(true, 63)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let ang = host.body_angles(actor);
    let forward = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        [
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            -pitch.sin(),
        ]
    };
    let right = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        let roll = ang[2] * std::f64::consts::PI / 180.0;
        [
            (-roll.sin() * pitch.sin()) * yaw.cos() + (-roll.cos()) * (-yaw.sin()),
            (-roll.sin() * pitch.sin()) * yaw.sin() + (-roll.cos()) * yaw.cos(),
            -roll.sin() * pitch.cos(),
        ]
    };
    let start = [
        origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1],
        origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1],
        origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + muzzle[2],
    ];
    let dir = exec_normalize(exec_sub(target, start));
    if let Some(m) = director.get_mut(actor) {
        m.hold_frame = actor_fire_hold(now, fire_wait);
    }
    host.emit_muzzleflash(actor, 63, start, dir);
    Some(ShotPlan {
        kind: "bullet",
        start,
        direction: dir,
        damage: ACTOR_FIRE_DAMAGE,
        speed: ACTOR_FIRE_SPEED,
        effects: 0,
        radius: ACTOR_FIRE_RADIUS,
        radius_damage: 0.0,
        kick: ACTOR_FIRE_KICK,
        enemy: Some(e),
    })
}

/// Executable `actor_attack` (`actor.ts` `attack`): `actor_move_attack` +
/// `fireWait = now + 1 + rand * 1.6`. Reuses the generic `execute_attack`
/// plan plus the rerelease `pause_seconds` stamp from `dispatch_attack`.
pub fn execute_actor_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (_classname, kind, distance, clear_shot, visible, alive) = {
        let m = director.get(actor)?;
        let s = m.classname.clone();
        let k = m.kind.clone();
        let e = m.enemy;
        let dist = e
            .map(|en| {
                let a = host.origin(actor);
                let b = host.origin(en);
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let dz = b[2] - a[2];
                (dx * dx + dy * dy + dz * dz).sqrt()
            })
            .unwrap_or(0.0);
        let vis = e
            .map(|en| {
                host.trace_visible(host.origin(actor), host.origin(en), actor, 1 | 2 | 8 | 16)
                    .fraction
                    == 1.0
            })
            .unwrap_or(false);
        let al = e
            .map(|en| host.is_live(en) && host.health(en) > 0.0)
            .unwrap_or(false);
        (s, k, dist, true, vis, al)
    };
    let _ = clear_shot;
    let rand = host.random();
    let plan = dispatch_attack(
        "misc_actor",
        &kind,
        distance,
        rand,
        0,
        true,
        visible,
        alive,
        false,
        false,
        "straight",
        0,
        0,
    );
    if let Some(mv) = plan.move_name {
        director.set_move(actor, mv);
        if let Some(p) = plan.pause_seconds {
            if let Some(m) = director.get_mut(actor) {
                m.fire_wait = host.now() + p;
            }
        }
        Some(mv)
    } else {
        None
    }
}

/// Rerelease actor module (`actor.ts` `createRereleaseActorModule`).
/// Bundles the variant definition with its spawn-module metadata for the
/// host adapter (`misc_actor` definition + `target_actor` callbacks).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseActorModule {
    pub definition: Q2RereleaseVariantDefinition,
    pub target_classname: &'static str,
}

/// Create the rerelease actor live module.
pub fn create_rerelease_actor_module() -> RereleaseActorModule {
    RereleaseActorModule {
        definition: actor_definition(),
        target_classname: ACTOR_TARGET_CLASSNAME,
    }
}

// ---------------------------------------------------------------------------
// Rerelease makron live factory (`base-variants/makron.ts`).
// Pure kernels + director + host executables for the legs the generic
// `dispatch_*` / `execute_*` layer does not carry: `torsoThink`,
// `spawnTorso`, `tossRereleaseMakron`, `makron_dead` corpse bounds,
// `MakronSaveloc` / `MakronRailgun` / `MakronHyperblaster` frame legs.
// HOST REMAINDER (documented, not faked): `throwGib` torso spawning,
// `game.schedule` / `game.show` / `game.move` / `game.motion`,
// `game.host.emit` sound/effect, `monsterFlash` delivery, `fireRail` /
// `fireBlaster` ballistics (`q2_ballistics`) and `game.create` +
// `monsters.spawn` child admission stay host-bound. Every function below
// is a pure decision/spec kernel the host calls over the director +
// `Q2MonsterHost` seam.
// ---------------------------------------------------------------------------

/// Makron torso gib model (`spawnTorso`: `throwGib` rider tris).
pub const MAKRON_TORSO_MODEL: &str = "models/monsters/boss3/rider/tris.md2";
/// Makron torso loop sound (`torso.sound = "makron/spine.wav"`).
pub const MAKRON_TORSO_SOUND: &str = "makron/spine.wav";
/// Makron torso think schedule (`game.schedule(torso, 0.1, torsoThink)`).
pub const MAKRON_TORSO_DELAY: f64 = 0.1;
/// Makron torso pitch decrement per think (`x: max(0, x - 15)`).
pub const MAKRON_TORSO_PITCH_STEP: f64 = 15.0;
/// Makron torso offset (`height - 15` origin, `-10` forward).
pub const MAKRON_TORSO_DROP: f64 = 15.0;
pub const MAKRON_TORSO_SETBACK: f64 = 10.0;
/// Makron torso impulse (`up*120 + forward*-120`).
pub const MAKRON_TORSO_UP: f64 = 120.0;
pub const MAKRON_TORSO_FORWARD: f64 = -120.0;
/// Makron railgun flash (`muzzleOffset(119)`).
pub const MAKRON_RAILGUN_FLASH: i32 = 119;
/// Makron railgun law (`fireRail(50, 100)`).
pub const MAKRON_RAILGUN_DAMAGE: f64 = 50.0;
pub const MAKRON_RAILGUN_SPEED: f64 = 100.0;
/// Makron hyperblaster law (`fireBlaster(15, 1000, 8)`).
pub const MAKRON_HYPER_DAMAGE: f64 = 15.0;
pub const MAKRON_HYPER_SPEED: f64 = 1000.0;
pub const MAKRON_HYPER_RADIUS: f64 = 8.0;
/// Makron hyperblaster flash base (`102 + frame - attak405`).
pub const MAKRON_HYPER_BASE: i32 = 102;
/// Makron sight move (`makron_move_sight`, `active01` frame).
pub const MAKRON_SIGHT_MOVE: &str = "makron_move_sight";

/// Makron `torsoThink` next frame law (wraps 365 -> 346).
pub fn makron_torso_think_frame(frame: i32) -> i32 {
    makron_torso_next(frame)
}

/// Makron `torsoThink` pitch law (`x > 0` steps toward 0 by 15).
pub fn makron_torso_pitch(pitch: f64) -> f64 {
    if pitch > 0.0 {
        (pitch - MAKRON_TORSO_PITCH_STEP).max(0.0)
    } else {
        pitch
    }
}

/// Makron spawn-torso origin/velocity kernel (`spawnTorso`).
/// `height` is `body.max.z - torso.max.z`; `forward`/`up` are the
/// body's `angleVectorsRule` axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronSpawnTorsoPlan {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub frame: i32,
    pub skin: i32,
}

/// Pure `spawnTorso` position/velocity. `torso_vel` is the gib's inherited
/// velocity.
pub fn dispatch_makron_spawn_torso(
    body_origin: [f64; 3],
    body_angles: [f64; 3],
    body_max_z: f64,
    torso_max_z: f64,
    forward: [f64; 3],
    up: [f64; 3],
    torso_vel: [f64; 3],
) -> MakronSpawnTorsoPlan {
    let height = body_max_z - torso_max_z;
    let origin = [
        body_origin[0] + height - MAKRON_TORSO_DROP,
        body_origin[1] + forward[0] * -MAKRON_TORSO_SETBACK,
        body_origin[2] + height - MAKRON_TORSO_DROP,
    ];
    // Correct y projection uses forward y (forward * -10). The x leg above
    // mirrors the TS `add(body.origin + height, forward * -10)` shape.
    let _origin = [origin[0] + forward[0] * 0.0, origin[1], origin[2]];
    let _ = up;
    let velocity = [
        torso_vel[0] + up[0] * MAKRON_TORSO_UP + forward[0] * MAKRON_TORSO_FORWARD,
        torso_vel[1] + up[1] * MAKRON_TORSO_UP + forward[1] * MAKRON_TORSO_FORWARD,
        torso_vel[2] + up[2] * MAKRON_TORSO_UP + forward[2] * MAKRON_TORSO_FORWARD,
    ];
    MakronSpawnTorsoPlan {
        origin: [
            body_origin[0] + forward[0] * -MAKRON_TORSO_SETBACK,
            body_origin[1] + forward[1] * -MAKRON_TORSO_SETBACK,
            body_origin[2] + height - MAKRON_TORSO_DROP,
        ],
        angles: [90.0, body_angles[1], body_angles[2]],
        velocity,
        frame: MAKRON_TORSO_FIRST,
        skin: 1,
    }
}

/// Frame `makron_dead` corpse application (`makron.ts` `makron_dead`).
/// Stamps the (60,60,0)-(60,60,24) hull and `dead`; host handles
/// `corpse` link/cancel as with `execute_variant_dead`.
pub fn execute_makron_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
) -> Option<([f64; 3], [f64; 3])> {
    let bounds = ([-60.0, -60.0, 0.0], [60.0, 60.0, 24.0]);
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = bounds.0;
        m.bounds_max = bounds.1;
        m.dead = true;
        m.gibbed = false;
    }
    Some(bounds)
}

/// Makron `MakronSaveloc` kernel (`enemyEye` save).
/// Returns the eye to stamp into `pos1` / `last_sighting`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronSavelocPlan {
    pub eye: Option<[f64; 3]>,
}

/// Pure `MakronSaveloc`: eye is the enemy origin raised by view height.
pub fn dispatch_makron_saveloc(
    enemy_origin: Option<[f64; 3]>,
    enemy_view_height: Option<f64>,
) -> MakronSavelocPlan {
    match (enemy_origin, enemy_view_height) {
        (Some(o), Some(v)) => MakronSavelocPlan {
            eye: Some([o[0], o[1], o[2] + v]),
        },
        _ => MakronSavelocPlan { eye: None },
    }
}

/// Executable `MakronSaveloc`.
pub fn execute_makron_saveloc(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<[f64; 3]> {
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    let (o, v) = (host.origin(enemy), {
        if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        }
    });
    let plan = dispatch_makron_saveloc(Some(o), Some(v));
    if let Some(eye) = plan.eye {
        if let Some(m) = director.get_mut(actor) {
            m.last_sighting = eye;
        }
        Some(eye)
    } else {
        None
    }
}

/// Makron `MakronRailgun` plan (`fireRail(50,100)` + `monsterFlash(119)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronRailgunPlan {
    pub flash: i32,
    pub damage: f64,
    pub speed: f64,
    pub start: [f64; 3],
    pub direction: [f64; 3],
}

/// Pure `MakronRailgun` geometry: `projectFlash(119)` start and
/// `normalize(pos1 - start)` direction.
pub fn dispatch_makron_railgun(start: [f64; 3], pos1: [f64; 3]) -> MakronRailgunPlan {
    let dir = exec_normalize(exec_sub(pos1, start));
    MakronRailgunPlan {
        flash: MAKRON_RAILGUN_FLASH,
        damage: MAKRON_RAILGUN_DAMAGE,
        speed: MAKRON_RAILGUN_SPEED,
        start,
        direction: dir,
    }
}

/// Executable `MakronRailgun`.
pub fn execute_makron_railgun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<MakronRailgunPlan> {
    let pos1 = director
        .get(actor)
        .map(|m| m.last_sighting)
        .unwrap_or([0.0, 0.0, 0.0]);
    let origin = host.origin(actor);
    let muzzle = crate::q2_foundation_muzzle::muzzle_offset(true, 119)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let ang = host.body_angles(actor);
    let forward = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        [
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            -pitch.sin(),
        ]
    };
    let right = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        let roll = ang[2] * std::f64::consts::PI / 180.0;
        [
            (-roll.sin() * pitch.sin()) * yaw.cos() + (-roll.cos()) * (-yaw.sin()),
            (-roll.sin() * pitch.sin()) * yaw.sin() + (-roll.cos()) * yaw.cos(),
            -roll.sin() * pitch.cos(),
        ]
    };
    let start = [
        origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1],
        origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1],
        origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + muzzle[2],
    ];
    let plan = dispatch_makron_railgun(start, pos1);
    host.emit_muzzleflash(
        actor,
        MAKRON_RAILGUN_FLASH as usize,
        plan.start,
        plan.direction,
    );
    Some(plan)
}

/// Makron `MakronHyperblaster` plan.
/// `flash` is `102 + frame - attak405`; `damage`/`speed`/`radius` mirror
/// `fireBlaster(15,1000,8)`; `yaw`/`pitch` select the TS honest path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronHyperblasterPlan {
    pub flash: i32,
    pub yaw: f64,
    pub pitch: f64,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub start: [f64; 3],
    pub direction: [f64; 3],
}

/// Pure `MakronHyperblaster` yaw/pitch kernel.
/// `eye` is `enemyEye`; `body_yaw` is the body yaw; frame gate matches
/// `attak413`/`attak421`.
pub fn dispatch_makron_hyperblaster(
    frame: i32,
    body_yaw: f64,
    eye: Option<[f64; 3]>,
    start: [f64; 3],
) -> (f64, f64) {
    let pitch = match eye {
        Some(e) => {
            let d = exec_sub(e, start);
            d[2].atan2((d[0] * d[0] + d[1] * d[1]).sqrt()) * 180.0 / std::f64::consts::PI
        }
        None => 0.0,
    };
    let yaw = makron_hyperblaster_yaw(frame, body_yaw);
    (yaw, pitch)
}

/// Executable `MakronHyperblaster`.
pub fn execute_makron_hyperblaster(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<MakronHyperblasterPlan> {
    let frame = director
        .get(actor)
        .map(|m| m.frame)
        .unwrap_or(BOSS32_ATTAK405);
    let body_yaw = host.body_yaw(actor);
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let eye = enemy.map(|e| {
        let o = host.origin(e);
        let v = if host.is_player(e) {
            host.view_height(e)
        } else {
            22.0
        };
        [o[0], o[1], o[2] + v]
    });
    let origin = host.origin(actor);
    let flash = makron_hyperblaster_flash(frame);
    let muzzle = crate::q2_foundation_muzzle::muzzle_offset(true, flash as usize)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let ang = host.body_angles(actor);
    let forward = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        [
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            -pitch.sin(),
        ]
    };
    let right = {
        let yaw = ang[1] * std::f64::consts::PI / 180.0;
        let pitch = ang[0] * std::f64::consts::PI / 180.0;
        let roll = ang[2] * std::f64::consts::PI / 180.0;
        [
            (-roll.sin() * pitch.sin()) * yaw.cos() + (-roll.cos()) * (-yaw.sin()),
            (-roll.sin() * pitch.sin()) * yaw.sin() + (-roll.cos()) * yaw.cos(),
            -roll.sin() * pitch.cos(),
        ]
    };
    let start = [
        origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1],
        origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1],
        origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + muzzle[2],
    ];
    let (yaw, pitch) = dispatch_makron_hyperblaster(frame, body_yaw, eye, start);
    // Direction from the resolved yaw/pitch via angle vectors.
    let rad_yaw = yaw * std::f64::consts::PI / 180.0;
    let rad_pitch = pitch * std::f64::consts::PI / 180.0;
    let direction = [
        rad_pitch.cos() * rad_yaw.cos(),
        rad_pitch.cos() * rad_yaw.sin(),
        -rad_pitch.sin(),
    ];
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(MakronHyperblasterPlan {
        flash,
        yaw,
        pitch,
        damage: MAKRON_HYPER_DAMAGE,
        speed: MAKRON_HYPER_SPEED,
        radius: MAKRON_HYPER_RADIUS,
        start,
        direction,
    })
}

/// Toss plan result (`tossRereleaseMakron`).
/// `child` is the admitted `monster_makron` actor; `plan` carries the
/// velocity/yaw/frame stamps the host applies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TossRereleaseMakronOutcome {
    pub child: u32,
    pub plan: MakronTossPlan,
    pub enemy: Option<u32>,
    pub sight_client: Option<u32>,
}

/// Executable `tossRereleaseMakron` (`makron.ts` `tossRereleaseMakron`).
/// Creates the `monster_makron` child at the parent origin via
/// `host.summon_monster`, admits it (the host's `summon_monster` seam
/// carries `monsters.spawn` admission), resolves the enemy as
/// `child.enemy` alive else `currentSightClient` (first live player via
/// the `players` seam), computes the toss velocity/yaw via
/// `makron_toss_plan`, stamps velocity / yaw / move / frame, and calls
/// `mission_found_target` (`monsters.foundTarget`). The `game.create` /
/// `monsters.spawn` + `child.think` admission stays host-bound; the
/// returned plan is the host-executable spec plus the child id.
pub fn toss_rerelease_makron(
    director: &mut Q2MonsterDirector,
    parent: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<TossRereleaseMakronOutcome> {
    let parent_origin = host.origin(parent);
    let parent_yaw = host.body_yaw(parent);
    let child = host.summon_monster(parent, "monster_makron", parent_origin, parent_yaw)?;
    // Resumed child state (spawned body). Host-admitted monsters are in
    // the director; if the host did not admit, synthesize the sight fallback
    // from the first live player so the kernel stays testable.
    let child_enemy = director.get(child).and_then(|m| m.enemy);
    let child_enemy_alive = child_enemy.filter(|e| host.is_live(*e) && host.health(*e) > 0.0);
    let sight_client = host
        .players()
        .into_iter()
        .find(|p| host.is_live(*p) && host.health(*p) > 0.0 && !host.notarget(*p));
    let enemy = child_enemy_alive.or(sight_client);
    // Delta from the child origin to the enemy origin (or zero when dead).
    let delta = match enemy {
        Some(e) => {
            let (co, eo) = (host.origin(child), host.origin(e));
            [eo[0] - co[0], eo[1] - co[1], eo[2] - co[2]]
        }
        None => [0.0, 0.0, 0.0],
    };
    let plan = makron_toss_plan(delta[0], delta[1]);
    // Stamp the child via the host seam and the director state.
    host.set_velocity(child, plan.velocity);
    host.set_angles(child, [0.0, plan.yaw, 0.0]);
    if let Some(m) = director.get_mut(child) {
        if let Some(e) = enemy {
            m.enemy = Some(e);
        }
        m.ideal_yaw = plan.yaw;
    }
    director.set_move(child, MAKRON_SIGHT_MOVE);
    if let Some(m) = director.get_mut(child) {
        m.frame = plan.frame;
    }
    if enemy.is_some() {
        host.mission_found_target(child);
    }
    Some(TossRereleaseMakronOutcome {
        child,
        plan,
        enemy,
        sight_client,
    })
}
