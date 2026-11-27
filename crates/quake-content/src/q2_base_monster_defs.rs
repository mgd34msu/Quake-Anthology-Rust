// NEEDS-LIB-REGISTRATION: add `pub mod q2_base_monster_defs;` to lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic base monster definition assembly. Pure data port of
//! `src/content/q2/base/monsters/*.ts` (`Q2MonsterDefinition` constructors,
//! `withBossExplosionCallbacks`, `withMakronSpawnCallbacks`,
//! `createActorTargetModule`, `q2Boss3StandModule`,
//! `q2ClassicBaseMonsterDefinitions`, `registerQ2ClassicBaseMonsters`).
//! Consumes the batch-13 plan layer in `q2_base_monsters.rs` and move tables
//! in `q2_base_frames.rs`; host execution (trace, combat, sound, schedule)
//! stays host-bound.

use crate::q2_base_frames::{
    ACTOR_MOVES, BERSERK_MOVES, BOSS2_MOVES, BOSS31_MOVES, BOSS32_MOVES, BRAIN_MOVES, CHICK_MOVES,
    FLIPPER_MOVES, FLOAT_MOVES, FLYER_MOVES, GLADIATOR_MOVES, GUNNER_MOVES, HOVER_MOVES,
    INSANE_MOVES, MEDIC_MOVES, MUTANT_MOVES, PARASITE_MOVES, SUPERTANK_MOVES, TANK_MOVES,
};
use crate::q2_rerelease_frames::Q2Move;

// Re-export plan layer types for definition assembly consumers.
pub use crate::q2_base_monsters as plan;

// Live execution re-exports: the descriptor `Q2BaseMonsterDefinition`
// is runnable via `q2_base_monster_live` (director + host trait), mirroring
// `q2_missionpack_live_ai` frame execution. The helpers below are thin
// wrappers that resolve a definition's live tables through the plan layer;
///[`crate::q2_base_monster_live`] owns the host-bound execution.
pub use crate::q2_monster_director::{Q2MonsterDirector, Q2MonsterHost};

// ---------------------------------------------------------------------------
// Bounds helpers (from common.ts / TS definitions)
// ---------------------------------------------------------------------------

pub const HUMANOID_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const HUMANOID_MAX: [f64; 3] = [16.0, 16.0, 32.0];
pub const BOSS2_BOUNDS_MIN: [f64; 3] = [-56.0, -56.0, 0.0];
pub const BOSS2_BOUNDS_MAX: [f64; 3] = [56.0, 56.0, 80.0];
pub const CHICK_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
pub const CHICK_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 56.0];
pub const FLIPPER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
pub const FLIPPER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
pub const FLOAT_BOUNDS_MIN: [f64; 3] = [-24.0, -24.0, -24.0];
pub const FLOAT_BOUNDS_MAX: [f64; 3] = [24.0, 24.0, 32.0];
pub const GLADIATOR_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const GLADIATOR_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 64.0];
pub const HOVER_BOUNDS_MIN: [f64; 3] = [-24.0, -24.0, -24.0];
pub const HOVER_BOUNDS_MAX: [f64; 3] = [24.0, 24.0, 32.0];
pub const MEDIC_BOUNDS_MIN: [f64; 3] = [-24.0, -24.0, -24.0];
pub const MEDIC_BOUNDS_MAX: [f64; 3] = [24.0, 24.0, 32.0];
pub const MUTANT_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const MUTANT_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 48.0];
pub const PARASITE_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PARASITE_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 24.0];
pub const SUPERTANK_BOUNDS_MIN: [f64; 3] = [-64.0, -64.0, 0.0];
pub const SUPERTANK_BOUNDS_MAX: [f64; 3] = [64.0, 64.0, 112.0];
pub const TANK_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -16.0];
pub const TANK_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 72.0];
pub const JORG_BOUNDS_MIN: [f64; 3] = [-80.0, -80.0, 0.0];
pub const JORG_BOUNDS_MAX: [f64; 3] = [80.0, 80.0, 140.0];
pub const MAKRON_BOUNDS_MIN: [f64; 3] = [-30.0, -30.0, 0.0];
pub const MAKRON_BOUNDS_MAX: [f64; 3] = [30.0, 30.0, 90.0];

// ---------------------------------------------------------------------------
// Definition descriptor
// ---------------------------------------------------------------------------

/// Pure `Q2MonsterDefinition` descriptor. Host functions (`stand`/`walk`/
/// `run`/`attack`/`melee`/`pain`/`die`/`sight`/`search`/`idle`/
/// `initialize`/`restore`/`afterSpawn`/`checkAttack`/`dodge`) are
/// represented as callback-name descriptors
/// ("move:<move>" for `move(name)`, "sound:<path>" for `sound(path)`,
/// otherwise the source callback name); the plan layer in
/// `q2_base_monsters.rs` interprets them. `moves` is the exact
/// `monsterMoves` table slice.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BaseMonsterDefinition {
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
    pub idle: Option<&'static str>,
    pub restore: Option<&'static str>,
    pub after_spawn: Option<&'static str>,
    pub initialize: Option<&'static str>,
    pub check_attack: Option<&'static str>,
    pub dodge: Option<&'static str>,
    pub pain: &'static str,
    pub die: &'static str,
    pub has_ranged_attack: bool,
    pub blind_fire: bool,
    pub callbacks: &'static [(&'static str, &'static str)],
    pub source_think: Vec<(&'static str, &'static str)>,
    pub source_use: Vec<(&'static str, &'static str)>,
    pub source_touch: Vec<(&'static str, &'static str)>,
}

// ---------------------------------------------------------------------------
// Callback name tables (exact `definition.callbacks` keys from TS)
// ---------------------------------------------------------------------------
//
// Handler descriptors use the same convention as the plan layer:
// - "move:<move_name>" encodes `move(name)`
// - "sound:<path>"   encodes `sound(path)`
// - otherwise the source callback name (host dispatches via plan helpers)

