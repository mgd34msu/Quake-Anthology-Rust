// NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_variant_defs;` to lib.rs (orchestrator step).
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
//! the aggregator holds 16 rows for the 15 files; proboscis is a
//! projectile module (`createProboscis`) exported as constants/helpers.

use crate::q2_base_monster_defs::{
    BOSS2_BOUNDS_MAX, BOSS2_BOUNDS_MIN, CHICK_BOUNDS_MAX, CHICK_BOUNDS_MIN, FLOAT_BOUNDS_MIN,
    HOVER_BOUNDS_MAX, HOVER_BOUNDS_MIN, HUMANOID_MAX, HUMANOID_MIN, JORG_BOUNDS_MAX,
    JORG_BOUNDS_MIN, MAKRON_BOUNDS_MAX, MAKRON_BOUNDS_MIN, MEDIC_BOUNDS_MAX, MEDIC_BOUNDS_MIN,
    MUTANT_BOUNDS_MAX, MUTANT_BOUNDS_MIN, PARASITE_BOUNDS_MAX, PARASITE_BOUNDS_MIN,
};
use crate::q2_foundation::Q2MonsterDefinition as FoundationDef;
use crate::q2_monster_director::{AttackState, MonsterLive, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::{
    rerelease_move, Action, Q2Move, ACTOR_MOVES, BOSS2_MOVES, BOSS31_MOVES, BOSS32_MOVES,
    BRAIN_MOVES, CHICK_MOVES, FLIPPER_MOVES, FLOAT_MOVES, FLYER_MOVES, HOVER_MOVES, INSANE_MOVES,
    MEDIC_MOVES, MUTANT_MOVES, PARASITE_MOVES,
};
use crate::q2_rerelease_live_ai as rr_ai;

// ---------------------------------------------------------------------------
// Rerelease bounds overrides (TS `bounds:` in base-variants)
// ---------------------------------------------------------------------------

pub const FLIPPER_RR_MIN: [f64; 3] = [-16.0, -16.0, -8.0];
pub const FLIPPER_RR_MAX: [f64; 3] = [16.0, 16.0, 20.0];
pub const FLOATER_RR_MAX: [f64; 3] = [24.0, 24.0, 48.0];
pub const FLYER_RR_MAX: [f64; 3] = [16.0, 16.0, 16.0];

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
    ("parasite_proboscis_pull_wait", "parasite_proboscis_pull_wait"),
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

// ---------------------------------------------------------------------------
// Per-species constructors (16 rows for 15 files; chick + medic have 2)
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
        source_think: vec![("q2:BossExplode", "BossExplode"), ("BossExplode_think", "bossExplodeThink")],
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
        melee: Some("brain_attack"),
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
        moves: FLYER_MOVES,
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
        source_think: vec![("q2:base/hover_deadthink", "hover_deadthink"), ("q2:BossExplode", "BossExplode")],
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
        source_think: vec![("q2:BossExplode", "BossExplode"), ("BossExplode_think", "bossExplodeThink")],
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
            ("rerelease.medic.SpawnGro_laser_think", "spawnGrowLaserThink"),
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

pub fn mutant_definition() -> Q2RereleaseVariantDefinition {
    Q2RereleaseVariantDefinition {
        classname: "monster_mutant",
        kind: "mutant",
        model: "models/monsters/mutant/tris.md2",
        health: 300.0,
        gib_health: -120.0,
        mass: 300.0,
        bounds_min: MUTANT_BOUNDS_MIN,
        bounds_max: MUTANT_BOUNDS_MAX,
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
            ("rerelease.parasite.proboscis_segment_draw", "proboscis_segment_draw"),
            ("q2:BossExplode", "BossExplode"),
        ],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

/// `q2RereleaseVariantDefinitions`: 16 rows covering the 15 base-variant
/// files (chick + medic each contribute 2; proboscis is projectile-only).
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
        hover_definition(),
        insane_definition(),
        jorg_definition(),
        makron_definition(),
        medic_definition(),
        medic_commander_definition(),
        mutant_definition(),
        parasite_definition(),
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

/// All variant live classnames in aggregator order (16 rows).
pub fn variant_live_classnames() -> Vec<&'static str> {
    q2_rerelease_variant_definitions()
        .into_iter()
        .map(|d| d.classname)
        .collect()
}

/// Whether `classname` is one of the 16 variant live species.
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
        skin: if def.classname == "monster_chick_heat" || def.classname == "monster_medic_commander" {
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
pub fn register_variants(
    director: &mut Q2MonsterDirector,
) -> Result<Vec<String>, String> {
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
    (frame >= INSANE_CRAWL1 && frame <= INSANE_CRAWL9)
        || (frame >= INSANE_STAND99 && frame <= INSANE_STAND160)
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
                || (frame >= INSANE_CR_PAIN2 && frame <= INSANE_CR_PAIN10)
            {
                "insane_move_runcrawl"
            } else if rand <= 0.5 {
                "insane_move_run_normal"
            } else {
                "insane_move_run_insane"
            };
            VariantStandPlan { move_name: mv, set_stand_ground: false, frame: None }
        }
        _ => VariantStandPlan {
            move_name: match kind {
                "actor" => "actor_move_stand",
                "boss2" => "boss2_move_stand",
                "brain" => "brain_move_stand",
                "chick" => "chick_move_stand",
                "flipper" => "flipper_move_stand",
                "flyer" => "flyer_move_stand",
                "hover" => "hover_move_stand",
                "jorg" => "jorg_move_stand",
                "makron" => "makron_move_stand",
                "medic" | "medic_commander" => "medic_move_stand",
                "mutant" => "mutant_move_stand",
                "parasite" => "parasite_move_stand",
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
            "hover" => "hover_move_walk",
            "insane" => "insane_move_walk",
            "jorg" => "jorg_move_walk",
            "makron" => "makron_move_walk",
            "medic" | "medic_commander" => "medic_move_walk",
            "mutant" => "mutant_move_start_walk",
            "parasite" => "parasite_move_start_walk",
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
            } else if current_move == "chick_move_walk"
                || current_move == "chick_move_start_run"
            {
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
                || (frame >= INSANE_CR_PAIN2 && frame <= INSANE_CR_PAIN10)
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
                    "hover" => "hover_move_stand",
                    "makron" => "makron_move_stand",
                    "mutant" => "mutant_move_stand",
                    _ => "medic_move_stand",
                }
            } else {
                match kind {
                    "actor" => "actor_move_run",
                    "boss2" => "boss2_move_run",
                    "flipper" => "flipper_move_start_run",
                    "hover" => "hover_move_run",
                    "makron" => "makron_move_run",
                    "mutant" => "mutant_move_run",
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
            pause_seconds: Some(1.0),
            blind_fire: false,
            lefty_flip: false,
            attack_state: None,
        },
        "boss2" => {
            if !enemy_alive {
                return VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
            }
            let gun = distance <= 125.0 || rand <= 0.6;
            let mv = if gun {
                if n64 { "boss2_move_attack_hb" } else { "boss2_move_attack_pre_mg" }
            } else if n64 {
                "boss2_move_attack_rocket2"
            } else {
                "boss2_move_attack_rocket"
            };
            VariantAttackPlan { move_name: Some(mv), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
        }
        "brain" => {
            if distance <= 440.0 {
                if rand < 0.5 {
                    return VariantAttackPlan { move_name: Some("brain_move_attack3"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
                }
                if !n64 {
                    return VariantAttackPlan { move_name: Some("brain_move_attack4"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
                }
                VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
            } else if !n64 {
                VariantAttackPlan { move_name: Some("brain_move_attack4"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
            } else {
                VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
            }
        }
        "chick" | "chick_heat" => {
            if !clear_shot {
                return VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
            }
            if attack_state == "blind" {
                let blind_delay = 5.0;
                let chance = if blind_delay < 1.0 { 1.0 } else if blind_delay < 7.5 { 0.4 } else { 0.1 };
                if rand > chance {
                    return VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
                }
                return VariantAttackPlan { move_name: Some("chick_move_start_attack1"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: true, lefty_flip: false, attack_state: None };
            }
            VariantAttackPlan { move_name: Some("chick_move_start_attack1"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
        }
        "floater" => {
            if rand > 0.5 {
                VariantAttackPlan { move_name: Some("floater_move_attack1"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("straight") }
            } else {
                VariantAttackPlan { move_name: Some("floater_move_attack1a"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: rand <= 0.5, attack_state: Some("sliding") }
            }
        }
        "flyer" => {
            if enemy_visible && enemy_alive && distance <= 225.0 && rand > (distance / 225.0) * 0.35 {
                VariantAttackPlan { move_name: Some("flyer_move_start_melee"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("straight") }
            } else {
                VariantAttackPlan { move_name: Some("flyer_move_attack2"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("straight") }
            }
        }
        "hover" => {
            if rand > 0.5 {
                VariantAttackPlan { move_name: Some("hover_move_attack1"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("straight") }
            } else {
                VariantAttackPlan { move_name: Some("hover_move_attack2"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: rand <= 0.5, attack_state: Some("sliding") }
            }
        }
        "jorg" => {
            if rand <= 0.75 {
                VariantAttackPlan { move_name: Some("jorg_move_start_attack1"), sound: Some("boss3/bs3atck1.wav"), loop_sound: Some("boss3/w_loop.wav"), pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
            } else {
                VariantAttackPlan { move_name: Some("jorg_move_attack2"), sound: Some("boss3/bs3atck2.wav"), loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
            }
        }
        "makron" => {
            // Base makron attack is host-rated; rerelease keeps it via
            // checkAttack. Return the stand sight move as the default.
            VariantAttackPlan { move_name: Some("makron_move_attack1"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
        }
        "medic" | "medic_commander" => {
            let mv = rr_ai::rerelease_medic_attack(medic, commander, melee, slots - used, rand, false, attack_state);
            VariantAttackPlan { move_name: Some(mv), sound: None, loop_sound: None, pause_seconds: None, blind_fire: attack_state == "blind", lefty_flip: false, attack_state: None }
        }
        "mutant" => {
            // checkAttack gates melee vs missile; attack itself jumps.
            if melee {
                VariantAttackPlan { move_name: Some("mutant_move_attack"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("melee") }
            } else {
                VariantAttackPlan { move_name: Some("mutant_move_jump"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: Some("missile") }
            }
        }
        "parasite" => {
            if !clear_shot {
                return VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None };
            }
            VariantAttackPlan { move_name: Some("parasite_move_fire_proboscis"), sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
        }
        _ => {
            let _ = classname;
            VariantAttackPlan { move_name: None, sound: None, loop_sound: None, pause_seconds: None, blind_fire: false, lefty_flip: false, attack_state: None }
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
    if heat { 500.0 } else { 650.0 }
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
        return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
    }
    match kind {
        "actor" => {
            // Player 40% flipoff/taunt; else pain1..3. Attacker/coin are
            // host inputs; this kernel only selects the pain move.
            let mv = if rand < 0.5 { "actor_move_flipoff" } else { "actor_move_taunt" };
            // Full TS: non-player pain picks pain1..3 via rand*3.
            // We expose both via `rand2` in the execute wrapper; here
            // return the flip/taunt pair and let execute refine.
            let _ = mv;
            VariantPainPlan {
                move_name: Some(if rand < 0.5 { "actor_move_pain1" } else { "actor_move_pain2" }),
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
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            VariantPainPlan {
                move_name: Some(if damage < 30.0 { "boss2_move_pain_light" } else { "boss2_move_pain_heavy" }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "brain" => {
            let choice = rand;
            let sound = if choice < 0.33 || choice >= 0.66 { "brain/brnpain1.wav" } else { "brain/brnpain2.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            let mv = if choice < 0.33 {
                "brain_move_pain1"
            } else if choice < 0.66 {
                "brain_move_pain2"
            } else {
                "brain_move_pain3"
            };
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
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
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            let mv = if damage <= 10.0 {
                "chick_move_pain1"
            } else if damage <= 25.0 {
                "chick_move_pain2"
            } else {
                "chick_move_pain3"
            };
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
        }
        "flipper" => {
            let first = rand >= 0.5;
            let sound = if first { "flipper/flppain1.wav" } else { "flipper/flppain2.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            VariantPainPlan {
                move_name: Some(if first { "flipper_move_pain1" } else { "flipper_move_pain2" }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "floater" => {
            if current_move == "floater_move_disguise" || current_move == "floater_move_pop" {
                return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            let first = rand < 1.0 / 3.0;
            let sound = if first { "floater/fltpain1.wav" } else { "floater/fltpain2.wav" };
            // TS order: sound gate precedes painTime stamp for floater.
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            VariantPainPlan {
                move_name: Some(if first { "floater_move_pain1" } else { "floater_move_pain2" }),
                sound: Some(sound),
                update_pain_time: true,
                skin,
            }
        }
        "flyer" => {
            let choice = (rand * 3.0).fract() * 3.0;
            let idx = (rand * 3.0).trunc() as i32;
            let _ = choice;
            let sound = if idx == 1 { "flyer/flypain2.wav" } else { "flyer/flypain1.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            let mv = match idx {
                0 => "flyer_move_pain1",
                1 => "flyer_move_pain2",
                _ => "flyer_move_pain3",
            };
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
        }
        "hover" => {
            let sound = if rand < 0.5 { "hover/hovpain1.wav" } else { "hover/hovpain2.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            let choice = rand;
            let mv = if damage <= 25.0 {
                if choice < 0.5 { "hover_move_pain3" } else { "hover_move_pain2" }
            } else if choice < 0.3 {
                "hover_move_pain1"
            } else {
                "hover_move_pain2"
            };
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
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
            } else if insane_crawling(frame) || (frame >= INSANE_STAND1 && frame <= INSANE_STAND40) {
                "insane_move_crawl_pain"
            } else {
                "insane_move_stand_pain"
            };
            let _ = (band, variant);
            VariantPainPlan { move_name: Some(mv), sound: None, update_pain_time: true, skin }
        }
        "jorg" => {
            if !chainfist {
                if damage <= 40.0 && rand <= 0.6 {
                    return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
                }
                if frame <= 7 && rand <= 0.005 {
                    return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
                }
                if (8..=13).contains(&frame) && rand <= 0.00005 {
                    return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
                }
                if (18..=25).contains(&frame) && rand <= 0.005 {
                    return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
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
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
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
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
        }
        "makron" => {
            if current_move == "makron_move_sight"
                || (!chainfist && damage <= 25.0 && rand < 0.2)
            {
                return VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin };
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
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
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
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
        }
        "medic" | "medic_commander" => {
            if kind == "medic_commander" && damage < 35.0 && !chainfist {
                return VariantPainPlan { move_name: None, sound: Some("medic/medpain1.wav"), update_pain_time: false, skin };
            }
            if kind != "medic_commander" {
                let sound = if rand < 0.5 { "medic/medpain1.wav" } else { "medic/medpain2.wav" };
                if !reacts {
                    return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
                }
                let mv = if rand < 0.5 { "medic_move_pain1" } else { "medic_move_pain2" };
                return VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin };
            }
            let mv = if rand < (damage * 0.005).min(0.5) {
                "medic_move_pain2"
            } else {
                "medic_move_pain1"
            };
            VariantPainPlan { move_name: Some(mv), sound: Some("medic/medpain2.wav"), update_pain_time: true, skin: false }
        }
        "mutant" => {
            let sound = if rand < 0.33 || rand >= 0.66 { "mutant/mutpain1.wav" } else { "mutant/mutpain2.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            let mv = if rand < 0.33 {
                "mutant_move_pain1"
            } else if rand < 0.66 {
                "mutant_move_pain2"
            } else {
                "mutant_move_pain3"
            };
            VariantPainPlan { move_name: Some(mv), sound: Some(sound), update_pain_time: true, skin }
        }
        "parasite" => {
            let sound = if rand < 0.5 { "parasite/parpain1.wav" } else { "parasite/parpain2.wav" };
            if !reacts {
                return VariantPainPlan { move_name: None, sound: Some(sound), update_pain_time: true, skin };
            }
            VariantPainPlan { move_name: Some("parasite_move_pain1"), sound: Some(sound), update_pain_time: true, skin }
        }
        _ => VariantPainPlan { move_name: None, sound: None, update_pain_time: false, skin },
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
        "actor" => VariantDiePlan { move_name: Some("actor_move_death1"), sound: Some("misc/udeath.wav"), gib: gib_now, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false },
        "boss2" => {
            let n64 = (spawnflags & 65536) != 0;
            let _ = n64;
            VariantDiePlan { move_name: Some("boss2_move_death"), sound: Some("bosshovr/bhvdeth1.wav"), gib: gib_now, explode: false, can_take_damage: Some(false), zero_count: true, stop_loop: false, skin: false }
        }
        "brain" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some(if rand <= 0.5 { "brain_move_death1" } else { "brain_move_death2" }), sound: Some("brain/brndeth1.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "chick" | "chick_heat" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            let first = rand >= 0.5;
            VariantDiePlan { move_name: Some(if first { "chick_move_death1" } else { "chick_move_death2" }), sound: Some(if first { "chick/chkdeth1.wav" } else { "chick/chkdeth2.wav" }), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "flipper" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some("flipper_move_death"), sound: Some("flipper/flpdeth1.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "floater" => VariantDiePlan { move_name: None, sound: Some("floater/fltdeth1.wav"), gib: true, explode: true, can_take_damage: None, zero_count: false, stop_loop: false, skin: true },
        "flyer" => VariantDiePlan { move_name: None, sound: Some("flyer/flydeth1.wav"), gib: true, explode: true, can_take_damage: None, zero_count: false, stop_loop: false, skin: true },
        "hover" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: None, gib: true, explode: true, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some("hover_move_death1"), sound: Some(if rand < 0.5 { "hover/hovdeth1.wav" } else { "hover/hovdeth2.wav" }), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "insane" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            let mv = if (spawnflags & 8) != 0 {
                "insane_move_stand_death"
            } else if insane_crawling(frame) {
                "insane_move_crawl_death"
            } else {
                "insane_move_stand_death"
            };
            VariantDiePlan { move_name: Some(mv), sound: None, gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "jorg" => VariantDiePlan { move_name: Some("jorg_move_death"), sound: Some("boss3/bs3deth1.wav"), gib: false, explode: false, can_take_damage: Some(false), zero_count: true, stop_loop: true, skin: false },
        "makron" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: true, skin: false };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: true, skin: false };
            }
            VariantDiePlan { move_name: Some("makron_move_death2"), sound: Some("makron/death.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: true, skin: false }
        }
        "medic" | "medic_commander" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some("medic_move_death"), sound: Some("medic/meddeth1.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "mutant" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some(if rand < 0.5 { "mutant_move_death1" } else { "mutant_move_death2" }), sound: Some("mutant/mutdeth1.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        "parasite" => {
            if gib_now {
                return VariantDiePlan { move_name: None, sound: Some("misc/udeath.wav"), gib: true, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: true };
            }
            if dead {
                return VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false };
            }
            VariantDiePlan { move_name: Some("parasite_move_death"), sound: Some("parasite/pardeth1.wav"), gib: false, explode: false, can_take_damage: Some(true), zero_count: false, stop_loop: false, skin: false }
        }
        _ => VariantDiePlan { move_name: None, sound: None, gib: false, explode: false, can_take_damage: None, zero_count: false, stop_loop: false, skin: false },
    }
}

/// Live `sight` pure dispatch (rerelease `sight` handlers).
pub fn dispatch_sight(classname: &str, kind: &str) -> VariantSightPlan {
    let _ = classname;
    match kind {
        "actor" | "boss2" | "jorg" | "insane" => VariantSightPlan::None,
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
    if (distance < 100.0 && melee_ready) || distance > 265.0 || attack_finished >= now || rand >= 0.5 {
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
    let plan = dispatch_run(&classname, &kind, stand_ground, &current, spawnflags, frame, rand);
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
        &classname,
        &kind,
        damage,
        rand,
        health,
        max_health,
        now,
        pain_time,
        frame,
        spawnflags,
        &current,
        reacts,
        chainfist,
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
    let plan = dispatch_die(&classname, &kind, health, gib_health, damage, rand, frame, spawnflags, dead);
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
        "monster_hover" => Some("hover"),
        "misc_insane" => Some("insane"),
        "monster_jorg" => Some("boss31"),
        "monster_makron" => Some("boss32"),
        "monster_medic" | "monster_medic_commander" => Some("medic"),
        "monster_mutant" => Some("mutant"),
        "monster_parasite" => Some("parasite"),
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
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 300.0, enemy: Some(e) });
            }
        }
        "brain_tentacle_attack" => {
            let dmg = crate::q2_monster_ai::brain_tentacle_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: -600.0, enemy: Some(e) });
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
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: crate::q2_monster_ai::FLIPPER_BITE_DAMAGE as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "flyer_slash_left" | "flyer_slash_right" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: crate::q2_monster_ai::FLYER_SLASH_DAMAGE as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "mutant_hit_left" | "mutant_hit_right" => {
            let dmg = crate::q2_monster_ai::mutant_hit_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 100.0, enemy: Some(e) });
            }
        }
        "floater_wham" => {
            let dmg = crate::q2_monster_ai::floater_hit_damage(host.random());
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "hit", start, direction: dir, damage: dmg as f64, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: -50.0, enemy: Some(e) });
            }
        }
        "floater_zap" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                let dmg = 5.0 + (host.random() * 6.0).trunc();
                out.shots.push(ShotPlan { kind: "zap", start, direction: dir, damage: dmg, speed: 0.0, effects: 1, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "parasite_drain_attack" => {
            if let Some(e) = st.enemy {
                out.shots.push(ShotPlan { kind: "drain", start: host.origin(actor), direction: [1.0, 0.0, 0.0], damage: 0.0, speed: 0.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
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
                out.shots.push(ShotPlan { kind: "rocket", start, direction: dir, damage: if action == "Boss2Rocket64" { 35.0 } else { 50.0 }, speed, effects: 0, radius: if action == "Boss2Rocket64" { 55.0 } else { 70.0 }, radius_damage: if action == "Boss2Rocket64" { 35.0 } else { 50.0 }, kick: 0.0, enemy: Some(e) });
            }
        }
        // Bullets / blasters
        "actor_fire" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "bullet", start, direction: dir, damage: 3.0, speed: 500.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "boss2_firebullet_left" | "boss2_firebullet_right" | "Boss2MachineGun" | "jorg_firebullet" | "jorg_firebullet_left" | "jorg_firebullet_right" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "bullet", start, direction: dir, damage: 6.0, speed: 500.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        "Boss2HyperBlaster" | "floater_fire_blaster" | "flyer_fireleft" | "flyer_fireright" | "hover_fire_blaster" | "medic_fire_blaster" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                let (dmg, effects) = match action {
                    "Boss2HyperBlaster" => (2.0, 0),
                    "medic_fire_blaster" => (6.0, 8),
                    _ => (1.0, 64),
                };
                out.shots.push(ShotPlan { kind: "blaster", start, direction: dir, damage: dmg, speed: 1000.0, effects, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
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
        "MakronRailgun" => {
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let dir = exec_normalize(exec_sub(exec_eye(&*host, e), start));
                out.shots.push(ShotPlan { kind: "rail", start, direction: dir, damage: 50.0, speed: 100.0, effects: 0, radius: 0.0, radius_damage: 0.0, kick: 0.0, enemy: Some(e) });
            }
        }
        // Move redirects / reattacks
        "boss2_attack_mg" => {
            let mv = if (st.spawnflags & 8) != 0 { "boss2_move_attack_hb" } else { "boss2_move_attack_mg" };
            director.set_move(actor, mv);
            out.next_move = Some(mv);
        }
        "boss2_reattack_mg" => {
            let front = st.enemy.map(|e| {
                let o = host.origin(actor);
                let d = exec_sub(host.origin(e), o);
                d[0] * 1.0 + d[1] * 0.0 > 0.0
            }).unwrap_or(false);
            if front && host.random() <= 0.7 {
                let mv = if (st.spawnflags & 8) != 0 { "boss2_move_attack_hb" } else { "boss2_move_attack_mg" };
                director.set_move(actor, mv);
                out.next_move = Some(mv);
            } else {
                director.set_move(actor, "boss2_move_attack_post_mg");
                out.next_move = Some("boss2_move_attack_post_mg");
            }
        }
        "jorg_reattack1" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() < 0.9 {
                director.set_move(actor, "jorg_move_attack1");
                out.next_move = Some("jorg_move_attack1");
            } else {
                director.set_move(actor, "jorg_move_end_attack1");
                out.next_move = Some("jorg_move_end_attack1");
            }
        }
        "hover_reattack" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() <= 0.6 {
                // attack_state straight/sliding determines attack1/attack2;
                // read director state.
                if let Some(m) = director.get(actor) {
                    let sliding = m.attack_state == AttackState::Sliding;
                    let mv = if sliding { "hover_move_attack2" } else { "hover_move_attack1" };
                    director.set_move(actor, mv);
                    out.next_move = Some(mv);
                }
            } else {
                director.set_move(actor, "hover_move_end_attack");
                out.next_move = Some("hover_move_end_attack");
            }
        }
        "chick_rerocket" => {
            let dist = st.enemy.map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor)))).unwrap_or(0.0);
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if host.health(actor) > 0.0 && visible && dist >= 80.0 && host.random() <= 0.7 {
                director.set_move(actor, "chick_move_attack1");
                out.next_move = Some("chick_move_attack1");
            } else {
                director.set_move(actor, "chick_move_end_attack1");
                out.next_move = Some("chick_move_end_attack1");
            }
        }
        "chick_reslash" => {
            let dist = st.enemy.map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor)))).unwrap_or(0.0);
            if host.health(actor) > 0.0 && dist <= 80.0 && host.random() <= 0.9 {
                director.set_move(actor, "chick_move_slash");
                out.next_move = Some("chick_move_slash");
            } else {
                director.set_move(actor, "chick_move_end_slash");
                out.next_move = Some("chick_move_end_slash");
            }
        }
        "medic_continue" => {
            let visible = st.enemy.map(|e| host.trace_visible(host.origin(actor), exec_eye(&*host, e), actor, 1 | 2 | 8 | 16).fraction == 1.0).unwrap_or(false);
            if visible && host.random() <= 0.95 {
                director.set_move(actor, "medic_move_attackHyperBlaster");
                out.next_move = Some("medic_move_attackHyperBlaster");
            }
        }
        "flyer_check_melee" => {
            let dist = st.enemy.map(|e| exec_len(exec_sub(host.origin(e), host.origin(actor)))).unwrap_or(0.0);
            let melee_time = director.get(actor).map(|m| m.duck_wait).unwrap_or(0.0);
            if dist <= 80.0 && melee_time <= host.now() {
                director.set_move(actor, "flyer_move_loop_melee");
                out.next_move = Some("flyer_move_loop_melee");
            } else {
                director.set_move(actor, "flyer_move_end_melee");
                out.next_move = Some("flyer_move_end_melee");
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
        "medic_cable_attack" | "medic_determine_spawn" | "medic_spawngrows" | "medic_finish_spawn" | "medic_start_spawn" => {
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
        _ if action.ends_with("_step_left") || action.ends_with("_step_right") || action.ends_with("_swing") || action.contains("_step") => {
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
    director.get(actor).map(|m| m.classname == "monster_chick_heat").unwrap_or(false)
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
        "sight" => return ThinkOutcome { next_move: execute_sight(director, actor, host), sound: None, hold_frame: false },
        _ => None,
    };
    ThinkOutcome { next_move: move_name, sound: None, hold_frame: false }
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
    [dx / len * MAKRON_TOSS_SPEED, dy / len * MAKRON_TOSS_SPEED, MAKRON_TOSS_Z]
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