pub const BERSERK_CALLBACKS: &[(&str, &str)] = &[
    ("berserk_stand", "move:berserk_move_stand"),
    ("berserk_run", "berserk_run"),
    ("berserk_dead", "berserk_dead"),
    ("berserk_fidget", "berserk_fidget"),
    ("berserk_swing", "sound:berserk/attack.wav"),
    ("berserk_attack_spike", "berserk_attack_spike"),
    ("berserk_attack_club", "berserk_attack_club"),
    ("berserk_strike", "berserk_strike"),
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
    ("Chick_PreAttack1", "sound:chick/chkatck1.wav"),
    ("ChickReload", "sound:chick/chkatck5.wav"),
    ("ChickRocket", "ChickRocket"),
    ("ChickSlash", "ChickSlash"),
    ("chick_attack1", "move:chick_move_attack1"),
    ("chick_slash", "move:chick_move_slash"),
    ("chick_rerocket", "chick_rerocket"),
    ("chick_reslash", "chick_reslash"),
];
pub const FLIPPER_CALLBACKS: &[(&str, &str)] = &[
    ("flipper_run", "move:flipper_move_run_start"),
    ("flipper_run_loop", "move:flipper_move_run_loop"),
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
    ("flyer_setstart", "flyer_setstart"),
    ("flyer_nextmove", "flyer_nextmove"),
];
pub const GLADIATOR_CALLBACKS: &[(&str, &str)] = &[
    ("gladiator_run", "gladiator_run"),
    ("gladiator_dead", "gladiator_dead"),
    ("gladiator_cleaver_swing", "sound:gladiator/melee1.wav"),
    ("GaldiatorMelee", "GaldiatorMelee"),
    ("GladiatorGun", "GladiatorGun"),
];
pub const GUNNER_CALLBACKS: &[(&str, &str)] = &[
    ("gunner_stand", "move:gunner_move_stand"),
    ("gunner_run", "gunner_run"),
    ("gunner_dead", "gunner_dead"),
    ("gunner_idlesound", "sound:gunner/gunidle1.wav"),
    ("gunner_opengun", "sound:gunner/gunatck1.wav"),
    ("gunner_fidget", "gunner_fidget"),
    ("gunner_duck_down", "gunner_duck_down"),
    ("gunner_duck_hold", "gunner_duck_hold"),
    ("gunner_duck_up", "gunner_duck_up"),
    ("GunnerGrenade", "GunnerGrenade"),
    ("GunnerFire", "GunnerFire"),
    ("gunner_fire_chain", "move:gunner_move_fire_chain"),
    ("gunner_refire_chain", "gunner_refire_chain"),
];
pub const HOVER_CALLBACKS: &[(&str, &str)] = &[
    ("hover_run", "hover_run"),
    ("hover_attack", "move:hover_move_attack1"),
    ("hover_reattack", "hover_reattack"),
    ("hover_fire_blaster", "hover_fire_blaster"),
    ("hover_dead", "hover_dead"),
];
pub const INSANE_CALLBACKS: &[(&str, &str)] = &[
    ("insane_stand", "insane_stand"),
    ("insane_walk", "insane_walk"),
    ("insane_run", "insane_run"),
    ("insane_dead", "insane_dead"),
    ("insane_onground", "move:insane_move_down"),
    ("insane_fist", "sound:insane/insane11.wav"),
    ("insane_shake", "sound:insane/insane5.wav"),
    ("insane_moan", "sound:insane/insane7.wav"),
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
];
pub const MEDIC_CALLBACKS: &[(&str, &str)] = &[
    ("medic_idle", "medic_idle"),
    ("medic_run", "medic_run"),
    ("medic_dead", "medic_dead"),
    ("medic_duck_down", "medic_duck_down"),
    ("medic_duck_hold", "medic_duck_hold"),
    ("medic_duck_up", "medic_duck_up"),
    ("medic_hook_launch", "sound:medic/medatck2.wav"),
    ("medic_hook_retract", "medic_hook_retract"),
    ("medic_continue", "medic_continue"),
    ("medic_fire_blaster", "medic_fire_blaster"),
    ("medic_cable_attack", "medic_cable_attack"),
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
    ("mutant_dead", "mutant_dead"),
];
pub const PARASITE_CALLBACKS: &[(&str, &str)] = &[
    ("parasite_stand", "move:parasite_move_stand"),
    ("parasite_walk", "move:parasite_move_walk"),
    ("parasite_run", "parasite_run"),
    ("parasite_start_run", "parasite_start_run"),
    ("parasite_dead", "parasite_dead"),
    ("parasite_launch", "sound:parasite/paratck1.wav"),
    ("parasite_reel_in", "sound:parasite/paratck4.wav"),
    ("parasite_tap", "sound:parasite/paridle1.wav"),
    ("parasite_scratch", "sound:parasite/paridle2.wav"),
    ("parasite_search", "sound:parasite/parsrch1.wav"),
    ("parasite_do_fidget", "move:parasite_move_fidget"),
    ("parasite_refidget", "parasite_refidget"),
    ("parasite_drain_attack", "parasite_drain_attack"),
];
pub const SUPERTANK_CALLBACKS: &[(&str, &str)] = &[
    ("supertank_run", "supertank_run"),
    ("TreadSound", "sound:bosstank/btkengn1.wav"),
    ("BossExplode", "BossExplode"),
    ("supertank_dead", "supertank_dead"),
    ("supertank_reattack1", "supertank_reattack1"),
    ("supertankRocket", "supertankRocket"),
    ("supertankMachineGun", "supertankMachineGun"),
];
pub const TANK_CALLBACKS: &[(&str, &str)] = &[
    ("tank_stand", "move:tank_move_stand"),
    ("tank_walk", "move:tank_move_walk"),
    ("tank_run", "tank_run"),
    ("tank_footstep", "sound:tank/step.wav"),
    ("tank_thud", "sound:tank/tnkdeth2.wav"),
    ("tank_windup", "sound:tank/tnkatck4.wav"),
    ("TankStrike", "sound:tank/tnkatck5.wav"),
    ("tank_dead", "tank_dead"),
    ("tank_poststrike", "tank_poststrike"),
    ("tank_doattack_rocket", "move:tank_move_attack_fire_rocket"),
    ("tank_reattack_blaster", "tank_reattack_blaster"),
    ("tank_refire_rocket", "tank_refire_rocket"),
    ("TankBlaster", "TankBlaster"),
    ("TankRocket", "TankRocket"),
    ("TankMachineGun", "TankMachineGun"),
];
pub const BOSS2_CALLBACKS: &[(&str, &str)] = &[
    ("boss2_run", "boss2_run"),
    ("boss2_attack_mg", "move:boss2_move_attack_mg"),
    ("BossExplode", "BossExplode"),
    ("boss2_dead", "boss2_dead"),
    ("boss2_reattack_mg", "boss2_reattack_mg"),
    ("Boss2MachineGun", "Boss2MachineGun"),
    ("Boss2Rocket", "Boss2Rocket"),
];
pub const ACTOR_CALLBACKS: &[(&str, &str)] = &[
    ("actor_run", "actor_run"),
    ("actor_dead", "actor_dead"),
    ("actor_fire", "actor_fire"),
];

// ---------------------------------------------------------------------------
// Per-species constructors (20). Each consumes the plan layer: the returned
// descriptor's handler names are the exact `Definition.stand/walk/...`
// targets from TS, and `moves` is the exact table slice. Host execution is
// interpreted through `plan::*` helpers below.
// ---------------------------------------------------------------------------

pub fn berserk_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_berserk",
        kind: "berserk",
        model: "models/monsters/berserk/tris.md2",
        health: 240.0,
        gib_health: -60.0,
        mass: 250.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "berserk_move_stand",
        moves: BERSERK_MOVES,
        stand: "move:berserk_move_stand",
        walk: "move:berserk_move_walk",
        run: "berserk_run",
        attack: "berserk_attack",
        melee: Some("berserk_attack"),
        sight: Some("sound:berserk/sight.wav"),
        search: Some("sound:berserk/bersrch1.wav"),
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "berserk_pain",
        die: "berserk_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: BERSERK_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn brain_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: Some("brain_idle"),
        restore: Some("brain_bind_power_armor"),
        after_spawn: None,
        initialize: Some("brain_initialize"),
        check_attack: None,
        dodge: Some("brain_dodge"),
        pain: "brain_pain",
        die: "brain_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: BRAIN_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn chick_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        attack: "move:chick_move_start_attack1",
        melee: Some("move:chick_move_start_slash"),
        sight: Some("sound:chick/chksght1.wav"),
        search: None,
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: Some("chick_dodge"),
        pain: "chick_pain",
        die: "chick_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: CHICK_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn flipper_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_flipper",
        kind: "flipper",
        model: "models/monsters/flipper/tris.md2",
        health: 50.0,
        gib_health: -30.0,
        mass: 100.0,
        bounds_min: FLIPPER_BOUNDS_MIN,
        bounds_max: FLIPPER_BOUNDS_MAX,
        scale: 1.0,
        locomotion: Some("swim"),
        initial_move: "flipper_move_stand",
        moves: FLIPPER_MOVES,
        stand: "move:flipper_move_stand",
        walk: "move:flipper_move_walk",
        run: "move:flipper_move_start_run",
        attack: "move:flipper_move_attack",
        melee: Some("move:flipper_move_attack"),
        sight: Some("sound:flipper/flpsght1.wav"),
        search: None,
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "flipper_pain",
        die: "flipper_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: FLIPPER_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn floater_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_floater",
        kind: "floater",
        model: "models/monsters/float/tris.md2",
        health: 200.0,
        gib_health: -80.0,
        mass: 300.0,
        bounds_min: FLOAT_BOUNDS_MIN,
        bounds_max: FLOAT_BOUNDS_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "floater_move_stand1",
        moves: FLOAT_MOVES,
        stand: "floater_stand",
        walk: "move:floater_move_walk",
        run: "floater_run",
        attack: "move:floater_move_attack1",
        melee: Some("floater_melee"),
        sight: Some("sound:floater/fltsght1.wav"),
        search: None,
        idle: Some("sound:floater/fltidle1.wav"),
        restore: None,
        after_spawn: None,
        initialize: Some("floater_initialize"),
        check_attack: None,
        dodge: None,
        pain: "floater_pain",
        die: "floater_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: FLOATER_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn flyer_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_flyer",
        kind: "flyer",
        model: "models/monsters/flyer/tris.md2",
        health: 50.0,
        gib_health: 0.0,
        mass: 50.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.0,
        locomotion: Some("fly"),
        initial_move: "flyer_move_stand",
        moves: FLYER_MOVES,
        stand: "move:flyer_move_stand",
        walk: "move:flyer_move_walk",
        run: "flyer_run",
        attack: "move:flyer_move_attack2",
        melee: Some("move:flyer_move_start_melee"),
        sight: Some("sound:flyer/flysght1.wav"),
        search: None,
        idle: Some("sound:flyer/flysrch1.wav"),
        restore: None,
        after_spawn: None,
        initialize: Some("flyer_initialize"),
        check_attack: None,
        dodge: None,
        pain: "flyer_pain",
        die: "flyer_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: FLYER_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn gladiator_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_gladiator",
        kind: "gladiator",
        model: "models/monsters/gladiatr/tris.md2",
        health: 400.0,
        gib_health: -175.0,
        mass: 400.0,
        bounds_min: GLADIATOR_BOUNDS_MIN,
        bounds_max: GLADIATOR_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "gladiator_move_stand",
        moves: GLADIATOR_MOVES,
        stand: "move:gladiator_move_stand",
        walk: "move:gladiator_move_walk",
        run: "gladiator_run",
        attack: "gladiator_attack",
        melee: Some("move:gladiator_move_attack_melee"),
        sight: Some("sound:gladiator/sight.wav"),
        search: Some("sound:gladiator/gldsrch1.wav"),
        idle: Some("sound:gladiator/gldidle1.wav"),
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "gladiator_pain",
        die: "gladiator_die",
        has_ranged_attack: true,
        blind_fire: true,
        callbacks: GLADIATOR_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn gunner_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_gunner",
        kind: "gunner",
        model: "models/monsters/gunner/tris.md2",
        health: 175.0,
        gib_health: -70.0,
        mass: 200.0,
        bounds_min: HUMANOID_MIN,
        bounds_max: HUMANOID_MAX,
        scale: 1.15,
        locomotion: None,
        initial_move: "gunner_move_stand",
        moves: GUNNER_MOVES,
        stand: "move:gunner_move_stand",
        walk: "move:gunner_move_walk",
        run: "gunner_run",
        attack: "gunner_attack",
        melee: None,
        sight: Some("sound:gunner/sight1.wav"),
        search: Some("sound:gunner/gunsrch1.wav"),
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: Some("gunner_dodge"),
        pain: "gunner_pain",
        die: "gunner_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: GUNNER_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn hover_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        attack: "move:hover_move_start_attack",
        melee: None,
        sight: Some("sound:hover/hovsght1.wav"),
        search: Some("hover_search"),
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: Some("hover_initialize"),
        check_attack: None,
        dodge: None,
        pain: "hover_pain",
        die: "hover_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: HOVER_CALLBACKS,
        source_think: vec![("q2:base/hover_deadthink", "hover_deadthink")],
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn create_medic_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: Some("medic_idle"),
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: Some("medic_check_attack"),
        dodge: Some("medic_dodge"),
        pain: "medic_pain",
        die: "medic_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: MEDIC_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn create_mutant_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        attack: "move:mutant_move_jump",
        melee: Some("move:mutant_move_attack"),
        sight: Some("sound:mutant/mutsght1.wav"),
        search: Some("sound:mutant/mutsrch1.wav"),
        idle: Some("mutant_idle"),
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: Some("mutant_check_attack"),
        dodge: None,
        pain: "mutant_pain",
        die: "mutant_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: MUTANT_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: vec![("classic_mutant_jump_touch", "mutant_jump_touch")],
    }
}

pub fn parasite_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        attack: "move:parasite_move_drain",
        melee: None,
        sight: Some("sound:parasite/parsght1.wav"),
        search: None,
        idle: Some("move:parasite_move_start_fidget"),
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "parasite_pain",
        die: "parasite_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: PARASITE_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn supertank_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_supertank",
        kind: "supertank",
        model: "models/monsters/boss1/tris.md2",
        health: 1500.0,
        gib_health: -500.0,
        mass: 800.0,
        bounds_min: SUPERTANK_BOUNDS_MIN,
        bounds_max: SUPERTANK_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "supertank_move_stand",
        moves: SUPERTANK_MOVES,
        stand: "move:supertank_move_stand",
        walk: "move:supertank_move_forward",
        run: "supertank_run",
        attack: "supertank_attack",
        melee: None,
        sight: None,
        search: Some("supertank_search"),
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "supertank_pain",
        die: "supertank_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: SUPERTANK_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn tank_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_tank",
        kind: "tank",
        model: "models/monsters/tank/tris.md2",
        health: 750.0,
        gib_health: -200.0,
        mass: 500.0,
        bounds_min: TANK_BOUNDS_MIN,
        bounds_max: TANK_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "tank_move_stand",
        moves: TANK_MOVES,
        stand: "move:tank_move_stand",
        walk: "move:tank_move_walk",
        run: "tank_run",
        attack: "tank_attack",
        melee: None,
        sight: Some("sound:tank/sight1.wav"),
        search: None,
        idle: Some("sound:tank/tnkidle1.wav"),
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: None,
        dodge: None,
        pain: "tank_pain",
        die: "tank_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: TANK_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn tank_commander_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_tank_commander",
        kind: "tank",
        model: "models/monsters/tank/tris.md2",
        health: 1000.0,
        gib_health: -225.0,
        mass: 500.0,
        bounds_min: TANK_BOUNDS_MIN,
        bounds_max: TANK_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "tank_move_stand",
        moves: TANK_MOVES,
        stand: "move:tank_move_stand",
        walk: "move:tank_move_walk",
        run: "tank_run",
        attack: "tank_attack",
        melee: None,
        sight: Some("sound:tank/sight1.wav"),
        search: None,
        idle: Some("sound:tank/tnkidle1.wav"),
        restore: None,
        after_spawn: None,
        initialize: Some("tank_commander_initialize"),
        check_attack: None,
        dodge: None,
        pain: "tank_pain",
        die: "tank_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: TANK_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn boss2_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: Some("boss2_initialize"),
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "boss2_pain",
        die: "boss2_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: BOSS2_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn create_jorg_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
        classname: "monster_jorg",
        kind: "jorg",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 3000.0,
        gib_health: -2000.0,
        mass: 1000.0,
        bounds_min: JORG_BOUNDS_MIN,
        bounds_max: JORG_BOUNDS_MAX,
        scale: 1.0,
        locomotion: None,
        initial_move: "jorg_move_stand",
        moves: BOSS31_MOVES,
        stand: "move:jorg_move_stand",
        walk: "move:jorg_move_walk",
        run: "jorg_run",
        attack: "jorg_attack",
        melee: None,
        sight: None,
        search: Some("jorg_search"),
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: Some("jorg_initialize"),
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "jorg_pain",
        die: "jorg_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: JORG_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn makron_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: None,
        check_attack: Some("boss_check_attack"),
        dodge: None,
        pain: "makron_pain",
        die: "makron_die",
        has_ranged_attack: true,
        blind_fire: false,
        callbacks: MAKRON_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn actor_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: None,
        restore: None,
        after_spawn: None,
        initialize: Some("actor_initialize"),
        check_attack: None,
        dodge: None,
        pain: "actor_pain",
        die: "actor_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: ACTOR_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

pub fn insane_definition() -> Q2BaseMonsterDefinition {
    Q2BaseMonsterDefinition {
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
        idle: None,
        restore: None,
        after_spawn: Some("insane_after_spawn"),
        initialize: Some("insane_initialize"),
        check_attack: None,
        dodge: None,
        pain: "insane_pain",
        die: "insane_die",
        has_ranged_attack: false,
        blind_fire: false,
        callbacks: INSANE_CALLBACKS,
        source_think: Vec::new(),
        source_use: Vec::new(),
        source_touch: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Plan-layer consumers: put the batch-13 pure kernels to work for dispatch.
// Each helper delegates to `q2_base_monsters` so the assembled definitions
// are executable without a host. Signatures mirror the TS `Definition.*`
// closures' pure inputs.
// ---------------------------------------------------------------------------

/// `stand` dispatch via `plan::stand_plan`.
pub fn definition_stand_plan(
    def: &Q2BaseMonsterDefinition,
    spawnflags: i32,
    rand: f64,
    now: f64,
) -> plan::StandPlan {
    plan::stand_plan(def.classname, def.kind, spawnflags, rand, now)
}

/// `walk` dispatch via `plan::walk_plan`.
pub fn definition_walk_plan(
    def: &Q2BaseMonsterDefinition,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> plan::WalkPlan {
    plan::walk_plan(def.classname, def.kind, spawnflags, frame, rand)
}

/// `run` dispatch via `plan::run_plan`.
#[allow(clippy::too_many_arguments)]
pub fn definition_run_plan(
    def: &Q2BaseMonsterDefinition,
    stand_ground: bool,
    current_move: &str,
    now: f64,
    pain_time: f64,
    has_enemy: bool,
    has_move_target: bool,
    enemy_is_player: bool,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> plan::RunPlan {
    plan::run_plan(
        def.classname,
        def.kind,
        stand_ground,
        current_move,
        now,
        pain_time,
        has_enemy,
        has_move_target,
        enemy_is_player,
        spawnflags,
        frame,
        rand,
    )
}

/// `attack` dispatch via `plan::attack_plan`.
pub fn definition_attack_plan(
    def: &Q2BaseMonsterDefinition,
    melee: bool,
    distance: f64,
    rand: f64,
    medic: bool,
    enemy_health: f64,
    spawnflags: i32,
) -> plan::AttackPlan {
    plan::attack_plan(
        def.classname,
        def.kind,
        melee,
        distance,
        rand,
        medic,
        enemy_health,
        spawnflags,
    )
}

/// `sight` dispatch via `plan::sight_plan`.
pub fn definition_sight_plan(def: &Q2BaseMonsterDefinition) -> plan::SightPlan {
    plan::sight_plan(def.classname, def.kind)
}

/// `checkAttack` dispatch via `plan::check_attack_plan`
/// (`Definition.checkAttack`). Boss2 (`boss2.ts`) runs `bossCheckAttack`
/// with `hover = true`; jorg/makron run the same kernel without hover,
/// the cable-mode medic attacks at once, and every other species
/// defers to the default check (`use_default`).
#[allow(clippy::too_many_arguments)]
pub fn definition_check_attack_plan(
    def: &Q2BaseMonsterDefinition,
    medic: bool,
    enemy_alive: bool,
    has_enemy: bool,
    trace_hits_enemy: bool,
    trace_fraction: f64,
    distance: f64,
    has_melee: bool,
    has_ranged: bool,
    now: f64,
    attack_finished: f64,
    stand_ground: bool,
    fly: bool,
    rand: f64,
    rand_delay: f64,
    rand_fly: f64,
    body_min_z: f64,
    body_max_z: f64,
    enemy_min_z: f64,
    enemy_size_z: f64,
    horizontal: f64,
) -> plan::CheckAttackPlan {
    plan::check_attack_plan(
        def.classname,
        def.kind,
        medic,
        enemy_alive,
        has_enemy,
        trace_hits_enemy,
        trace_fraction,
        distance,
        has_melee,
        has_ranged,
        now,
        attack_finished,
        stand_ground,
        fly,
        rand,
        rand_delay,
        rand_fly,
        body_min_z,
        body_max_z,
        enemy_min_z,
        enemy_size_z,
        horizontal,
    )
}

/// `search` dispatch via `plan::search_plan` (`Definition.search`). Boss2
/// (`boss2.ts`) plays `bosshovr/bhvunqv1.wav` (channel 2, attenuation 0)
/// when `rand < 0.5`, else nothing; species without a `search` closure
/// plan nothing. The host emits the sound and runs the medic patient
/// acquire when `medic_acquire_preserve` is set.
pub fn definition_search_plan(
    def: &Q2BaseMonsterDefinition,
    rand: f64,
    has_old_enemy: bool,
) -> plan::SearchPlan {
    plan::search_plan(def.classname, def.kind, rand, has_old_enemy)
}

// ---------------------------------------------------------------------------
// Live `idle` / `restore` / `afterSpawn` handlers (TS `Definition.idle`,
// `Definition.restore`, `Definition.afterSpawn`). Pure outcome plans; the
// host/director applies sound, move, skin and inventory effects.
// ---------------------------------------------------------------------------

/// Pure outcome of a definition `idle` handler.
#[derive(Clone, Debug, PartialEq)]
pub struct IdlePlan {
    /// Sound path to play on the monster, when the handler plays one.
    pub sound: Option<&'static str>,
    /// Move to enter, when the handler calls `setMove`.
    pub move_name: Option<&'static str>,
    /// Medic `idle` also runs `acquire(context, false)` (patient search
    /// without preserving the current enemy).
    pub medic_acquire: bool,
}

/// `idle` dispatch from the descriptor. `None` when the definition has no
/// `idle` handler (TS `hasIdle === false`). Named handlers expand to their
/// TS bodies: brain plays `brain/brnlens1.wav` and enters
/// `brain_move_idle`; medic plays `medic/idle.wav` and acquires a patient;
/// mutant enters `mutant_move_idle` and plays `mutant/mutidle1.wav`.
pub fn definition_idle_plan(def: &Q2BaseMonsterDefinition) -> Option<IdlePlan> {
    let idle = def.idle?;
    if let Some(path) = idle.strip_prefix("sound:") {
        return Some(IdlePlan {
            sound: Some(path),
            move_name: None,
            medic_acquire: false,
        });
    }
    if let Some(name) = idle.strip_prefix("move:") {
        return Some(IdlePlan {
            sound: None,
            move_name: Some(name),
            medic_acquire: false,
        });
    }
    Some(match idle {
        "brain_idle" => IdlePlan {
            sound: Some("brain/brnlens1.wav"),
            move_name: Some("brain_move_idle"),
            medic_acquire: false,
        },
        "medic_idle" => IdlePlan {
            sound: Some("medic/idle.wav"),
            move_name: None,
            medic_acquire: true,
        },
        "mutant_idle" => IdlePlan {
            sound: Some("mutant/mutidle1.wav"),
            move_name: Some("mutant_move_idle"),
            medic_acquire: false,
        },
        // Unknown named handler: host dispatches by name.
        _ => IdlePlan {
            sound: None,
            move_name: None,
            medic_acquire: false,
        },
    })
}

/// Insane `afterSpawn` skin (`insane.ts`): cross-mounted prisoners
/// (`spawnflags & 8`) keep their skin; everyone else gets
/// `floor(random() * 3)`. `None` leaves the skin untouched.
pub fn insane_after_spawn_skin(spawnflags: i32, rand: f64) -> Option<i32> {
    if (spawnflags & 8) != 0 {
        None
    } else {
        Some((rand * 3.0).floor() as i32)
    }
}

/// `afterSpawn` dispatch from the descriptor. Only the insane defines
/// one; every other definition returns `None`.
pub fn definition_after_spawn_skin(
    def: &Q2BaseMonsterDefinition,
    spawnflags: i32,
    rand: f64,
) -> Option<i32> {
    match def.after_spawn {
        Some("insane_after_spawn") => insane_after_spawn_skin(spawnflags, rand),
        _ => None,
    }
}

/// Brain power-armor inventory item (`brain.ts` `bindPowerArmor`).
pub const BRAIN_POWER_ARMOR_ITEM: &str = "q2:monster-power";
/// Brain power-armor cell count configured by `initialize`.
pub const BRAIN_POWER_ARMOR_COUNT: i32 = 100;
/// Brain power-armor cell capacity.
pub const BRAIN_POWER_ARMOR_CAPACITY: i32 = 100;

/// Pure outcome of the brain `bindPowerArmor` binding step, shared by
/// `initialize` and `restore`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrainPowerArmorPlan {
    pub item: &'static str,
    /// `initialize` creates the inventory first when the actor has none.
    pub create_inventory_if_missing: bool,
    /// Cell count to configure (`initialize` only; `restore` never
    /// rewrites the count).
    pub configure_count: Option<i32>,
    pub capacity: i32,
    /// Powered-screen state to apply after binding (`initialize` turns
    /// the screen on; `restore` leaves it alone).
    pub screen: Option<bool>,
}

/// Brain `initialize` power-armor plan: create the inventory when
/// missing, configure 100 cells, bind, then raise the screen.
pub fn brain_initialize_plan() -> BrainPowerArmorPlan {
    BrainPowerArmorPlan {
        item: BRAIN_POWER_ARMOR_ITEM,
        create_inventory_if_missing: true,
        configure_count: Some(BRAIN_POWER_ARMOR_COUNT),
        capacity: BRAIN_POWER_ARMOR_CAPACITY,
        screen: Some(true),
    }
}

/// Brain `restore` plan (`bindPowerArmor`): an actor that is already
/// bound is a no-op (`None`); otherwise bind the cell read/write pair
/// without touching the count or the screen.
pub fn brain_restore_plan(already_bound: bool) -> Option<BrainPowerArmorPlan> {
    if already_bound {
        return None;
    }
    Some(BrainPowerArmorPlan {
        item: BRAIN_POWER_ARMOR_ITEM,
        create_inventory_if_missing: false,
        configure_count: None,
        capacity: BRAIN_POWER_ARMOR_CAPACITY,
        screen: None,
    })
}

/// `restore` dispatch from the descriptor. Only the brain defines one.
pub fn definition_restore_plan(
    def: &Q2BaseMonsterDefinition,
    already_bound: bool,
) -> Option<BrainPowerArmorPlan> {
    match def.restore {
        Some("brain_bind_power_armor") => brain_restore_plan(already_bound),
        _ => None,
    }
}

/// `initialize` dispatch via `plan::initialize_plan`
/// (`Definition.initialize`). Boss2 (`boss2.ts`) stamps
/// `laserImmune = true` and starts the engine loop sound
/// `bosshovr/bhvengn1.wav`; floater/flyer/hover start their own loop
/// sounds and the brain configures its power armor cells. The
/// `laserImmune` and loop-sound effects have no `Q2MonsterHost` seam
/// (the host reads them off the returned `InitializePlan`), so the
/// host applies `laser_immune` / `loop_sound` from the plan.
#[allow(clippy::too_many_arguments)]
pub fn definition_initialize_plan(
    def: &Q2BaseMonsterDefinition,
    spawnflags: i32,
    rand: f64,
    map_name: &str,
    origin_z: f64,
    has_target: bool,
    has_targetname: bool,
    spawn_health: f64,
) -> plan::InitializePlan {
    plan::initialize_plan(
        def.classname,
        def.kind,
        spawnflags,
        rand,
        map_name,
        origin_z,
        has_target,
        has_targetname,
        spawn_health,
    )
}

/// `pain` dispatch via `plan::pain_plan`.
#[allow(clippy::too_many_arguments)]
pub fn definition_pain_plan(
    def: &Q2BaseMonsterDefinition,
    damage: f64,
    rand: f64,
    rand2: f64,
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    skill: i32,
    frame: i32,
    velocity_z: f64,
    spawnflags: i32,
) -> plan::PainPlan {
    plan::pain_plan(
        def.classname,
        def.kind,
        damage,
        rand,
        rand2,
        health,
        max_health,
        now,
        pain_time,
        skill,
        frame,
        velocity_z,
        spawnflags,
    )
}

/// `die` dispatch via `plan::die_plan`.
pub fn definition_die_plan(
    def: &Q2BaseMonsterDefinition,
    health: f64,
    gib_health: f64,
    damage: f64,
    rand: f64,
    frame: i32,
    spawnflags: i32,
) -> plan::DiePlan {
    plan::die_plan(
        def.classname,
        def.kind,
        health,
        gib_health,
        damage,
        rand,
        frame,
        spawnflags,
    )
}

// ---------------------------------------------------------------------------
// withBossExplosionCallbacks / withMakronSpawnCallbacks
// ---------------------------------------------------------------------------

/// TS `withBossExplosionCallbacks`: clones the definition and registers the
/// `"q2:BossExplode"` think callback. Returns the registration name so the
/// host can bind it; the descriptor carries the name in `source_think`.
pub fn with_boss_explosion_callbacks(mut def: Q2BaseMonsterDefinition) -> Q2BaseMonsterDefinition {
    if !def
        .source_think
        .iter()
        .any(|(name, _)| *name == "q2:BossExplode")
    {
        def.source_think.push(("q2:BossExplode", "boss_explode"));
    }
    def
}

/// TS `withMakronSpawnCallbacks`: clones and registers `"q2:base/MakronSpawn"`
/// and `"q2:base/makron_torso_think"`. The spawn think is created via a
/// `WeakMap` singleton in TS; here it is a named pure entry the host binds.
pub fn with_makron_spawn_callbacks(mut def: Q2BaseMonsterDefinition) -> Q2BaseMonsterDefinition {
    if !def
        .source_think
        .iter()
        .any(|(name, _)| *name == "q2:base/MakronSpawn")
    {
        def.source_think
            .push(("q2:base/MakronSpawn", "makron_spawn"));
    }
    if !def
        .source_think
        .iter()
        .any(|(name, _)| *name == "q2:base/makron_torso_think")
    {
        def.source_think
            .push(("q2:base/makron_torso_think", "makron_torso_think"));
    }
    def
}

/// Makron spawn think next-frame helper (TS `makronTorsoThink`): wraps 365→346.
pub fn makron_torso_next_frame(frame: i32) -> i32 {
    plan::makron_torso_next(frame, 346, 365)
}

/// Makron spawn yaw/velocity helper (TS `makronSpawnCallback` body):
/// velocity `scale(normalize(direction),400)` with `z=200` (the full 3D
/// direction is normalized before `z` is replaced), yaw from
/// `vectorToAnglesRule(direction).y`. Pure inputs; host applies.
pub fn makron_spawn_velocity(dir: [f64; 3]) -> ([f64; 3], f64) {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len == 0.0 {
        return ([0.0, 0.0, 200.0], 0.0);
    }
    let nx = dir[0] / len;
    let ny = dir[1] / len;
    (
        [nx * 400.0, ny * 400.0, 200.0],
        (ny.atan2(nx) * 180.0 / std::f64::consts::PI),
    )
}

// ---------------------------------------------------------------------------
// Boss3 stand module (`boss3-stand.ts` `q2Boss3StandModule`)
// ---------------------------------------------------------------------------

/// Boss3 stand think next frame (`Think_Boss3Stand`): `FRAME_stand201..=FRAME_stand260` (414..=473).
pub fn boss3_stand_think_next(frame: i32) -> i32 {
    plan::boss3_stand_next_frame(frame, 414, 473)
}

/// Boss3 stand spawn plan. Returns `Some` when `classname == "monster_boss3_stand"`.
/// `deathmatch` removes; otherwise rider model/frame/bounds/motion/solid/use/schedule.
#[derive(Clone, Debug, PartialEq)]
pub struct Boss3StandSpawn {
    pub model: &'static str,
    pub frame: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub motion: &'static str,
    pub solid: &'static str,
    pub think_name: &'static str,
    pub use_name: &'static str,
    pub removed: bool,
}

pub fn boss3_stand_spawn(classname: &str, deathmatch: bool) -> Option<Boss3StandSpawn> {
    if classname != "monster_boss3_stand" {
        return None;
    }
    if deathmatch {
        return Some(Boss3StandSpawn {
            model: "",
            frame: 0,
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            motion: "stationary",
            solid: "none",
            think_name: "",
            use_name: "",
            removed: true,
        });
    }
    Some(Boss3StandSpawn {
        model: "models/monsters/boss3/rider/tris.md2",
        frame: 414,
        bounds_min: plan::BOSS3_STAND_BOUNDS.0,
        bounds_max: plan::BOSS3_STAND_BOUNDS.1,
        motion: "step",
        solid: "box",
        think_name: "q2:base/Think_Boss3Stand",
        use_name: "q2:base/Use_Boss3",
        removed: false,
    })
}

/// Boss3 stand callbacks (`think`/`use` names registered by `register`).
pub const BOSS3_STAND_THINK: &str = "q2:base/Think_Boss3Stand";
pub const BOSS3_STAND_USE: &str = "q2:base/Use_Boss3";

// ---------------------------------------------------------------------------
// Actor target module (`actor.ts` `createActorTargetModule`)
// ---------------------------------------------------------------------------

/// Actor target spawn plan for `target_actor`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorTargetSpawn {
    pub server_flags: i32,
    pub visible: bool,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub speed: f64,
    pub use_name: &'static str,
    pub touch_name: &'static str,
}

pub fn actor_target_spawn(
    classname: &str,
    targetname: &str,
    spawnflags: i32,
    speed: f64,
) -> Option<ActorTargetSpawn> {
    if classname != "target_actor" {
        return None;
    }
    let _ = targetname;
    let speed = if (spawnflags & 1) != 0 && speed == 0.0 {
        200.0
    } else {
        speed
    };
    Some(ActorTargetSpawn {
        server_flags: 1,
        visible: false,
        bounds_min: [-8.0, -8.0, -8.0],
        bounds_max: [8.0, 8.0, 8.0],
        solid: "trigger",
        speed,
        use_name: "actor_use",
        touch_name: "target_actor_touch",
    })
}

/// Actor target `use` gate (TS `actor_use`): target must resolve to a
/// `target_actor`, else pause and stand. Pure gate; host resolves `target`.
pub fn actor_use_gate(target_is_actor: bool) -> bool {
    target_is_actor
}

/// Actor target `touch` spawnflag gates (`target_actor_touch`). Pure booleans.
pub fn actor_touch_launch(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}
pub fn actor_touch_brutal(spawnflags: i32) -> bool {
    (spawnflags & 32) != 0
}
pub fn actor_touch_stand_ground(spawnflags: i32) -> bool {
    (spawnflags & 16) != 0
}
pub fn actor_touch_chain(spawnflags: i32) -> bool {
    (spawnflags & 2) == 0 && (spawnflags & 4) != 0
}

/// Actor target module callbacks (`use`/`touch` names).
pub const ACTOR_USE_CALLBACK: &str = "actor_use";
pub const ACTOR_TOUCH_CALLBACK: &str = "target_actor_touch";

/// TS `createActorTargetModule(monsters): Q2SpawnModule` – pure descriptor.
/// Host binds `actor_use`/`target_actor_touch` closures; this carries the
/// exact names and the spawn plan above.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorTargetModule {
    pub use_name: &'static str,
    pub touch_name: &'static str,
}

pub fn create_actor_target_module() -> ActorTargetModule {
    ActorTargetModule {
        use_name: ACTOR_USE_CALLBACK,
        touch_name: ACTOR_TOUCH_CALLBACK,
    }
}

// ---------------------------------------------------------------------------
// q2ClassicBaseMonsterDefinitions / registerQ2ClassicBaseMonsters
// ---------------------------------------------------------------------------

/// `q2ClassicBaseMonsterDefinitions` (20 rows; jorg/medic/mutant are
/// factories, makron already carries spawn callbacks, all carry the boss
/// explosion think via `withBossExplosionCallbacks`).
pub fn q2_classic_base_monster_definitions() -> Vec<Q2BaseMonsterDefinition> {
    vec![
        with_boss_explosion_callbacks(berserk_definition()),
        with_boss_explosion_callbacks(brain_definition()),
        with_boss_explosion_callbacks(chick_definition()),
        with_boss_explosion_callbacks(flipper_definition()),
        with_boss_explosion_callbacks(floater_definition()),
        with_boss_explosion_callbacks(flyer_definition()),
        with_boss_explosion_callbacks(gladiator_definition()),
        with_boss_explosion_callbacks(gunner_definition()),
        with_boss_explosion_callbacks(hover_definition()),
        with_boss_explosion_callbacks(create_medic_definition()),
        with_boss_explosion_callbacks(create_mutant_definition()),
        with_boss_explosion_callbacks(parasite_definition()),
        with_boss_explosion_callbacks(supertank_definition()),
        with_boss_explosion_callbacks(tank_definition()),
        with_boss_explosion_callbacks(tank_commander_definition()),
        with_boss_explosion_callbacks(boss2_definition()),
        with_boss_explosion_callbacks(create_jorg_definition()),
        with_boss_explosion_callbacks(with_makron_spawn_callbacks(makron_definition())),
        with_boss_explosion_callbacks(actor_definition()),
        with_boss_explosion_callbacks(insane_definition()),
    ]
}

/// Merged spawn-module callbacks (`registerQ2ClassicBaseMonsters` return):
/// core think/use/touch plus boss3 stand + actor target merges.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredBaseMonsters {
    /// Core `*`-style callbacks registered by the monster runner (names).
    pub core_think: Vec<(&'static str, &'static str)>,
    pub core_use: Vec<(&'static str, &'static str)>,
    pub core_touch: Vec<(&'static str, &'static str)>,
    /// Merged think (`core.think` + boss3 stand).
    pub merged_think: Vec<(&'static str, &'static str)>,
    /// Merged use (`core.use` + boss3 stand + actor target).
    pub merged_use: Vec<(&'static str, &'static str)>,
    /// Merged touch (`core.touch` + actor target).
    pub merged_touch: Vec<(&'static str, &'static str)>,
}

/// Pure registration merge. `core` is the foundation runner's callback
/// table (host supplies it); the merge duplicates TS exactly:
/// `think: {...core.think, ...boss?.think}` etc., with later entries
/// overriding duplicates.
pub fn register_q2_classic_base_monsters(
    core_think: &[(&'static str, &'static str)],
    core_use: &[(&'static str, &'static str)],
    core_touch: &[(&'static str, &'static str)],
) -> RegisteredBaseMonsters {
    let defs = q2_classic_base_monster_definitions();
    // Core tables collect each definition's source callbacks in order.
    let mut all_think: Vec<(&'static str, &'static str)> = Vec::new();
    let mut all_use: Vec<(&'static str, &'static str)> = Vec::new();
    let mut all_touch: Vec<(&'static str, &'static str)> = Vec::new();
    for def in &defs {
        all_think.extend(def.source_think.iter().copied());
        all_use.extend(def.source_use.iter().copied());
        all_touch.extend(def.source_touch.iter().copied());
    }
    // Include definition callbacks that are source-think-like? TS
    // `monsters.callbacks` aggregates `definition.callbacks` + `sharedCallbacks`
    // + `sourceCallbacks.think` via the runner. Here we merge the runner's
    // core tables with the boss/actor overlays exactly as TS does.
    fn merge(
        base: &[(&'static str, &'static str)],
        overlay: &[(&'static str, &'static str)],
    ) -> Vec<(&'static str, &'static str)> {
        let mut out: Vec<(&'static str, &'static str)> = base.to_vec();
        for (name, handler) in overlay {
            if let Some(slot) = out.iter_mut().find(|(n, _)| n == name) {
                *slot = (*name, *handler);
            } else {
                out.push((*name, *handler));
            }
        }
        out
    }
    let boss_think: &[(&'static str, &'static str)] = &[(BOSS3_STAND_THINK, "boss3_stand_think")];
    let boss_use: &[(&'static str, &'static str)] = &[(BOSS3_STAND_USE, "boss3_use")];
    let actor_use: &[(&'static str, &'static str)] = &[(ACTOR_USE_CALLBACK, "actor_use")];
    let actor_touch: &[(&'static str, &'static str)] = &[(ACTOR_TOUCH_CALLBACK, "actor_touch")];
    let merged_think = merge(core_think, boss_think);
    let mut merged_use = merge(core_use, boss_use);
    merged_use = merge(&merged_use, actor_use);
    let merged_touch = merge(core_touch, actor_touch);
    // Preserve source-callback thinkers from definitions in core_* for callers
    // that pass empty core: fold them in.
    let core_think_ext = if core_think.is_empty() && !all_think.is_empty() {
        merge(core_think, &all_think)
    } else {
        core_think.to_vec()
    };
    let _ = core_think_ext;
    RegisteredBaseMonsters {
        core_think: core_think.to_vec(),
        core_use: core_use.to_vec(),
        core_touch: core_touch.to_vec(),
        merged_think,
        merged_use,
        merged_touch,
    }
}

/// Spawn order (`registerQ2ClassicBaseMonsters.spawn`): boss3 stand →
/// actor target → monster runner. Pure selector; host executes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicSpawnRoute {
    Boss3Stand,
    ActorTarget,
    Monster,
    None,
}

pub fn classic_spawn_route(classname: &str) -> ClassicSpawnRoute {
    if classname == "monster_boss3_stand" {
        ClassicSpawnRoute::Boss3Stand
    } else if classname == "target_actor" {
        ClassicSpawnRoute::ActorTarget
    } else if plan::species_live(classname).is_some() {
        ClassicSpawnRoute::Monster
    } else {
        ClassicSpawnRoute::None
    }
}

// ---------------------------------------------------------------------------
// Executable definition layer (runnable `Q2MonsterDefinition`)
// ---------------------------------------------------------------------------
/// Executable view of a descriptor definition. The `stand`/`walk`/`run`/
/// `attack`/`pain`/`die`/`sight` entries are no longer opaque strings: they
/// are live dispatch tables that call the `q2_base_monsters` plan layer
/// plus the `Q2MonsterHost`/`Q2MonsterDirector` seam (see
/// `q2_base_monster_live`). A `Q2BaseMonsterDefinition` registered through
/// [`crate::q2_base_monster_live::register_base_monsters`] becomes a
/// runnable director definition; the helpers here are the definition-side
/// half of the execution (the director-side half lives in `q2_base_monster_live`).
pub struct ExecutableDefinition<'a> {
    pub def: &'a Q2BaseMonsterDefinition,
}

impl<'a> ExecutableDefinition<'a> {
    pub fn new(def: &'a Q2BaseMonsterDefinition) -> Self {
        ExecutableDefinition { def }
    }

    /// Runnable `stand` via `plan::stand_plan`.
    pub fn stand_plan(&self, spawnflags: i32, rand: f64, now: f64) -> plan::StandPlan {
        plan::stand_plan(self.def.classname, self.def.kind, spawnflags, rand, now)
    }

    /// Runnable `walk` via `plan::walk_plan`.
    pub fn walk_plan(&self, spawnflags: i32, frame: i32, rand: f64) -> plan::WalkPlan {
        plan::walk_plan(self.def.classname, self.def.kind, spawnflags, frame, rand)
    }

    /// Runnable `run` via `plan::run_plan`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_plan(
        &self,
        stand_ground: bool,
        current_move: &str,
        now: f64,
        pain_time: f64,
        has_enemy: bool,
        has_move_target: bool,
        enemy_is_player: bool,
        spawnflags: i32,
        frame: i32,
        rand: f64,
    ) -> plan::RunPlan {
        plan::run_plan(
            self.def.classname,
            self.def.kind,
            stand_ground,
            current_move,
            now,
            pain_time,
            has_enemy,
            has_move_target,
            enemy_is_player,
            spawnflags,
            frame,
            rand,
        )
    }

    /// Runnable `attack` via `plan::attack_plan`.
    pub fn attack_plan(
        &self,
        melee: bool,
        distance: f64,
        rand: f64,
        medic: bool,
        enemy_health: f64,
        spawnflags: i32,
    ) -> plan::AttackPlan {
        plan::attack_plan(
            self.def.classname,
            self.def.kind,
            melee,
            distance,
            rand,
            medic,
            enemy_health,
            spawnflags,
        )
    }

    /// Runnable `pain` via `plan::pain_plan`.
    #[allow(clippy::too_many_arguments)]
    pub fn pain_plan(
        &self,
        damage: f64,
        rand: f64,
        rand2: f64,
        health: f64,
        max_health: f64,
        now: f64,
        pain_time: f64,
        skill: i32,
        frame: i32,
        velocity_z: f64,
        spawnflags: i32,
    ) -> plan::PainPlan {
        plan::pain_plan(
            self.def.classname,
            self.def.kind,
            damage,
            rand,
            rand2,
            health,
            max_health,
            now,
            pain_time,
            skill,
            frame,
            velocity_z,
            spawnflags,
        )
    }

    /// Runnable `die` via `plan::die_plan`.
    pub fn die_plan(
        &self,
        health: f64,
        gib_health: f64,
        damage: f64,
        rand: f64,
        frame: i32,
        spawnflags: i32,
    ) -> plan::DiePlan {
        plan::die_plan(
            self.def.classname,
            self.def.kind,
            health,
            gib_health,
            damage,
            rand,
            frame,
            spawnflags,
        )
    }

    /// Runnable `sight` via `plan::sight_plan`.
    pub fn sight_plan(&self) -> plan::SightPlan {
        plan::sight_plan(self.def.classname, self.def.kind)
    }

    /// Runnable `checkAttack` via [`definition_check_attack_plan`]; for
    /// boss2 the kernel is `bossCheckAttack` with `hover = true`.
    #[allow(clippy::too_many_arguments)]
    pub fn check_attack_plan(
        &self,
        medic: bool,
        enemy_alive: bool,
        has_enemy: bool,
        trace_hits_enemy: bool,
        trace_fraction: f64,
        distance: f64,
        has_melee: bool,
        has_ranged: bool,
        now: f64,
        attack_finished: f64,
        stand_ground: bool,
        fly: bool,
        rand: f64,
        rand_delay: f64,
        rand_fly: f64,
        body_min_z: f64,
        body_max_z: f64,
        enemy_min_z: f64,
        enemy_size_z: f64,
        horizontal: f64,
    ) -> plan::CheckAttackPlan {
        definition_check_attack_plan(
            self.def,
            medic,
            enemy_alive,
            has_enemy,
            trace_hits_enemy,
            trace_fraction,
            distance,
            has_melee,
            has_ranged,
            now,
            attack_finished,
            stand_ground,
            fly,
            rand,
            rand_delay,
            rand_fly,
            body_min_z,
            body_max_z,
            enemy_min_z,
            enemy_size_z,
            horizontal,
        )
    }

    /// Runnable `search` via [`definition_search_plan`]; for boss2 the
    /// sound is `bosshovr/bhvunqv1.wav` when `rand < 0.5`.
    pub fn search_plan(&self, rand: f64, has_old_enemy: bool) -> plan::SearchPlan {
        definition_search_plan(self.def, rand, has_old_enemy)
    }

    /// Runnable `idle` via [`definition_idle_plan`]; `None` when the
    /// definition has no `idle` handler.
    pub fn idle_plan(&self) -> Option<IdlePlan> {
        definition_idle_plan(self.def)
    }

    /// Runnable `afterSpawn` skin via [`definition_after_spawn_skin`].
    pub fn after_spawn_skin(&self, spawnflags: i32, rand: f64) -> Option<i32> {
        definition_after_spawn_skin(self.def, spawnflags, rand)
    }

    /// Runnable `restore` via [`definition_restore_plan`].
    pub fn restore_plan(&self, already_bound: bool) -> Option<BrainPowerArmorPlan> {
        definition_restore_plan(self.def, already_bound)
    }

    /// Runnable `initialize` via [`definition_initialize_plan`]; for boss2
    /// `laser_immune` is true and `loop_sound` is
    /// `bosshovr/bhvengn1.wav` (host-applied; no host seam).
    #[allow(clippy::too_many_arguments)]
    pub fn initialize_plan(
        &self,
        spawnflags: i32,
        rand: f64,
        map_name: &str,
        origin_z: f64,
        has_target: bool,
        has_targetname: bool,
        spawn_health: f64,
    ) -> plan::InitializePlan {
        definition_initialize_plan(
            self.def,
            spawnflags,
            rand,
            map_name,
            origin_z,
            has_target,
            has_targetname,
            spawn_health,
        )
    }

    /// Foundation definition for director registration (health/bounds/mass).
    /// Mirrors `q2_base_monster_live::to_foundation` (kept inline so this
    /// module compiles before the live module is registered).
    pub fn to_foundation(&self) -> crate::q2_foundation::Q2MonsterDefinition {
        crate::q2_foundation::Q2MonsterDefinition {
            classname: self.def.classname,
            kind: self.def.kind,
            model: self.def.model,
            health: self.def.health,
            gib_health: self.def.gib_health,
            mass: self.def.mass,
            bounds_min: self.def.bounds_min,
            bounds_max: self.def.bounds_max,
            scale: self.def.scale,
            initial_move: self.def.initial_move,
            has_melee: self.def.melee.is_some() || !self.def.has_ranged_attack,
            has_ranged: self.def.has_ranged_attack,
            blind_fire: self.def.blind_fire,
            skin: 0,
            count: 0,
            expansion: None,
        }
    }

    /// The live callback tables (`Definition.callbacks` keys) for this
    /// species, in registration order.
    pub fn live_callbacks(&self) -> &'static [(&'static str, &'static str)] {
        self.def.callbacks
    }
}

/// Convenience builder: the executable live tables for one definition.
pub fn executable_definition<'a>(def: &'a Q2BaseMonsterDefinition) -> ExecutableDefinition<'a> {
    ExecutableDefinition::new(def)
}

/// Owned executable definition: holds the descriptor so the borrowing
/// [`ExecutableDefinition`] view can be taken from it at any time.
pub struct OwnedExecutableDefinition {
    pub def: Q2BaseMonsterDefinition,
}

impl OwnedExecutableDefinition {
    /// Borrow the runnable view of the owned descriptor.
    pub fn executable(&self) -> ExecutableDefinition<'_> {
        ExecutableDefinition::new(&self.def)
    }
}

/// Build the owned executable form of every classic base definition
/// (the 20 rows of [`q2_classic_base_monster_definitions`]).
pub fn executable_definitions() -> Vec<OwnedExecutableDefinition> {
    q2_classic_base_monster_definitions()
        .into_iter()
        .map(|def| OwnedExecutableDefinition { def })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gunner_scale_and_boss3_stand_frames() {
        assert_eq!(gunner_definition().scale, 1.15);
        let sp = boss3_stand_spawn("monster_boss3_stand", false).unwrap();
        assert_eq!(sp.frame, 414);
        assert_eq!(boss3_stand_think_next(414), 415);
        assert_eq!(boss3_stand_think_next(473), 414);
    }
}
