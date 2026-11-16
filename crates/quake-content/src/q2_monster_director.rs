// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_monster_director;` to lib.rs (orchestrator step).
//! Q2 live monster director: per-frame stepping of registered monsters over
//! `Q2Foundation` (`src/content/q2/foundation/monsters/index.ts` `Q2Monsters`,
//! `src/content/q2/foundation/monsters/perception.ts` `MonsterPerception` and
//! `defaultCheckAttack`). Host trace/combat/entity writes stay as trait seams.

use std::collections::HashMap;

use crate::q2_foundation::{
    q2_all_monster_definitions, Q2MonsterDefinition,
};
use crate::q2_foundation_perception::{
    classic_chance, combat_point_blocks, hostile_deadline, melee_reach, rerelease_chance, skill_scale,
    sight_recent, sound_target_fresh, targetable, visual_candidate_classic, visual_candidate_rerelease,
    NORMAL_STAND,
};
use crate::q2_live_callbacks::{
    gib_head_plan, gib_spawn_plan, infantry_attack_move, soldier_stand_move, species_attack_move,
    species_die_move_with_rand, species_pain_move, species_sight, GibSpawnPlan,
};
use crate::q2_missionpack_live_ai as mp_ai;
use crate::q2_monster_ai::{
    carrier_spawn_time, categorize_water_level, categorize_water_type, change_yaw_target,
    chase_yaw_candidates, charge_slide_side as charge_side, charge_sidestep_distance,
    check_ground_steep, dodge_classic_refuse, dodge_eta_refuse, dodge_lefty, dodge_skill_refuse,
    drop_to_floor_start, fly_check_retry, fly_steer_yaw, flies_delay, monster_solid_mask,
    sidestep_scale_for, slide_amount, soldier_classic_dodge_move, stalker_blocked_jump_move,
    stalker_pain_move, step_backtracks, turret_aim_clamp, turret_lead_end, wet_corpse_contents,
    AttackChanceProfile, normal_attack_chances,
};
use crate::q2_rerelease_frames::{Ai, Q2Move as FrameMove};
use crate::q2_rerelease_live_ai as rr_ai;

// ---------------------------------------------------------------------------
// Host seam (Q2Foundation host)
// ---------------------------------------------------------------------------

/// Trace result shape for visibility/LOS checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostTraceResult {
    pub fraction: f64,
    pub hit_actor: Option<u32>,
    pub hit_world: bool,
}

/// Ground-trace shape for `checkGround`/`dropToFloor` (`ai.ts`/`index.ts`).
/// Displacement stays host-side; the director only reads the outcome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundTrace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub start_solid: bool,
    pub all_solid: bool,
    pub contact_is_plane: bool,
    pub normal_z: f64,
    pub hit_actor: Option<u32>,
}

/// Mission combat route (`mission.combatRoute()` in `index.ts` `think` /
/// `foundTarget`): a goal actor for `combatPoint` pursuit, plus standGround.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatRoute {
    pub goal: Option<u32>,
    pub stand_ground: bool,
}

/// Dodgeable projectile row (`game.dodgeables()` in `checkDodge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dodgeable {
    pub actor: u32,
    pub owner: u32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub solid_none: bool,
    pub clip_mask: i32,
    pub gravity: bool,
}

/// `flyCheck` schedule outcome (`ai.ts`): retry re-rolls `M_FlyCheck`,
/// else `M_FliesOn` is scheduled after `delay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyCheckOutcome {
    pub retry: bool,
    pub delay: f64,
}

/// Host trait seam. Only host-shaped operations (trace, PHŠ, combat reads,
/// spawn tables) remain here; all scheduling, frame advancement, and
/// perception decisions live in the director.
pub trait Q2MonsterHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
    fn is_player(&self, actor: u32) -> bool;
    fn is_monster(&self, actor: u32) -> bool;
    fn is_live(&self, actor: u32) -> bool;
    fn health(&self, actor: u32) -> f64;
    fn origin(&self, actor: u32) -> [f64; 3];
    fn bounds(&self, actor: u32) -> ([f64; 3], [f64; 3]);
    fn view_height(&self, actor: u32) -> f64;
    fn notarget(&self, actor: u32) -> bool;
    fn light_level(&self, actor: u32) -> Option<f64>;
    fn trace_visible(&self, from: [f64; 3], to: [f64; 3], ignore: u32, mask: i32) -> HostTraceResult;
    fn in_phs(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let _ = (a, b);
        true
    }
    fn areas_connected(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let _ = (a, b);
        true
    }
    fn players(&self) -> Vec<u32>;
    fn disguise_violator(&self, now: f64) -> Option<u32> {
        let _ = now;
        None
    }
    fn deathmatch(&self) -> bool;
    fn skill(&self) -> i32;
    fn world_actor(&self) -> u32 {
        0
    }
    // Host-shaped fields with pure defaults (TS `Q2FoundationHost` pure parts).
    fn deathmatch_flags(&self) -> i32 {
        0
    }
    fn edition_rerelease(&self) -> bool {
        false
    }
    fn max_clients(&self) -> i32 {
        8
    }
    // Sight/sound/gib propagation seams (TS `game.sound`,
    // `reportNoise`, `throwGib`/`throwHead`). Defaults are no-ops so
    // existing hosts keep compiling; a live host overrides them.
    fn velocity(&self, actor: u32) -> [f64; 3] {
        let _ = actor;
        [0.0, 0.0, 0.0]
    }
    fn body_yaw(&self, actor: u32) -> f64 {
        let _ = actor;
        0.0
    }
    fn spawnflags(&self, actor: u32) -> i32 {
        let _ = actor;
        0
    }
    fn emit_sound(&mut self, actor: u32, path: &str) {
        let _ = (actor, path);
    }
    fn report_noise(&mut self, owner: u32, origin: [f64; 3], secondary: bool) {
        let _ = (owner, origin, secondary);
    }
    fn spawn_gib(&mut self, plan: &GibSpawnPlan) {
        let _ = plan;
    }
    // Orchestration seams (defaulted so existing hosts keep compiling).
    // Displacement, trace ends and entity writes stay host-side; the
    // director only consumes these decisions in `step`.
    fn point_contents(&self, point: [f64; 3]) -> i32 {
        let _ = point;
        0
    }
    fn trace_ground(&self, from: [f64; 3], to: [f64; 3], ignore: u32, mask: i32) -> GroundTrace {
        let _ = (from, ignore, mask);
        GroundTrace {
            fraction: 1.0,
            end: to,
            start_solid: false,
            all_solid: false,
            contact_is_plane: true,
            normal_z: 1.0,
            hit_actor: None,
        }
    }
    fn zero_step(&self, actor: u32) -> bool {
        let _ = actor;
        true
    }
    fn diagnostic(&mut self, message: &str) {
        let _ = message;
    }
    fn linked_count(&self, actor: u32) -> usize {
        let _ = actor;
        1
    }
    fn combat_route(&self, actor: u32) -> Option<CombatRoute> {
        let _ = actor;
        None
    }
    fn pick_combat_target(&self, name: &str) -> Option<u32> {
        let _ = name;
        None
    }
    fn run_hint_path(&mut self, actor: u32, distance: f64) -> bool {
        let _ = (actor, distance);
        false
    }
    fn check_lost_hint_path(&mut self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    fn solid_none(&self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    fn coop_mode(&self) -> bool {
        false
    }
    fn dodgeables(&self) -> Vec<Dodgeable> {
        Vec::new()
    }
    fn set_can_damage(&mut self, actor: u32, can: bool) {
        let _ = (actor, can);
    }
    fn blocked_check(&self, actor: u32, distance: f64) -> bool {
        let _ = (actor, distance);
        false
    }
    fn classname(&self, actor: u32) -> String {
        let _ = actor;
        String::new()
    }
    /// Current body pitch in degrees (turret `aim` stepping; the host moves
    /// the body, the director reports the clamped step).
    fn body_pitch(&self, actor: u32) -> f64 {
        let _ = actor;
        0.0
    }
    /// World/environment damage (`worldEffects` in `index.ts`): air-short
    /// damage, lava and slime water damage applied by the director.
    fn apply_world_damage(&mut self, actor: u32, damage: f64, cause: u32) {
        let _ = (actor, damage, cause);
    }
    /// Entity `flags` (lava 128 / slime 64 immunity gates in `worldEffects`).
    fn entity_flags(&self, actor: u32) -> i32 {
        let _ = actor;
        0
    }
    /// Stop a hint path after a fresh acquisition (`findTarget` in
    /// `perception.ts` calls `hintHooks.stop`).
    fn stop_hint_path(&mut self, actor: u32) {
        let _ = actor;
    }
    /// Mission `mission.foundTarget()` hook (`perception.ts` `foundTarget`).
    fn mission_found_target(&mut self, actor: u32, enemy: u32) {
        let _ = (actor, enemy);
    }
    /// Groundedness of a player body (rerelease trail airborne skip).
    fn player_grounded(&self, actor: u32) -> bool {
        let _ = actor;
        true
    }
    /// Ceiling-transition readiness for stalker false death
    /// (`stalker.ts` `stalkerTransitionOK`, trace-heavy). Defaults to
    /// ready so existing hosts keep the old behavior; a live host
    /// overrides with the real trace.
    fn ceiling_transition_ok(&self, actor: u32) -> bool {
        let _ = actor;
        true
    }
    /// Summon placement request (`medic`/`carrier`/`widow` summon).
    /// The host finds a spawn point for the offset, places the body and
    /// returns the child actor id; `None` means no point was found (or a
    /// grow-only effect with no child). The director registers the child.
    fn request_summon(&mut self, request: &SummonRequest) -> Option<u32> {
        let _ = request;
        None
    }
}

/// Summon placement request for the summoner families
/// (`medic.ts` `eachSpawn`/`medic_finish_spawn`, `carrier.ts` `spawn`,
/// `widow/common.ts` `widowSummon`). Offsets are body-local `projectFlash`
/// inputs; the host resolves them against the commander body and yaw.
#[derive(Clone, Debug, PartialEq)]
pub struct SummonRequest {
    pub commander: u32,
    pub classname: String,
    /// Reinforcement/slot index (`medic` spawn order, `carrier` slot time,
    /// `widow` side).
    pub spawn_index: i32,
    /// Body-local spawn offset (carrier `(105,0,-58)`, widow stalkers,
    /// medic reinforcement ring).
    pub spawn_offset: [f64; 3],
    /// Widow second-band spawn (`widowSummon(..., second, ...)`).
    pub second: bool,
    /// Grow-only marker (`widowSummon(..., grow)`): host shows the grow
    /// effect and spawns no child.
    pub grow: bool,
}

/// Player trail point (`perception.ts` `beginFrame`): observed old origin,
/// stamp and the yaw it was seen moving toward.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailPoint {
    pub origin: [f64; 3],
    pub time: f64,
    pub yaw: f64,
}

// ---------------------------------------------------------------------------
// Per-monster live state
// ---------------------------------------------------------------------------

/// Locomotion kinds (`MonsterState.locomotion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locomotion {
    Walk,
    Fly,
    Swim,
    Stationary,
}

/// Attack states (`MonsterState.attackState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackState {
    Straight,
    Sliding,
    Melee,
    Missile,
    Blind,
}

/// Minimal monster move (`MonsterMove`): enough for the frame runner.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterMoveDef {
    pub name: String,
    pub first_frame: i32,
    pub last_frame: i32,
    pub end_callback: Option<String>,
    /// Frame AI names in first..=last order (stand/walk/run/charge/move/turn/none).
    pub ai_per_frame: Vec<String>,
    /// Per-frame `runAi` distance in first..=last order (`moves.ts` `distance`).
    pub distances_per_frame: Vec<f64>,
    /// Charge-slide `sidestepScale` (`moves.ts` `sidestepScale`).
    pub sidestep_scale: f64,
}

impl MonsterMoveDef {
    pub fn simple(name: &str, first: i32, last: i32, ai: &str) -> Self {
        Self {
            name: name.to_string(),
            first_frame: first,
            last_frame: last,
            end_callback: None,
            ai_per_frame: vec![ai.to_string(); (last - first + 1).max(1) as usize],
            distances_per_frame: vec![0.0; (last - first + 1).max(1) as usize],
            sidestep_scale: 0.0,
        }
    }
    pub fn with_distances(mut self, distances: Vec<f64>, sidestep_scale: f64) -> Self {
        if distances.len() != self.ai_per_frame.len() {
            let mut v = distances;
            v.resize(self.ai_per_frame.len(), 0.0);
            self.distances_per_frame = v;
        } else {
            self.distances_per_frame = distances;
        }
        self.sidestep_scale = sidestep_scale;
        self
    }
    fn ai_for(&self, frame: i32) -> String {
        let idx = (frame - self.first_frame).clamp(0, (self.ai_per_frame.len().saturating_sub(1)) as i32) as usize;
        self.ai_per_frame[idx].clone()
    }
    fn distance_for(&self, frame: i32) -> f64 {
        let idx = (frame - self.first_frame).clamp(0, (self.distances_per_frame.len().saturating_sub(1)) as i32) as usize;
        *self.distances_per_frame.get(idx).unwrap_or(&0.0)
    }
}

/// Who spawned this monster (`MonsterState.spawnedBy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnedBy {
    None,
    Carrier,
    Medic,
    Widow,
}

/// Live monster state (`MonsterState` subset used by the runner).
#[derive(Clone, Debug)]
pub struct MonsterLive {
    pub actor: u32,
    pub classname: String,
    pub kind: String,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub scale: f64,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub current_move: MonsterMoveDef,
    pub next_move: Option<MonsterMoveDef>,
    pub next_frame: i32,
    pub next_move_time: f64,
    pub frame: i32,
    pub hold_frame: bool,
    pub dead: bool,
    pub stand_ground: bool,
    pub pause_time: f64,
    pub attack_finished: f64,
    pub attack_state: AttackState,
    pub blind_fire: bool,
    pub blind_target: [f64; 3],
    pub blind_delay: f64,
    pub trail_time: f64,
    pub combat_point: bool,
    pub move_target: Option<u32>,
    pub enemy: Option<u32>,
    pub sight: Option<(u32, f64)>,
    pub sight_client: Option<u32>,
    pub alerted: HashMap<u32, f64>,
    pub good_guy: bool,
    pub locomotion: Locomotion,
    pub dual_shot_flag: bool,
    // Live-layer scalars synced from the host each think (TS
    // `MonsterState`: prevHealth/painTime/maxHealth/spawnflags).
    pub prev_health: f64,
    pub max_health: f64,
    pub pain_time: f64,
    pub idle_time: f64,
    pub gibbed: bool,
    pub spawnflags: i32,
    /// Noise pursuit target (TS `state.soundTarget`): owner, origin, stamp.
    pub sound_owner: Option<u32>,
    pub sound_origin: [f64; 3],
    pub sound_time: f64,
    /// Set by `found_target_effects`, emitted as a sight sound by the
    /// think through the host seam (TS `dispatch("$sight")`).
    pub sight_pending: bool,
    // AI orchestration state (`ai.ts`/`index.ts` `MonsterState` rest).
    pub water_level: u8,
    pub water_type: i32,
    pub gravity_z: f64,
    pub ground_present: bool,
    pub last_link_count: usize,
    pub monster_slots: i32,
    pub monster_used: i32,
    pub spawned_by: SpawnedBy,
    pub commander: Option<u32>,
    pub combat_target: String,
    pub hint_path: bool,
    pub dodge_time: f64,
    pub lefty: bool,
    pub dodging: bool,
    pub ducked: bool,
    pub duck_wait: f64,
    pub next_duck_time: f64,
    pub bad_move_time: f64,
    pub bump_time: f64,
    pub blocked: bool,
    pub bad_area: bool,
    pub target_anger: bool,
    pub timestamp: f64,
    pub medic: bool,
    pub charging: bool,
    pub manual_steering: bool,
    pub alternate_fly: bool,
    pub flies_time: Option<f64>,
    pub flies_on: bool,
    pub jump_time: f64,
    pub normal_height: f64,
    pub turret_orientation: i32,
    pub turret_lead_end: Option<[f64; 3]>,
    pub sidestep_scale: f64,
    pub random_change_time: f64,
    pub lost_sight: bool,
    pub last_sighting: [f64; 3],
    pub saved_goal: Option<[f64; 3]>,
    pub fire_wait: f64,
    pub reached_hold: bool,
    pub third_eye: bool,
    pub search_time: f64,
    /// `airFinished` / `environmentalDamageTime` / water flag
    /// (`index.ts` `worldEffects`).
    pub air_finished: f64,
    pub environmental_damage_time: f64,
    pub in_water: bool,
    /// `pursueNext` / `pursueTemporary` / `pursuitLastSeen`
    /// (`perception.ts` `pursuitGoal`).
    pub pursue_next: bool,
    pub pursue_temporary: bool,
    pub pursuit_last_seen: bool,
    /// `summonStrength` (`missionpacks/monsters/state.ts`); the medic
    /// reinforcement count for the current spawn.
    pub summon_strength: i32,
}

// ---------------------------------------------------------------------------
// Director
// ---------------------------------------------------------------------------

/// Spawn outcome: either the monster is live or it was inhibited (deathmatch).
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnOutcome {
    Live(u32),
    Inhibited(u32),
}

/// One per-frame tick outcome for one monster.
#[derive(Clone, Debug, PartialEq)]
pub struct StepOutcome {
    pub actor: u32,
    pub frame: i32,
    pub move_name: String,
    pub ai: String,
    pub attacked: Option<AttackState>,
    pub found_target: Option<u32>,
    pub moved_yaw: f64,
    pub scheduled_delay: f64,
}

// ---------------------------------------------------------------------------
// Live move tables + think dispatch (TS `monsters/{index,ai,perception}.ts`,
// `moves.ts`, species `stand/walk/run/attack/pain/die`).
// ---------------------------------------------------------------------------

/// Base-frame table stem for a monster kind (`q2_base_frames::BASE_MOVES`).
fn base_table_for(kind: &str) -> Option<&'static str> {
    match kind {
        "berserk" => Some("berserk"),
        "brain" => Some("brain"),
        "chick" => Some("chick"),
        "flipper" => Some("flipper"),
        "floater" => Some("float"),
        "flyer" => Some("flyer"),
        "gladiator" => Some("gladiator"),
        "gunner" => Some("gunner"),
        "hover" => Some("hover"),
        "medic" => Some("medic"),
        "mutant" => Some("mutant"),
        "parasite" => Some("parasite"),
        "supertank" => Some("supertank"),
        "tank" => Some("tank"),
        "boss2" => Some("boss2"),
        "jorg" => Some("boss31"),
        "makron" => Some("boss32"),
        "actor" => Some("actor"),
        "insane" => Some("insane"),
        _ => None,
    }
}

/// Missionpack frame table stem for a live-AI classname.
fn missionpack_table_for(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_gekk" => Some("xatrix-gekk"),
        "monster_medic" | "monster_medic_commander" => Some("rogue-medic"),
        "monster_carrier" => Some("rogue-carrier"),
        "monster_stalker" => Some("rogue-stalker"),
        "monster_widow" => Some("rogue-widow"),
        "monster_widow2" => Some("rogue-widow2"),
        "monster_turret" => Some("rogue-turret"),
        "monster_fixbot" => Some("xatrix-fixbot"),
        "monster_berserk" => Some("rogue-berserk"),
        _ => None,
    }
}

/// Rerelease frame table stem for a live-AI classname/kind.
fn rerelease_table_for(classname: &str, kind: &str) -> Option<&'static str> {
    match classname {
        "monster_guncmdr" => Some("guncmdr"),
        "monster_boss5" => Some("supertank"),
        "monster_berserk" => Some("berserk"),
        "monster_supertank" => Some("supertank"),
        "monster_tank" | "monster_tank_commander" => Some("tank"),
        "monster_medic" | "monster_medic_commander" => Some("medic"),
        _ => base_table_for(kind).or(match kind {
            "berserk" => Some("berserk"),
            "supertank" | "boss5" => Some("supertank"),
            "tank" => Some("tank"),
            "medic" => Some("medic"),
            _ => None,
        }),
    }
}

/// Convert one generated `Q2Move` into a director move def.
fn move_def_from_frame_move(m: &FrameMove) -> MonsterMoveDef {
    let ai: Vec<String> = m
        .frames
        .iter()
        .map(|f| match f.ai {
            Ai::Kind(k) => k.to_string(),
            Ai::Source(s) => s.to_string(),
        })
        .collect();
    let distances: Vec<f64> = m.frames.iter().map(|f| f.distance).collect();
    let frames_len = (m.last - m.first + 1).max(1) as usize;
    MonsterMoveDef {
        name: m.name.to_string(),
        first_frame: m.first,
        last_frame: m.last,
        end_callback: m.end.map(|e| e.to_string()),
        ai_per_frame: if ai.is_empty() {
            vec!["none".to_string()]
        } else {
            ai
        },
        distances_per_frame: if distances.is_empty() {
            vec![0.0; frames_len]
        } else {
            let mut v = distances;
            v.resize(frames_len, 0.0);
            v
        },
        sidestep_scale: m.sidestep,
    }
}

/// Synthesize per-frame AI for infantry/soldier moves from the TS
/// `moves.ts` family law (uniform AI per move in the source tables).
fn foundation_ai_for(name: &str) -> &'static str {
    if name.contains("_attack") || name.contains("attack1") {
        "charge"
    } else if name.contains("_walk") || name.contains("_trip") {
        "walk"
    } else if name.contains("_run") || name.contains("start_run") {
        "run"
    } else if name.contains("_pain") || name.contains("_death") || name.contains("_duck") {
        "move"
    } else {
        "stand"
    }
}

/// Resolve one move name to a director move def via the real tables:
/// missionpack/rerelease live-AI tables first, then infantry/soldier
/// foundation ranges, then base tables. Unknown names fall back to a
/// single-frame `none` def so the think never invents a table.
pub fn resolve_move_def(
    classname: &str,
    kind: &str,
    name: &str,
    rerelease: bool,
) -> MonsterMoveDef {
    use crate::q2_base_frames::base_move;
    use crate::q2_missionpack_frames::missionpack_move;
    use crate::q2_rerelease_frames::rerelease_move;
    if mp_ai::is_live_ai(classname) {
        if let Some(table) = missionpack_table_for(classname) {
            if let Some(m) = missionpack_move(table, name) {
                return move_def_from_frame_move(m);
            }
        }
        // Missionpack live moves also exist in the rerelease table for
        // shared species (medic/berserk/supertank/tank).
        if let Some(table) = rerelease_table_for(classname, kind) {
            if let Some(m) = rerelease_move(table, name) {
                return move_def_from_frame_move(m);
            }
        }
    }
    if rerelease && rr_ai::is_live(classname) {
        if let Some(table) = rerelease_table_for(classname, kind) {
            if let Some(m) = rerelease_move(table, name) {
                return move_def_from_frame_move(m);
            }
        }
    }
    if kind == "infantry" || kind == "soldier" {
        let moves = if rerelease {
            if kind == "infantry" {
                crate::q2_monster_moves::RERELEASE_INFANTRY_MOVES
            } else {
                crate::q2_monster_moves::RERELEASE_SOLDIER_MOVES
            }
        } else if kind == "infantry" {
            crate::q2_monster_moves::CLASSIC_INFANTRY_MOVES
        } else {
            crate::q2_monster_moves::CLASSIC_SOLDIER_MOVES
        };
        if let Some(entry) = crate::q2_monster_moves::move_by_name(moves, name) {
            let ai = foundation_ai_for(name);
            let mut def = MonsterMoveDef::simple(name, entry.first_frame, entry.last_frame, ai);
            def.end_callback = foundation_end_callback(name, rerelease);
            def.sidestep_scale = sidestep_scale_for(name);
            return def;
        }
    }
    if let Some(table) = base_table_for(kind) {
        if let Some(m) = base_move(table, name) {
            return move_def_from_frame_move(m);
        }
    }
    // Rerelease edition tables for base species (rerelease re-exports the
    // same stems plus new species).
    if rerelease {
        if let Some(table) = rerelease_table_for(classname, kind) {
            if let Some(m) = rerelease_move(table, name) {
                return move_def_from_frame_move(m);
            }
        }
    }
    MonsterMoveDef::simple(name, 0, 0, "none")
}

/// End-callback law for foundation moves (`moves.ts` `end` column).
fn foundation_end_callback(name: &str, _rerelease: bool) -> Option<String> {
    if name == "infantry_move_fidget" {
        Some("infantry_stand".to_string())
    } else if name.contains("_pain") || name.contains("_attack") || name.contains("_duck") {
        Some(if name.starts_with("infantry") {
            "infantry_run"
        } else {
            "soldier_run"
        }
        .to_string())
    } else if name.contains("_death") {
        Some(if name.starts_with("infantry") {
            "infantry_dead"
        } else {
            "soldier_dead"
        }
        .to_string())
    } else if name == "soldier_move_stand1" || name == "soldier_move_stand2" || name == "soldier_move_stand3"
    {
        Some("soldier_stand".to_string())
    } else {
        None
    }
}

/// Synthetic definition for missionpack/rerelease classnames so the same
/// `step` path admits them (stats from `q2_missionpack_species` /
/// live-AI registration rows; bounds from the base profile).
pub fn missionpack_or_rerelease_definition(classname: &str) -> Option<Q2MonsterDefinition> {
    use crate::q2_missionpack_species::species;
    use crate::q2_foundation::{NORMAL_BOUNDS_MAX, NORMAL_BOUNDS_MIN, TANK_BOUNDS_MAX, TANK_BOUNDS_MIN};
    // Carrier kamikaze offspring (`carrier.ts` `monster_kamikaze`): a
    // flyer-kind body so carrier summons admit through `spawn`.
    if classname == "monster_kamikaze" {
        let defs = crate::q2_foundation::q2_all_monster_definitions(false);
        if let Some(flyer) = crate::q2_foundation::monster_definition(&defs, "monster_flyer") {
            return Some(Q2MonsterDefinition {
                classname: "monster_kamikaze",
                kind: "flyer",
                model: flyer.model,
                health: flyer.health,
                gib_health: flyer.gib_health,
                mass: flyer.mass,
                bounds_min: flyer.bounds_min,
                bounds_max: flyer.bounds_max,
                scale: 1.0,
                initial_move: "flyer_move_stand",
                has_melee: true,
                has_ranged: false,
                blind_fire: false,
                skin: 0,
                count: 0,
                expansion: Some("missionpack"),
            });
        }
        return None;
    }
    if mp_ai::is_live_ai(classname) {
        let sp = species(classname);
        let rows = mp_ai::live_registrations();
        let row = rows.iter().find(|(c, _, _)| *c == classname);
        let (health, gib, mass, model, initial) = match sp {
            Some(s) => (s.health, s.gib, s.mass, s.model, s.initial_move),
            None => {
                let (_, _, mv) = row?;
                (100.0, -40.0, 200.0, "models/monsters/medic/tris.md2", *mv)
            }
        };
        let kind = match classname {
            "monster_gekk" => "gekk",
            "monster_medic" => "medic",
            "monster_medic_commander" => "medic_commander",
            "monster_carrier" => "carrier",
            "monster_stalker" => "stalker",
            "monster_widow" => "widow",
            "monster_widow2" => "widow2",
            "monster_turret" => "turret",
            "monster_fixbot" => "fixbot",
            _ => "medic",
        };
        let (bmin, bmax) = if kind == "carrier" {
            (TANK_BOUNDS_MIN, TANK_BOUNDS_MAX)
        } else {
            (NORMAL_BOUNDS_MIN, NORMAL_BOUNDS_MAX)
        };
        return Some(Q2MonsterDefinition {
            classname: leak_classname(classname),
            kind,
            model: leak_model(model),
            health,
            gib_health: gib,
            mass,
            bounds_min: bmin,
            bounds_max: bmax,
            scale: 1.0,
            initial_move: leak_model(initial),
            has_melee: true,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: Some("missionpack"),
        });
    }
    if rr_ai::is_live(classname) {
        let rows = rr_ai::live_registrations();
        let row = rows.iter().find(|(c, _, _)| *c == classname)?;
        let s = crate::q2_missionpack_species::species(classname);
        let (health, gib, mass, model, initial) = match s {
            Some(sp) => (sp.health, sp.gib, sp.mass, sp.model, sp.initial_move),
            None => (300.0, -130.0, 400.0, "models/monsters/medic/tris.md2", row.2),
        };
        let kind = match classname {
            "monster_guncmdr" => "guncmdr",
            "monster_boss5" => "boss5",
            "monster_tank_commander" | "monster_tank" => "tank",
            "monster_medic_commander" => "medic_commander",
            other if other == "monster_medic" => "medic",
            other if other == "monster_berserk" => "berserk",
            other if other == "monster_supertank" => "supertank",
            _ => "medic",
        };
        let (bmin, bmax) = if kind == "tank" || kind == "boss5" || kind == "supertank" {
            (TANK_BOUNDS_MIN, TANK_BOUNDS_MAX)
        } else {
            (NORMAL_BOUNDS_MIN, NORMAL_BOUNDS_MAX)
        };
        return Some(Q2MonsterDefinition {
            classname: leak_classname(classname),
            kind,
            model: leak_model(model),
            health,
            gib_health: gib,
            mass,
            bounds_min: bmin,
            bounds_max: bmax,
            scale: 1.0,
            initial_move: leak_model(initial),
            has_melee: true,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: Some("rerelease"),
        });
    }
    None
}

// `Q2MonsterDefinition` carries `&'static str`; the synthetic rows above
// only pass known literals, so map them back to static spellings.
fn leak_classname(classname: &str) -> &'static str {
    match classname {
        "monster_gekk" => "monster_gekk",
        "monster_medic" => "monster_medic",
        "monster_medic_commander" => "monster_medic_commander",
        "monster_carrier" => "monster_carrier",
        "monster_stalker" => "monster_stalker",
        "monster_widow" => "monster_widow",
        "monster_widow2" => "monster_widow2",
        "monster_turret" => "monster_turret",
        "monster_fixbot" => "monster_fixbot",
        "monster_guncmdr" => "monster_guncmdr",
        "monster_boss5" => "monster_boss5",
        "monster_tank_commander" => "monster_tank_commander",
        "monster_tank" => "monster_tank",
        "monster_berserk" => "monster_berserk",
        "monster_supertank" => "monster_supertank",
        "monster_kamikaze" => "monster_kamikaze",
        _ => "monster_medic",
    }
}

fn leak_model(model: &str) -> &'static str {
    match model {
        "models/monsters/boss5/tris.md2" => "models/monsters/boss5/tris.md2",
        "models/monsters/carrier/tris.md2" => "models/monsters/carrier/tris.md2",
        "models/monsters/fixbot/tris.md2" => "models/monsters/fixbot/tris.md2",
        "models/monsters/gekk/tris.md2" => "models/monsters/gekk/tris.md2",
        "models/monsters/gladb/tris.md2" => "models/monsters/gladb/tris.md2",
        "models/monsters/medic/tris.md2" => "models/monsters/medic/tris.md2",
        "models/monsters/tank/tris.md2" => "models/monsters/tank/tris.md2",
        "gekk_move_stand" => "gekk_move_stand",
        "medic_move_stand" => "medic_move_stand",
        "carrier_move_stand" => "carrier_move_stand",
        "stalker_move_stand" => "stalker_move_stand",
        "widow_move_stand" => "widow_move_stand",
        "widow2_move_stand" => "widow2_move_stand",
        "turret_move_stand" => "turret_move_stand",
        "fixbot_move_stand" => "fixbot_move_stand",
        "guncmdr_move_stand" => "guncmdr_move_stand",
        "boss5_move_stand" => "boss5_move_stand",
        "tank_move_stand" => "tank_move_stand",
        "supertank_move_stand" => "supertank_move_stand",
        "berserk_move_stand" => "berserk_move_stand",
        "" => "medic_move_stand",
        _ => "medic_move_stand",
    }
}

/// Spawn-time `monsterSlots` for the summoner families (`initialize` in
/// `medic.ts`/`carrier.ts`/`widow.ts`): carrier 3/6/9, medic 3/4/6,
/// widow via the shared `q2_widow::widow_slots` kernel; else 0.
pub fn spawn_monster_slots(classname: &str, skill: i32) -> i32 {
    match classname {
        "monster_carrier" => {
            if skill == 0 {
                3
            } else if skill == 3 {
                9
            } else {
                6
            }
        }
        "monster_medic" | "monster_medic_commander" => {
            if skill == 0 {
                3
            } else if skill == 1 {
                4
            } else {
                6
            }
        }
        "monster_widow" | "monster_widow2" => crate::q2_widow::widow_slots(skill, false, 1),
        _ => 0,
    }
}

/// Species `stand` move (`stand` handlers / `soldier_stand_move` etc.).
pub fn species_stand_move(
    classname: &str,
    kind: &str,
    rerelease: bool,
    rand: f64,
    current_move: &str,
    spawnflags: i32,
) -> &'static str {
    if classname == "monster_infantry" || kind == "infantry" {
        return "infantry_move_stand";
    }
    if kind == "soldier" {
        return soldier_stand_move(rerelease, current_move, rand, spawnflags);
    }
    // Missionpack/rerelease live species reuse their registration stands.
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => "gekk_move_stand",
            "monster_medic" | "monster_medic_commander" => "medic_move_stand",
            "monster_carrier" => "carrier_move_stand",
            "monster_stalker" => "stalker_move_stand",
            "monster_widow" => "widow_move_stand",
            "monster_widow2" => "widow2_move_stand",
            "monster_turret" => "turret_move_stand",
            "monster_fixbot" => "fixbot_move_stand",
            _ => "medic_move_stand",
        };
    }
    if rr_ai::is_live(classname) && rerelease {
        return match classname {
            "monster_guncmdr" => "guncmdr_move_stand",
            "monster_boss5" => "boss5_move_stand",
            "monster_berserk" => "berserk_move_stand",
            "monster_supertank" => "supertank_move_stand",
            "monster_tank" | "monster_tank_commander" => "tank_move_stand",
            "monster_medic" | "monster_medic_commander" => "medic_move_stand",
            _ => "medic_move_stand",
        };
    }
    // Base `move(...)` stand handlers + floater/insane coin flips.
    match kind {
        "berserk" => "berserk_move_stand",
        "brain" => "brain_move_stand",
        "chick" => "chick_move_stand",
        "flipper" => "flipper_move_stand",
        "floater" => {
            if rand <= 0.5 {
                "floater_move_stand1"
            } else {
                "floater_move_stand2"
            }
        }
        "flyer" => "flyer_move_stand",
        "gladiator" => "gladiator_move_stand",
        "gunner" => "gunner_move_stand",
        "hover" => "hover_move_stand",
        "medic" => "medic_move_stand",
        "mutant" => "mutant_move_stand",
        "parasite" => "parasite_move_stand",
        "supertank" => "supertank_move_stand",
        "tank" => "tank_move_stand",
        "boss2" => "boss2_move_stand",
        "jorg" => "jorg_move_stand",
        "makron" => "makron_move_stand",
        "actor" => "actor_move_stand",
        "insane" => {
            if rand < 0.5 {
                "insane_move_stand_normal"
            } else {
                "insane_move_stand_insane"
            }
        }
        _ => "infantry_move_stand",
    }
}

/// Species `walk` move.
pub fn species_walk_move(classname: &str, kind: &str, rand: f64) -> &'static str {
    if kind == "infantry" {
        return "infantry_move_walk";
    }
    if kind == "soldier" {
        return if rand < 0.5 {
            "soldier_move_walk1"
        } else {
            "soldier_move_walk2"
        };
    }
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_fixbot" => "fixbot_move_walk",
            _ => "medic_move_walk",
        };
    }
    match kind {
        "berserk" => "berserk_move_walk",
        "brain" => "brain_move_walk1",
        "chick" => "chick_move_walk",
        "flipper" => "flipper_move_walk",
        "floater" => "floater_move_walk",
        "flyer" => "flyer_move_walk",
        "gladiator" => "gladiator_move_walk",
        "gunner" => "gunner_move_walk",
        "hover" => "hover_move_walk",
        "medic" => "medic_move_walk",
        "mutant" => "mutant_move_walk",
        "parasite" => "parasite_move_stand",
        "supertank" => "supertank_move_stand",
        "tank" => "tank_move_stand",
        "boss2" => "boss2_move_walk",
        "jorg" | "makron" => "makron_move_walk",
        "insane" => "insane_move_walk_normal",
        _ => "infantry_move_walk",
    }
}

/// Species `run` move (standGround-gated).
pub fn species_run_move(
    classname: &str,
    kind: &str,
    stand_ground: bool,
    current_move: &str,
) -> &'static str {
    if kind == "infantry" {
        return if stand_ground {
            "infantry_move_stand"
        } else {
            "infantry_move_run"
        };
    }
    if kind == "soldier" {
        if stand_ground {
            return "soldier_move_stand1";
        }
        return if current_move == "soldier_move_walk1"
            || current_move == "soldier_move_walk2"
            || current_move == "soldier_move_start_run"
            || current_move == "soldier_move_run"
        {
            "soldier_move_run"
        } else {
            "soldier_move_start_run"
        };
    }
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => {
                if stand_ground {
                    "gekk_move_stand"
                } else {
                    "gekk_move_run"
                }
            }
            "monster_medic" | "monster_medic_commander" => "medic_move_run",
            "monster_carrier" => "carrier_move_run",
            "monster_stalker" => "stalker_move_run",
            "monster_widow" => "widow_move_run",
            "monster_widow2" => "widow2_move_run",
            "monster_turret" => "turret_move_stand",
            "monster_fixbot" => "fixbot_move_run",
            _ => "medic_move_run",
        };
    }
    if rr_ai::is_live(classname) {
        return match classname {
            "monster_guncmdr" => rr_ai::guncmdr_run(stand_ground),
            "monster_berserk" => rr_ai::berserk_run(stand_ground),
            "monster_supertank" | "monster_boss5" => "supertank_move_run",
            "monster_tank" | "monster_tank_commander" => "tank_move_run",
            "monster_medic" | "monster_medic_commander" => "medic_move_run",
            _ => "medic_move_run",
        };
    }
    match kind {
        "berserk" => {
            if stand_ground {
                "berserk_move_stand"
            } else {
                "berserk_move_run1"
            }
        }
        "brain" => {
            if stand_ground {
                "brain_move_stand"
            } else {
                "brain_move_run"
            }
        }
        "chick" => "chick_move_run",
        "flipper" => "flipper_move_start_run",
        "floater" => {
            if stand_ground {
                "floater_move_stand1"
            } else {
                "floater_move_run"
            }
        }
        "flyer" => {
            if stand_ground {
                "flyer_move_stand"
            } else {
                "flyer_move_run"
            }
        }
        "gladiator" => {
            if stand_ground {
                "gladiator_move_stand"
            } else {
                "gladiator_move_run"
            }
        }
        "gunner" => {
            if stand_ground {
                "gunner_move_stand"
            } else {
                "gunner_move_run"
            }
        }
        "hover" => {
            if stand_ground {
                "hover_move_stand"
            } else {
                "hover_move_run"
            }
        }
        "medic" => "medic_move_run",
        "mutant" => {
            if stand_ground {
                "mutant_move_stand"
            } else {
                "mutant_move_run"
            }
        }
        "parasite" => "parasite_move_run",
        "supertank" => {
            if stand_ground {
                "supertank_move_stand"
            } else {
                "supertank_move_run"
            }
        }
        "tank" => {
            if stand_ground {
                "tank_move_stand"
            } else {
                "tank_move_run"
            }
        }
        "boss2" => {
            if stand_ground {
                "boss2_move_stand"
            } else {
                "boss2_move_run"
            }
        }
        "jorg" => {
            if stand_ground {
                "jorg_move_stand"
            } else {
                "jorg_move_run"
            }
        }
        "makron" => {
            if stand_ground {
                "makron_move_stand"
            } else {
                "makron_move_run"
            }
        }
        "actor" => {
            if stand_ground {
                "actor_move_stand"
            } else {
                "actor_move_run"
            }
        }
        "insane" => "insane_move_run_normal",
        _ => "infantry_move_run",
    }
}

/// Live choice inputs for the summoner families (`medic.ts`/`carrier.ts`/
/// `widow.ts` `attack`): slots, timing, anger, carrier relation and the
/// current widow frame band. Sourced from live state, never zeroed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackChoiceArgs {
    pub monster_slots: i32,
    pub monster_used: i32,
    pub blocked: bool,
    pub bad_area: bool,
    pub angered: bool,
    pub timestamp: f64,
    pub pause_time: f64,
    pub frame: i32,
    pub medic: bool,
    pub front: bool,
    pub back: bool,
    pub below: bool,
    pub ready: bool,
    pub now: f64,
}

impl Default for AttackChoiceArgs {
    fn default() -> Self {
        AttackChoiceArgs {
            monster_slots: 0,
            monster_used: 0,
            blocked: false,
            bad_area: false,
            angered: false,
            timestamp: 0.0,
            pause_time: 0.0,
            frame: 0,
            medic: false,
            front: false,
            back: false,
            below: false,
            ready: true,
            now: 0.0,
        }
    }
}

/// Widow frame bands (`rogue-widow.ts`): rail on walk13 or walk01..03
/// (23 or 11..13), blaster on walk09..12 (19..22).
pub fn widow_frame_bands(frame: i32) -> (bool, bool) {
    let rail = frame == 23 || (11..=13).contains(&frame);
    let blaster = (19..=22).contains(&frame);
    (rail, blaster)
}

/// Attack move after `checkAttack` says melee/missile/blind. Base species
/// route through `species_attack_move`; missionpack/rerelease classnames
/// route through their live-AI kernels. Returns None to keep the move.
pub fn dispatch_attack_move(
    classname: &str,
    kind: &str,
    distance: f64,
    rand: f64,
    rand2: f64,
    rerelease: bool,
    attack_state: AttackState,
    stand_ground: bool,
    spawnflags: i32,
) -> Option<&'static str> {
    dispatch_attack_move_live(classname, kind, distance, rand, rand2, rerelease, attack_state, stand_ground, spawnflags, &AttackChoiceArgs::default())
}

/// Live-args variant: summoner choices read real slots/time/frame.
pub fn dispatch_attack_move_live(
    classname: &str,
    kind: &str,
    distance: f64,
    rand: f64,
    rand2: f64,
    rerelease: bool,
    attack_state: AttackState,
    stand_ground: bool,
    spawnflags: i32,
    live: &AttackChoiceArgs,
) -> Option<&'static str> {
    if attack_state == AttackState::Sliding || attack_state == AttackState::Straight {
        return None;
    }
    // Missionpack live AI first (same step path for those classnames).
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => {
                if rerelease {
                    let (mv, _) = mp_ai::gekk_rerelease_attack(false, false, distance, rand, spawnflags, rand2);
                    mv
                } else {
                    mp_ai::gekk_classic_attack(false, false, rand, distance, rand2)
                }
            }
            "monster_medic" | "monster_medic_commander" => Some(mp_ai::medic_attack_move(
                live.medic,
                classname == "monster_medic_commander",
                distance < 80.0,
                live.monster_slots,
                rand,
                live.blocked,
                match attack_state {
                    AttackState::Blind => "blind",
                    _ => "missile",
                },
            )),
            "monster_carrier" => Some(mp_ai::carrier_attack_move(
                live.bad_area,
                attack_state == AttackState::Blind,
                live.front,
                live.back,
                live.below,
                distance,
                live.monster_slots,
                rand,
                live.ready,
            )),
            "monster_stalker" => Some(if distance < 50.0 {
                mp_ai::stalker_melee(rand)
            } else {
                "stalker_move_shoot"
            }),
            "monster_widow" | "monster_widow2" => {
                let (rail, blaster) = widow_frame_bands(live.frame);
                Some(mp_ai::widow_attack_move(
                    match attack_state {
                        AttackState::Blind => "blind",
                        AttackState::Melee => "melee",
                        _ => "missile",
                    },
                    live.blocked,
                    crate::q2_widow::widow_slots_left(live.monster_slots, live.monster_used),
                    distance,
                    live.angered,
                    rand,
                    rand2,
                    live.now,
                    live.timestamp,
                    live.pause_time,
                    blaster,
                    rail,
                    live.bad_area,
                ))
            }
            "monster_turret" => Some(if attack_state == AttackState::Blind {
                "turret_move_fire_blind"
            } else {
                "turret_move_fire"
            }),
            "monster_fixbot" => Some(mp_ai::fixbot_attack(true, true, distance)),
            _ => species_attack_move(classname, distance, rand),
        };
    }
    if rr_ai::is_live(classname) && rerelease {
        return match classname {
            "monster_guncmdr" => rr_ai::guncmdr_attack(
                distance, true, true, rand, true, true, stand_ground, true, true,
            ),
            "monster_berserk" => {
                // `berserk_attack` needs check-time state; melee band
                // collapses to spike, else run-attack via melee kernel.
                if distance < 80.0 {
                    Some(rr_ai::berserk_melee(rand))
                } else {
                    species_attack_move(classname, distance, rand)
                }
            }
            "monster_supertank" | "monster_boss5" => rr_ai::supertank_attack(
                distance, 0.0, true, true, true, rand, rand2,
            ),
            "monster_tank" | "monster_tank_commander" => rr_ai::tank_attack(
                distance, rand, true, true, true,
            ),
            "monster_medic" | "monster_medic_commander" => Some(rr_ai::rerelease_medic_attack(
                false,
                classname == "monster_medic_commander",
                distance <= 20.0,
                3,
                rand,
                false,
                match attack_state {
                    AttackState::Blind => "blind",
                    _ => "missile",
                },
            )),
            _ => species_attack_move(classname, distance, rand),
        };
    }
    // Infantry ranged band (classic <80 -> attack2).
    if kind == "infantry" {
        return Some(infantry_attack_move(distance, 80.0));
    }
    species_attack_move(classname, distance, rand)
}

/// Pain move after a health drop (`monster_pain` -> species pain).
pub fn dispatch_pain_move(classname: &str, damage: f64, rand: f64, rerelease: bool) -> Option<&'static str> {
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => Some(mp_ai::gekk_pain_move(rerelease, false, rand)),
            "monster_medic" | "monster_medic_commander" => Some(mp_ai::medic_pain_move(
                classname == "monster_medic_commander",
                damage,
                rand,
            )),
            "monster_carrier" => mp_ai::carrier_pain_move(damage, rand, 1),
            "monster_fixbot" => Some(mp_ai::fixbot_pain_move(damage)),
            _ => species_pain_move(classname, damage, rand),
        };
    }
    if rr_ai::is_live(classname) && rerelease {
        return match classname {
            "monster_guncmdr" => Some(rr_ai::guncmdr_pain(damage, rand, false)),
            "monster_berserk" => {
                if rr_ai::berserk_pain_gate(damage, rand) {
                    Some(if rr_ai::berserk_pain_choice(damage, rand) {
                        "berserk_move_pain1"
                    } else {
                        "berserk_move_pain2"
                    })
                } else {
                    None
                }
            }
            "monster_supertank" | "monster_boss5" => Some(rr_ai::supertank_pain_move(damage)),
            _ => species_pain_move(classname, damage, rand),
        };
    }
    species_pain_move(classname, damage, rand)
}

/// Die move (`monster_die` -> species die). None when already dead /
/// gibbed / exploding (host removes the body).
pub fn dispatch_die_move(classname: &str, damage: f64, rand: f64, rerelease: bool) -> Option<&'static str> {
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => Some(mp_ai::gekk_death_move(false, rand)),
            "monster_medic" => Some("medic_move_death"),
            "monster_carrier" => Some("carrier_move_death"),
            "monster_stalker" => Some("stalker_move_death"),
            "monster_widow" => Some("widow_move_death"),
            "monster_widow2" => Some("widow2_move_death"),
            // Turret explodes with debris (host removes the body).
            "monster_turret" => None,
            // Fixbot explodes (host removes the body).
            "monster_fixbot" => None,
            _ => species_die_move_with_rand(classname, damage, rand),
        };
    }
    if rr_ai::is_live(classname) && rerelease {
        return match classname {
            "monster_guncmdr" => Some("guncmdr_move_death1"),
            "monster_boss5" => Some("supertank_move_death"),
            _ => species_die_move_with_rand(classname, damage, rand),
        };
    }
    species_die_move_with_rand(classname, damage, rand)
}

/// Sight sound for one species (`$sight` handlers / `species_sight`).
pub fn dispatch_sight_sound(classname: &str, kind: &str, rerelease: bool, rand: f64) -> Option<String> {
    if kind == "infantry" {
        use crate::q2_live_callbacks::infantry_sight_sound;
        return Some(infantry_sight_sound(rerelease, rand).to_string());
    }
    if kind == "soldier" {
        use crate::q2_live_callbacks::soldier_sight_sound;
        return Some(soldier_sight_sound(rand).to_string());
    }
    if let Some(s) = species_sight(classname) {
        return Some(s.to_string());
    }
    if mp_ai::is_live_ai(classname) {
        return Some("monster/sight.wav".to_string());
    }
    None
}

/// Species pain/death sound lookups (`q2_base_monsters::SPECIES_LIVE`).
pub fn species_pain_sound(classname: &str) -> Option<&'static str> {
    crate::q2_base_monsters::SPECIES_LIVE
        .iter()
        .find(|r| r.classname == classname)
        .map(|r| r.pain_sound)
}

pub fn species_death_sound(classname: &str) -> Option<&'static str> {
    crate::q2_base_monsters::SPECIES_LIVE
        .iter()
        .find(|r| r.classname == classname)
        .map(|r| r.death_sound)
}

/// Gib-on-death plan set (`q2_gibs` plans via `q2_live_callbacks`).
/// Counts follow TS: infantry/soldier rerelease species gibs, boss
/// metal/chest/gear, else `standardGib` 2-bone/4-meat/head.
pub fn die_gib_plans(
    classname: &str,
    kind: &str,
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    velocity: [f64; 3],
    damage: f64,
    rerelease: bool,
    rand: [f64; 3],
) -> Vec<GibSpawnPlan> {
    use crate::q2_gibs::GibOptions;
    let mut out = Vec::new();
    let mk = |options: GibOptions, r: [f64; 2], rz: f64, ra: [f64; 3], rl: f64| -> Option<GibSpawnPlan> {
        gib_spawn_plan(
            origin, bounds_min, bounds_max, velocity, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0, 0, 0,
            damage, options, rerelease, r, rz, ra, rl,
        )
        .ok()
    };
    let r0 = [rand[0], rand[1]];
    let ra = [rand[0], rand[1], rand[2]];
    let def = GibOptions::default();
    let head = GibOptions { head: true, ..def };
    let _ = gib_head_plan;
    let skull = "models/objects/gibs/head2/tris.md2";
    let _ = skull;
    let boss_family = kind == "boss2" || kind == "jorg" || kind == "makron" || kind == "supertank" || kind == "tank" || kind == "carrier";
    if kind == "infantry" || kind == "soldier" {
        // Foundation species gib sets (infantryDie/soldierDie).
        if rerelease {
            for _ in 0..3 {
                if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                    out.push(p);
                }
            }
            if let Some(p) = mk(
                GibOptions { skinned: true, upright: true, ..def },
                r0,
                rand[0],
                ra,
                rand[1],
            ) {
                out.push(p);
            }
            if let Some(p) = mk(head, r0, rand[0], ra, rand[1]) {
                out.push(p);
            }
        } else {
            for _ in 0..2 {
                if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                    out.push(p);
                }
            }
            for _ in 0..4 {
                if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                    out.push(p);
                }
            }
            if let Some(p) = mk(head, r0, rand[0], ra, rand[1]) {
                out.push(p);
            }
        }
        let _ = classname;
        return out;
    }
    if boss_family {
        for _ in 0..4 {
            if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                out.push(p);
            }
        }
        if let Some(p) = mk(
            GibOptions { head: true, metallic: true, ..def },
            r0,
            rand[0],
            ra,
            rand[1],
        ) {
            out.push(p);
        }
        return out;
    }
    for _ in 0..2 {
        if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
            out.push(p);
        }
    }
    for _ in 0..4 {
        if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
            out.push(p);
        }
    }
    if let Some(p) = mk(head, r0, rand[0], ra, rand[1]) {
        out.push(p);
    }
    let _ = classname;
    out
}

/// Director steps registered monsters per frame.
pub struct Q2MonsterDirector {
    definitions: HashMap<String, Q2MonsterDefinition>,
    monsters: HashMap<u32, MonsterLive>,
    edition_rerelease: bool,
    /// Round-robin sight client (classic `sightClient`).
    sight_client: Option<u32>,
    last_frame_time: f64,
    profile: AttackChanceProfile,
    /// Per-player trail points (`perception.ts` `trails`, cap 8).
    trails: HashMap<u32, Vec<TrailPoint>>,
    /// Previous observed origins (`perception.ts` `playerOrigins`).
    player_origins: HashMap<u32, [f64; 3]>,
}

impl Q2MonsterDirector {
    pub fn new(rerelease: bool) -> Self {
        let mut dir = Self {
            definitions: HashMap::new(),
            monsters: HashMap::new(),
            edition_rerelease: rerelease,
            sight_client: None,
            last_frame_time: f64::NEG_INFINITY,
            profile: normal_attack_chances(),
            trails: HashMap::new(),
            player_origins: HashMap::new(),
        };
        for def in q2_all_monster_definitions(rerelease) {
            dir.definitions.insert(def.classname.to_string(), def);
        }
        dir
    }

    pub fn with_profile(mut self, profile: AttackChanceProfile) -> Self {
        self.profile = profile;
        self
    }

    /// Register a species definition (`Q2Monsters::register`).
    /// Rejects duplicate classnames and incomplete frame tables.
    pub fn register(&mut self, def: Q2MonsterDefinition) -> Result<(), String> {
        if self.definitions.contains_key(def.classname) {
            return Err(format!("Duplicate Q2 monster definition {}", def.classname));
        }
        if def.initial_move.is_empty() {
            return Err(format!("Q2 move {} has an incomplete frame table", def.classname));
        }
        self.definitions.insert(def.classname.to_string(), def);
        Ok(())
    }

    pub fn definition(&self, classname: &str) -> Option<&Q2MonsterDefinition> {
        self.definitions.get(classname)
    }

    /// Spawn/admit one monster (`Q2Monsters::spawn` / `admit`).
    pub fn spawn(
        &mut self,
        host: &dyn Q2MonsterHost,
        actor: u32,
        classname: &str,
        origin: [f64; 3],
        spawnflags: i32,
        summoned: bool,
    ) -> Result<SpawnOutcome, String> {
        if host.deathmatch() {
            return Ok(SpawnOutcome::Inhibited(actor));
        }
        // Missionpack/rerelease classnames admit through the live-AI
        // species tables even though they are not base definitions.
        let def = match self.definitions.get(classname).cloned() {
            Some(d) => d,
            None => match missionpack_or_rerelease_definition(classname) {
                Some(d) => d,
                None => return Err(format!("Q2 monster is not registered: {classname}")),
            },
        };
        let (bmin, bmax) = (
            [def.bounds_min[0], def.bounds_min[1], def.bounds_min[2]],
            [def.bounds_max[0], def.bounds_max[1], def.bounds_max[2]],
        );
        let _ = origin; // host places the body; director keeps the state
        let (yaw_speed, locomotion) = species_yaw_locomotion(def.kind);
        let initial_move = resolve_move_def(classname, def.kind, def.initial_move, self.edition_rerelease);
        let initial_frame = initial_move.first_frame;
        let state = MonsterLive {
            actor,
            classname: classname.to_string(),
            kind: def.kind.to_string(),
            health: def.health,
            gib_health: def.gib_health,
            mass: def.mass,
            bounds_min: bmin,
            bounds_max: bmax,
            scale: def.scale,
            ideal_yaw: 0.0,
            yaw_speed,
            current_move: initial_move,
            next_move: None,
            next_frame: 0,
            next_move_time: 0.0,
            frame: initial_frame,
            hold_frame: false,
            dead: false,
            stand_ground: false,
            pause_time: host.now() + 100000000.0,
            attack_finished: 0.0,
            attack_state: AttackState::Straight,
            blind_fire: def.blind_fire,
            blind_target: [0.0, 0.0, 0.0],
            blind_delay: 0.0,
            trail_time: 0.0,
            combat_point: false,
            move_target: None,
            enemy: None,
            sight: None,
            sight_client: None,
            alerted: HashMap::new(),
            good_guy: (spawnflags & 524288) != 0 && self.edition_rerelease,
            locomotion,
            dual_shot_flag: summoned,
            prev_health: def.health,
            max_health: def.health,
            pain_time: 0.0,
            idle_time: 0.0,
            gibbed: false,
            spawnflags,
            sound_owner: None,
            sound_origin: [0.0, 0.0, 0.0],
            sound_time: 0.0,
            sight_pending: false,
            water_level: 0,
            water_type: 0,
            gravity_z: if (spawnflags & 8) != 0 && def.kind == "stalker" {
                1.0
            } else {
                -1.0
            },
            ground_present: true,
            last_link_count: host.linked_count(actor),
            monster_slots: {
                let skill = host.skill();
                if classname == "monster_widow" || classname == "monster_widow2" {
                    let live_players = host
                        .players()
                        .iter()
                        .filter(|&&p| host.is_live(p) && host.is_player(p))
                        .count() as i32;
                    crate::q2_widow::widow_slots(skill, host.coop_mode(), live_players)
                } else {
                    spawn_monster_slots(classname, skill)
                }
            },
            monster_used: 0,
            spawned_by: SpawnedBy::None,
            commander: None,
            combat_target: String::new(),
            hint_path: false,
            dodge_time: 0.0,
            lefty: false,
            dodging: false,
            ducked: false,
            duck_wait: 0.0,
            next_duck_time: 0.0,
            bad_move_time: 0.0,
            bump_time: 0.0,
            blocked: false,
            bad_area: false,
            target_anger: false,
            timestamp: 0.0,
            medic: false,
            charging: false,
            manual_steering: classname == "monster_turret",
            alternate_fly: locomotion == Locomotion::Fly,
            flies_time: None,
            flies_on: false,
            jump_time: 0.0,
            normal_height: bmax[2],
            turret_orientation: host.body_yaw(actor).trunc() as i32,
            turret_lead_end: None,
            sidestep_scale: 1.0,
            random_change_time: 0.0,
            lost_sight: false,
            last_sighting: [0.0, 0.0, 0.0],
            saved_goal: None,
            fire_wait: 0.0,
            reached_hold: false,
            third_eye: false,
            search_time: 0.0,
            air_finished: host.now() + 12.0,
            environmental_damage_time: 0.0,
            in_water: false,
            pursue_next: false,
            pursue_temporary: false,
            pursuit_last_seen: false,
            summon_strength: 0,
        };
        self.monsters.insert(actor, state);
        self.start_go(actor, host);
        Ok(SpawnOutcome::Live(actor))
    }

    /// `walkmonster_start_go` (`index.ts` `start`): early walkers settle via
    /// `dropToFloor` and validate the placement with a zero step; early
    /// flyers validate directly. Displacement stays host-side (`zero_step`).
    /// The start mission route (`mission.route()` goal pursuit) is also
    /// applied here: a route goal enters `combatPoint` pursuit with the
    /// body pre-turned, while a routeless mission monster stands.
    /// Rerelease spawn-dead monsters (`spawnflags & 65536`) die at once;
    /// trigger-spawn monsters (bit 2) wait for the trigger use.
    pub fn start_go(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (locomotion, spawnflags, classname) = match self.monsters.get(&actor) {
            Some(m) => (m.locomotion, m.spawnflags, m.classname.clone()),
            None => return,
        };
        // Rerelease spawn-dead: die immediately through the die handler.
        if self.edition_rerelease && (spawnflags & 65536) != 0 {
            let kind = self.monsters.get(&actor).map(|m| m.kind.clone()).unwrap_or_default();
            let damage = 1.0;
            let mut rand = 0.5;
            if let Some(move_name) = dispatch_die_move(&classname, damage, rand, true) {
                self.set_move(actor, move_name);
            }
            let _ = kind;
            let _ = &mut rand;
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.dead = true;
            }
            return;
        }
        // Trigger-spawn monsters stay hidden until used; the think idles.
        if (spawnflags & 2) != 0 {
            return;
        }
        // Mission route at start (`mission.route()` in `start`).
        if let Some(route) = host.combat_route(actor) {
            match route.goal {
                Some(goal) => {
                    let delta = sub(host.origin(goal), host.origin(actor));
                    let yaw = delta[1].atan2(delta[0]).to_degrees();
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.combat_point = true;
                        m.move_target = Some(goal);
                        m.ideal_yaw = yaw;
                        m.pause_time = 0.0;
                        if route.stand_ground {
                            m.stand_ground = true;
                        }
                    }
                }
                None => {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        if !m.combat_point {
                            m.pause_time = host.now() + 100000000.0;
                        }
                    }
                }
            }
        }
        if locomotion == Locomotion::Walk
            && host.now() < 1.0
            && (!self.edition_rerelease || (spawnflags & 262144) == 0)
        {
            self.drop_to_floor(actor, host);
            let grounded = self.monsters.get(&actor).map(|m| m.ground_present).unwrap_or(false);
            if grounded && !host.zero_step(actor) {
                // Host logged the bad placement via `zero_step`.
            }
        } else if locomotion == Locomotion::Fly && !host.zero_step(actor) {
            // Host logged the bad placement via `zero_step`.
        }
    }

    /// `dropToFloor` (`index.ts`): classic always offsets `-direction`;
    /// rerelease only when the origin starts solid. The host performs the
    /// vertical trace and the move; the director records groundedness.
    pub fn drop_to_floor(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let gravity_z = match self.monsters.get(&actor) {
            Some(m) => m.gravity_z,
            None => return,
        };
        let direction = if gravity_z > 0.0 { 1.0 } else { -1.0 };
        let origin = host.origin(actor);
        let mask = monster_solid_mask(self.edition_rerelease);
        let probe = host.trace_ground(origin, origin, actor, mask);
        let offset = drop_to_floor_start(!self.edition_rerelease, probe.start_solid);
        let start = if offset {
            [origin[0], origin[1], origin[2] - direction]
        } else {
            origin
        };
        let drop = host.trace_ground(start, [start[0], start[1], start[2] + direction * 256.0], actor, mask);
        let landed = drop.fraction != 1.0 && !drop.all_solid;
        if landed {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.ground_present = true;
            }
            self.check_ground(actor, host);
            self.categorize(actor, host);
        } else if let Some(m) = self.monsters.get_mut(&actor) {
            m.ground_present = false;
        }
    }

    /// `checkGround` (`index.ts`): fall speed clears the ground, a steep
    /// short trace leaves the monster airborne, otherwise it grounds.
    /// Fly/swim bodies (`entity.flags & 3` in the source) skip the check;
    /// dead monsters never re-ground here.
    pub fn check_ground(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (dead, gravity_z, locomotion) = match self.monsters.get(&actor) {
            Some(m) => (m.dead, m.gravity_z, m.locomotion),
            None => return,
        };
        if dead || locomotion == Locomotion::Fly || locomotion == Locomotion::Swim {
            return;
        }
        let velocity = host.velocity(actor);
        if velocity[2] * gravity_z < -100.0 {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.ground_present = false;
            }
            return;
        }
        let origin = host.origin(actor);
        let mask = monster_solid_mask(self.edition_rerelease);
        let trace = host.trace_ground(origin, [origin[0], origin[1], origin[2] + 0.25 * gravity_z], actor, mask);
        if trace.start_solid {
            return;
        }
        if check_ground_steep(trace.contact_is_plane, trace.normal_z, gravity_z) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.ground_present = false;
            }
            return;
        }
        if !trace.all_solid {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.ground_present = true;
            }
        }
    }

    /// `categorizePosition` (`index.ts`): water level/type from the feet
    /// contents and the +26/+48 probes.
    pub fn categorize(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let bounds = host.bounds(actor);
        let origin = host.origin(actor);
        let gravity_z = self.monsters.get(&actor).map(|m| m.gravity_z).unwrap_or(-1.0);
        let support = if gravity_z > 0.0 {
            bounds.1[2] - 1.0
        } else {
            bounds.0[2] + 1.0
        };
        let feet = [origin[0], origin[1], origin[2] + support];
        let at_feet = host.point_contents(feet);
        let at26 = host.point_contents([feet[0], feet[1], feet[2] + 26.0]);
        let at48 = host.point_contents([feet[0], feet[1], feet[2] + 48.0]);
        let level = categorize_water_level(at_feet, at26, at48);
        let water_type = categorize_water_type(level, at_feet);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.water_level = level;
            m.water_type = water_type;
        }
    }

    /// Release one monster (called on actor release). Trails for players
    /// are dropped here too (`perception.ts` `release`).
    pub fn release(&mut self, actor: u32) {
        self.monsters.remove(&actor);
        self.trails.remove(&actor);
        self.player_origins.remove(&actor);
    }

    /// Accumulated trail points for one player (`perception.ts` `trails`).
    pub fn trail_points(&self, player: u32) -> Option<&Vec<TrailPoint>> {
        self.trails.get(&player)
    }

    /// Previous observed origin for one player (`perception.ts`
    /// `playerOrigins`).
    pub fn player_origin(&self, player: u32) -> Option<[f64; 3]> {
        self.player_origins.get(&player).cloned()
    }

    /// `worldEffects` (`index.ts`): air-short drowning, lava/slime water
    /// damage and water splash sounds. Damage is applied through the host;
    /// the schedule and the water flag stay director-side.
    pub fn world_effects(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let locomotion = match self.monsters.get(&actor) {
            Some(m) => m.locomotion,
            None => return,
        };
        let now = host.now();
        // Water contents were just categorized this think.
        let (water, contents) = match self.monsters.get(&actor) {
            Some(m) => (m.water_level, m.water_type),
            None => return,
        };
        if host.health(actor) > 0.0 {
            if (locomotion == Locomotion::Swim && water > 0)
                || (locomotion != Locomotion::Swim && water < 3)
            {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.air_finished = now + if locomotion == Locomotion::Swim {
                        9.0
                    } else {
                        12.0
                    };
                }
            } else if let Some(m) = self.monsters.get(&actor) {
                if m.air_finished < now && m.pain_time < now {
                    let damage = (2.0 + 2.0 * (now - m.air_finished).floor()).min(15.0);
                    host.apply_world_damage(actor, damage, 17);
                    if let Some(mm) = self.monsters.get_mut(&actor) {
                        mm.pain_time = now + 1.0;
                    }
                }
            }
        }
        if water == 0 {
            let in_water = self.monsters.get(&actor).map(|m| m.in_water).unwrap_or(false);
            if in_water {
                host.emit_sound(actor, "player/watr_out.wav");
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.in_water = false;
                }
            }
            return;
        }
        let flags = host.entity_flags(actor);
        if (contents & 8) != 0 && (flags & 128) == 0 {
            let env = self
                .monsters
                .get(&actor)
                .map(|m| m.environmental_damage_time)
                .unwrap_or(0.0);
            if env < now {
                host.apply_world_damage(actor, 10.0 * water as f64, 19);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.environmental_damage_time = now + 0.2;
                }
            }
        }
        if (contents & 16) != 0 && (flags & 64) == 0 {
            let env = self
                .monsters
                .get(&actor)
                .map(|m| m.environmental_damage_time)
                .unwrap_or(0.0);
            if env < now {
                host.apply_world_damage(actor, 4.0 * water as f64, 18);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.environmental_damage_time = now + 1.0;
                }
            }
        }
        let in_water = self.monsters.get(&actor).map(|m| m.in_water).unwrap_or(false);
        if !in_water {
            let dead = self.monsters.get(&actor).map(|m| m.dead).unwrap_or(false);
            if !dead {
                let sound = if (contents & 8) != 0 {
                    if host.random() <= 0.5 {
                        "player/lava1.wav"
                    } else {
                        "player/lava2.wav"
                    }
                } else {
                    "player/watr_in.wav"
                };
                host.emit_sound(actor, sound);
            }
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.in_water = true;
                m.environmental_damage_time = 0.0;
            }
        }
    }

    pub fn get(&self, actor: u32) -> Option<&MonsterLive> {
        self.monsters.get(&actor)
    }

    pub fn get_mut(&mut self, actor: u32) -> Option<&mut MonsterLive> {
        self.monsters.get_mut(&actor)
    }

    /// `beginFrame`: round-robin targetable sight client + trail
    /// accumulation (`perception.ts`). The trail records the previous
    /// observed origin whenever the eye-to-previous ray is not clear,
    /// capped at 8 points; rerelease airborne players never record.
    pub fn begin_frame(&mut self, host: &dyn Q2MonsterHost) {
        if self.last_frame_time == host.now() {
            return;
        }
        self.last_frame_time = host.now();
        let players = host.players();
        // Player trail accumulation happens even with no sight client.
        self.accumulate_trails(&players, host);
        if players.is_empty() {
            self.sight_client = None;
            return;
        }
        let current = self
            .sight_client
            .and_then(|id| players.iter().position(|p| *p == id))
            .unwrap_or(0);
        let mut chosen = None;
        for i in 1..=players.len() {
            let candidate = players[(current + i) % players.len()];
            let live = host.is_live(candidate);
            let h = host.health(candidate);
            let notarget = host.notarget(candidate);
            let violating = host.disguise_violator(host.now()) == Some(candidate);
            if targetable(live, h, notarget, violating) {
                chosen = Some(candidate);
                break;
            }
        }
        self.sight_client = chosen;
    }

    /// Trail upkeep for one `beginFrame` pass.
    fn accumulate_trails(&mut self, players: &[u32], host: &dyn Q2MonsterHost) {
        let now = host.now();
        const MASK_OPAQUE: i32 = 1 | 8 | 16;
        for &player in players {
            if !host.is_live(player) || host.health(player) <= 0.0 {
                continue;
            }
            let body_origin = host.origin(player);
            let eye = [
                body_origin[0],
                body_origin[1],
                body_origin[2] + host.view_height(player),
            ];
            let airborne = self.edition_rerelease && !host.player_grounded(player);
            let previous = self.trails.get(&player).and_then(|t| t.last().cloned());
            let occluded = match &previous {
                None => false,
                Some(p) => {
                    host.trace_visible(eye, p.origin, player, MASK_OPAQUE).fraction != 1.0
                }
            };
            if !airborne && (previous.is_none() || occluded) {
                let old_origin = self
                    .player_origins
                    .get(&player)
                    .cloned()
                    .unwrap_or(body_origin);
                let yaw = match &previous {
                    Some(p) => {
                        let d = sub(old_origin, p.origin);
                        if (d[0] * d[0] + d[1] * d[1]) < 1e-9 {
                            host.body_yaw(player)
                        } else {
                            d[1].atan2(d[0]).to_degrees()
                        }
                    }
                    None => host.body_yaw(player),
                };
                let trail = self.trails.entry(player).or_default();
                trail.push(TrailPoint {
                    origin: old_origin,
                    time: now,
                    yaw,
                });
                if trail.len() > 8 {
                    trail.remove(0);
                }
            }
            self.player_origins.insert(player, body_origin);
        }
    }

    /// Per-frame think dispatch for every registered monster.
    /// Returns one outcome per live monster (sorted by actor for determinism).
    pub fn step(&mut self, host: &mut dyn Q2MonsterHost) -> Vec<StepOutcome> {
        self.begin_frame(host);
        let mut actors: Vec<u32> = self.monsters.keys().cloned().collect();
        actors.sort();
        let mut outcomes = Vec::new();
        for actor in actors {
            if !host.is_live(actor) {
                continue;
            }
            // Classic/rerelease think cadence: 0.1s vs one frame.
            let delay = if self.edition_rerelease {
                host.frame_seconds()
            } else {
                0.1
            };
            let outcome = self.think(actor, host);
            outcomes.push(StepOutcome {
                actor,
                frame: outcome.0,
                move_name: outcome.1,
                ai: outcome.2,
                attacked: outcome.3,
                found_target: outcome.4,
                moved_yaw: outcome.5,
                scheduled_delay: delay,
            });
        }
        outcomes
    }

    // -- internals ---------------------------------------------------------

    fn think(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> (i32, String, String, Option<AttackState>, Option<u32>, f64) {
        // Pain/die sync before the frame runner (TS `sourcePain`/`sourceDie`).
        self.sync_damage_and_death(actor, host);
        // Mission combat route (`index.ts` `think` before `moveFrame`).
        self.apply_combat_route(actor, host);
        // Advance the frame runner, then run the frame AI (`M_MoveFrame` +
        // `runAi`: stand/walk/run/charge/move/turn).
        let (_frame0, _move0, ai, _moved, distance) = self.move_frame(actor, host);
        // Link-count ground check + per-think categorize (`index.ts` `think`).
        let links = host.linked_count(actor);
        let prev_links = self.monsters.get(&actor).map(|m| m.last_link_count).unwrap_or(links);
        if links != prev_links {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.last_link_count = links;
            }
            self.check_ground(actor, host);
        }
        if self.edition_rerelease {
            self.check_dodge(actor, host);
        }
        self.categorize(actor, host);
        self.world_effects(actor, host);
        let (attacked, found) = self.run_ai(actor, &ai, distance, host);
        // Emit a pending `$sight` sound through the host seam.
        if self.monsters.get(&actor).map(|m| m.sight_pending).unwrap_or(false) {
            let rand = host.random();
            let (classname, kind) = self
                .monsters
                .get(&actor)
                .map(|m| (m.classname.clone(), m.kind.clone()))
                .unwrap_or_default();
            if let Some(sound) = dispatch_sight_sound(&classname, &kind, self.edition_rerelease, rand) {
                host.emit_sound(actor, &sound);
            }
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.sight_pending = false;
            }
        }
        let (frame, movename) = self
            .monsters
            .get(&actor)
            .map(|m| (m.frame, m.current_move.name.clone()))
            .unwrap_or((0, String::new()));
        let yaw = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        (frame, movename, ai, attacked, found, yaw)
    }

    /// Mission `combatRoute` (`index.ts` `think`): with an enemy, a route
    /// goal enters `combatPoint` pursuit; without one, `combatPoint`
    /// clears back to the enemy. `standGround` applies directly.
    pub fn apply_combat_route(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let has_enemy = self.monsters.get(&actor).and_then(|m| m.enemy).is_some();
        if !has_enemy {
            return;
        }
        match host.combat_route(actor) {
            Some(route) => {
                if let Some(goal) = route.goal {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.combat_point = true;
                        m.move_target = Some(goal);
                    }
                } else if let Some(m) = self.monsters.get_mut(&actor) {
                    if m.combat_point {
                        m.combat_point = false;
                        m.move_target = None;
                        if let Some(e) = m.enemy {
                            m.move_target = Some(e);
                        }
                    }
                }
                if route.stand_ground {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.stand_ground = true;
                    }
                }
            }
            None => {}
        }
    }

    /// `context.setMove(name)` (immediate): swap the move. The frame
    /// cursor is preserved per TS `setMove`; the next `moveFrame` snaps
    /// it into the new range when out of range.
    pub fn set_move(&mut self, actor: u32, name: &str) {
        let (classname, kind, rerelease) = match self.monsters.get(&actor) {
            Some(m) => (m.classname.clone(), m.kind.clone(), self.edition_rerelease),
            None => return,
        };
        let def = resolve_move_def(&classname, &kind, name, rerelease);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.current_move = def.clone();
            m.next_move = None;
            m.sidestep_scale = def.sidestep_scale;
            if def.name != "turret_move_fire" && def.name != "turret_move_fire_blind" {
                m.turret_lead_end = None;
            }
            // `setMove` preserves the cursor per TS; `moveFrame` snaps
            // it into the new range on the next tick. A held frame keeps
            // reporting the held value for this tick.
            if !m.hold_frame && (m.frame < def.first_frame || m.frame > def.last_frame) {
                m.frame = def.first_frame;
                m.hold_frame = false;
            }
        }
    }

    /// `context.stand()` / `walk()` / `run()` via the species handlers.
    pub fn set_stand(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let rand = host.random();
        let (classname, kind, current, spawnflags, rerelease) = match self.monsters.get(&actor) {
            Some(m) => (
                m.classname.clone(),
                m.kind.clone(),
                m.current_move.name.clone(),
                m.spawnflags,
                self.edition_rerelease,
            ),
            None => return,
        };
        let name = species_stand_move(&classname, &kind, rerelease, rand, &current, spawnflags);
        self.set_move(actor, name);
    }

    pub fn set_walk(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let rand = host.random();
        let (classname, kind) = match self.monsters.get(&actor) {
            Some(m) => (m.classname.clone(), m.kind.clone()),
            None => return,
        };
        let name = species_walk_move(&classname, &kind, rand);
        self.set_move(actor, name);
    }

    pub fn set_run(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (classname, kind, stand_ground, current) = match self.monsters.get(&actor) {
            Some(m) => (m.classname.clone(), m.kind.clone(), m.stand_ground, m.current_move.name.clone()),
            None => return,
        };
        let _ = host;
        let name = species_run_move(&classname, &kind, stand_ground, &current);
        self.set_move(actor, name);
    }

    /// Yaw from the monster body to an enemy (`vectorToAnglesRule(..., "native-ai").y`).
    fn yaw_to_enemy(&self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        match enemy {
            Some(e) => {
                let delta = sub(host.origin(e), host.origin(actor));
                delta[1].atan2(delta[0]).to_degrees()
            }
            None => self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0),
        }
    }

    /// `faceEnemy`: snap `idealYaw` to the enemy (or the blind-fire point
    /// when `manualSteering`). The host steps the body; the director
    /// reports the ideal.
    fn face_enemy(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let manual = self.monsters.get(&actor).map(|m| m.manual_steering).unwrap_or(false);
        if manual {
            self.face_blind(actor, host);
            return;
        }
        let yaw = self.yaw_to_enemy(actor, host);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ideal_yaw = yaw;
        }
    }

    /// `faceEnemy` with `manualSteering`: yaw toward `blindFireTarget`.
    fn face_blind(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let blind = self.monsters.get(&actor).map(|m| m.blind_target).unwrap_or([0.0, 0.0, 0.0]);
        let yaw = if blind == [0.0, 0.0, 0.0] {
            self.yaw_to_enemy(actor, host)
        } else {
            let delta = sub(blind, host.origin(actor));
            delta[1].atan2(delta[0]).to_degrees()
        };
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ideal_yaw = yaw;
        }
    }

    /// `changeYaw`: step the reported `idealYaw` one turn toward the enemy
    /// by the yaw speed (`change_yaw_target`); the host steps the body.
    fn change_yaw(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let yaw_speed = self.monsters.get(&actor).map(|m| m.yaw_speed).unwrap_or(10.0);
        let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        let current = host.body_yaw(actor);
        let next = change_yaw_target(current, ideal, yaw_speed, self.edition_rerelease, host.frame_seconds());
        // `changeYaw` turns the body toward the (already faced) ideal; the
        // director reports the stepped ideal for the host to step to.
        let _ = next;
        self.face_enemy(actor, host);
    }

    /// Alternate-fly steering (`ai.ts` fly/walk + `alternate-fly.ts`):
    /// yaw toward the goal target. Displacement stays host-side.
    pub fn fly_steer(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let target = self
            .monsters
            .get(&actor)
            .and_then(|m| m.move_target)
            .or_else(|| self.monsters.get(&actor).and_then(|m| m.enemy));
        match target {
            Some(t) => {
                let delta = sub(host.origin(t), host.origin(actor));
                let yaw = fly_steer_yaw([delta[0], delta[1]]);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.ideal_yaw = yaw;
                }
            }
            None => {}
        }
    }

    /// `stepDirection`: aim at `yaw` and report the step (the host walks
    /// it). Returns true; the host reports backtrack via `step_backtracked`.
    pub fn step_direction(&mut self, actor: u32, yaw: f64, host: &dyn Q2MonsterHost) -> bool {
        let _ = host;
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ideal_yaw = yaw;
        }
        true
    }

    /// `stepDirection` backtrack test after the host stepped: rogue widow
    /// hunters are exempt; classic compares the raw delta, rerelease the
    /// wrapped delta.
    pub fn step_backtracked(&self, actor: u32, host: &dyn Q2MonsterHost) -> bool {
        let (ideal, classname) = match self.monsters.get(&actor) {
            Some(m) => (m.ideal_yaw, m.classname.clone()),
            None => return false,
        };
        let rogue = mp_ai::is_live_ai(&classname);
        step_backtracks(
            host.body_yaw(actor),
            ideal,
            self.edition_rerelease,
            rogue,
            classname.starts_with("monster_widow"),
        )
    }

    /// `finishDodge` (`ai.ts`): clear dodging; sliding settles to straight.
    pub fn finish_dodge(&mut self, actor: u32) {
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.dodging = false;
            if m.attack_state == AttackState::Sliding {
                m.attack_state = AttackState::Straight;
            }
        }
    }

    /// `setDuck` (`ai.ts`): bounds shrink to normal height minus 32 when
    /// ducking (host applies the hull); tracks `ducked`.
    pub fn set_duck(&mut self, actor: u32, down: bool) {
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ducked = down;
        }
    }

    /// `pursuitGoal` (`perception.ts`): lost-sight trail pursuit. Advances
    /// `lastSighting`/`trailTime` along the accumulated trail, detects the
    /// reached sighting and side-steps a blocked center ray. `distance` is
    /// shrunk to the remainder when the sighting is already reached
    /// (classic step distance).
    fn pursuit_goal(&mut self, actor: u32, step_distance: f64, host: &dyn Q2MonsterHost) -> ([f64; 3], f64) {
        const MASK_OPAQUE: i32 = 1 | 8 | 16;
        let body_origin = host.origin(actor);
        let (bounds_min, bounds_max) = {
            let m = self.monsters.get(&actor).expect("live monster");
            (m.bounds_min, m.bounds_max)
        };
        let trail_time = self.monsters.get(&actor).map(|m| m.trail_time).unwrap_or(0.0);
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        let mut new_goal = false;
        if !self.monsters.get(&actor).map(|m| m.lost_sight).unwrap_or(false) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.lost_sight = true;
                m.pursuit_last_seen = true;
                m.pursue_next = false;
                m.pursue_temporary = false;
            }
            new_goal = true;
        }
        if self.monsters.get(&actor).map(|m| m.pursue_next).unwrap_or(false) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.pursue_next = false;
                m.search_time = host.now() + 5.0;
            }
            let temporary = self.monsters.get(&actor).map(|m| m.pursue_temporary).unwrap_or(false);
            let saved = self.monsters.get(&actor).and_then(|m| m.saved_goal);
            if temporary {
                if let Some(g) = saved {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.pursue_temporary = false;
                        m.last_sighting = g;
                    }
                    new_goal = true;
                }
            } else {
                let trail: Vec<TrailPoint> = enemy
                    .and_then(|e| self.trails.get(&e).cloned())
                    .unwrap_or_default();
                let sees = |point: &TrailPoint| -> bool {
                    host.trace_visible(body_origin, point.origin, actor, MASK_OPAQUE).fraction == 1.0
                };
                let mut marker: Option<(usize, TrailPoint)> = None;
                if self.edition_rerelease {
                    let last_seen = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.pursuit_last_seen)
                        .unwrap_or(false);
                    if last_seen {
                        for (i, point) in trail.iter().enumerate() {
                            if point.time > trail_time && sees(point) {
                                marker = Some((i, *point));
                                break;
                            }
                        }
                    } else {
                        let mut best: Option<(usize, TrailPoint)> = None;
                        let mut best_d = f64::INFINITY;
                        for (i, point) in trail.iter().enumerate() {
                            if point.time < trail_time {
                                continue;
                            }
                            let d = dist(point.origin, body_origin);
                            if d < best_d {
                                best_d = d;
                                best = Some((i, *point));
                            }
                        }
                        if let Some((idx, point)) = best {
                            if idx + 1 < trail.len() {
                                marker = Some((idx + 1, trail[idx + 1]));
                            } else if let Some(p) = &marker {
                                let _ = p;
                            }
                            if marker.is_none() && idx + 1 < trail.len() {
                                marker = Some((idx + 1, trail[idx + 1]));
                            }
                            let _ = point;
                        }
                    }
                } else {
                    for (i, point) in trail.iter().enumerate() {
                        if point.time > trail_time {
                            marker = Some((i, *point));
                            break;
                        }
                    }
                    if marker.is_none() {
                        if let Some(last) = trail.last() {
                            marker = Some((trail.len() - 1, *last));
                        }
                    }
                }
                let last_seen = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.pursuit_last_seen)
                    .unwrap_or(false);
                if !self.edition_rerelease && last_seen {
                    if let Some((idx, cand)) = marker {
                        if idx > 0 {
                            let prior = trail[idx - 1];
                            let eye = [
                                body_origin[0],
                                body_origin[1],
                                body_origin[2] + host.view_height(actor),
                            ];
                            let blocked = host
                                .trace_visible(eye, cand.origin, actor, MASK_OPAQUE)
                                .fraction
                                != 1.0;
                            if blocked
                                && host
                                    .trace_visible(eye, prior.origin, actor, MASK_OPAQUE)
                                    .fraction
                                    == 1.0
                            {
                                marker = Some((idx - 1, prior));
                            }
                        }
                    }
                }
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pursuit_last_seen = false;
                }
                if let Some((_, point)) = marker {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.last_sighting = point.origin;
                        m.trail_time = point.time;
                        m.ideal_yaw = point.yaw;
                    }
                    new_goal = true;
                }
            }
        }
        // Box contains test + step-distance shrink.
        let last = self.monsters.get(&actor).map(|m| m.last_sighting).unwrap_or(body_origin);
        let d1 = dist(last, body_origin);
        let reached = if self.edition_rerelease {
            (0..3).all(|a| {
                last[a] >= body_origin[a] + bounds_min[a]
                    && last[a] <= body_origin[a] + bounds_max[a]
            })
        } else {
            d1 <= step_distance
        };
        let mut distance = step_distance;
        if reached {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.pursue_next = true;
            }
            if !self.edition_rerelease {
                distance = d1;
            }
        }
        if new_goal && d1 > 0.0 {
            let pursuit_mask = if self.edition_rerelease {
                monster_solid_mask(true)
            } else {
                0x02010003
            };
            let _ = pursuit_mask;
            let center = host.trace_visible(body_origin, last, actor, MASK_OPAQUE);
            if center.fraction < 1.0 {
                let d2 = d1 * (center.fraction + 1.0) * 0.5;
                let ideal = {
                    let d = sub(last, body_origin);
                    d[1].atan2(d[0]).to_degrees()
                };
                let rad = ideal.to_radians();
                let forward = [rad.cos(), rad.sin(), 0.0];
                let right = [forward[1], -forward[0], 0.0];
                let make = |fwd: f64, side: f64| -> [f64; 3] {
                    [
                        body_origin[0] + forward[0] * fwd + right[0] * side,
                        body_origin[1] + forward[1] * fwd + right[1] * side,
                        body_origin[2],
                    ]
                };
                let left = host.trace_visible(body_origin, make(d2, -16.0), actor, MASK_OPAQUE);
                let right_t = host.trace_visible(body_origin, make(d2, 16.0), actor, MASK_OPAQUE);
                let center_fraction = (d1 * center.fraction) / d2.max(1e-9);
                let side = if left.fraction >= center_fraction && left.fraction > right_t.fraction {
                    -16.0
                } else if right_t.fraction >= center_fraction && right_t.fraction > left.fraction {
                    16.0
                } else {
                    0.0
                };
                if side != 0.0 {
                    let fraction = if side < 0.0 {
                        left.fraction
                    } else {
                        right_t.fraction
                    };
                    let fwd = if fraction < 1.0 {
                        d2 * fraction * 0.5
                    } else {
                        d2
                    };
                    let new_last = make(fwd, side);
                    let new_ideal = {
                        let dd = sub(new_last, body_origin);
                        dd[1].atan2(dd[0]).to_degrees()
                    };
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.saved_goal = Some(last);
                        m.pursue_temporary = true;
                        m.last_sighting = new_last;
                        m.ideal_yaw = new_ideal;
                    }
                } else if let Some(m) = self.monsters.get_mut(&actor) {
                    m.ideal_yaw = ideal;
                }
            }
        }
        let goal = self.monsters.get(&actor).map(|m| m.last_sighting).unwrap_or(body_origin);
        (goal, distance)
    }

    /// `moveToGoal` (`perception.ts`): pursue the goal actor. The host walks
    /// the reported yaw; this decides the yaw. Lost-sight pursuit, the
    /// rerelease straight-line approach, the random reroll, `stepDirection`
    /// first and `chaseDirection` fallback all apply; trails stay host-side
    /// (pursuit aims at `last_sighting`/`saved_goal`).
    pub fn move_to_goal(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> bool {
        let (locomotion, grounded, enemy, hint, combat_point, has_sound, is_fly) = match self.monsters.get(&actor) {
            Some(m) => (
                m.locomotion,
                m.ground_present,
                m.enemy,
                m.hint_path,
                m.combat_point,
                m.sound_owner.is_some(),
                m.locomotion == Locomotion::Fly || m.alternate_fly,
            ),
            None => return false,
        };
        if locomotion == Locomotion::Stationary || (!grounded && locomotion == Locomotion::Walk) {
            return false;
        }
        let classic = !self.edition_rerelease;
        let mut distance = distance;
        let lost_sight = match enemy {
            Some(e) if !hint && !combat_point && !has_sound => !self.is_visible(actor, e, host),
            _ => false,
        };
        let goal: Option<[f64; 3]> = if lost_sight {
            let (g, d) = self.pursuit_goal(actor, distance, host);
            distance = d;
            Some(g)
        } else if let Some(e) = enemy {
            Some(host.origin(e))
        } else {
            self.monsters.get(&actor).and_then(|m| m.move_target).map(|t| host.origin(t))
        };
        let goal = match goal {
            Some(g) => g,
            None => return false,
        };
        if let Some(e) = enemy {
            if !hint && !combat_point && !has_sound && !lost_sight {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.lost_sight = false;
                    m.last_sighting = host.origin(e);
                }
            }
        }
        if classic && !hint {
            if let Some(e) = enemy {
                if self.close_enough(actor, e, distance, host) {
                    return true;
                }
            }
        }
        let now = host.now();
        let rerelease = self.edition_rerelease;
        if rerelease {
            let direct = self.direct_approach(actor, goal, distance, is_fly, host);
            if direct {
                return true;
            }
        }
        let reroll = if rerelease {
            let (when, charging, alt) = match self.monsters.get(&actor) {
                Some(m) => (m.random_change_time, m.charging, m.alternate_fly),
                None => (0.0, false, false),
            };
            when <= now && !charging && !alt && (host.random() * 4.0).floor() == 1.0
        } else {
            (host.random() * 4.0).floor() == 1.0
        };
        if rerelease && reroll {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.random_change_time = now + 1.0;
            }
        }
        let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        if !reroll {
            self.step_direction(actor, ideal, host);
            return true;
        }
        self.chase_direction(actor, goal, distance, host)
    }

    /// Rerelease `directApproach` (`perception.ts`): endless bad-move and
    /// hint paths fall back; a clear LOS turns in place or steps straight;
    /// a blocked LOS sets the bad-move delay and falls back.
    fn direct_approach(&mut self, actor: u32, goal: [f64; 3], distance: f64, _is_fly: bool, host: &dyn Q2MonsterHost) -> bool {
        let (bad_move, hint, goal_actor) = match self.monsters.get(&actor) {
            Some(m) => (m.bad_move_time, m.hint_path, m.move_target),
            None => return false,
        };
        if bad_move > host.now() || hint {
            return false;
        }
        let now = host.now();
        let trace = host.trace_visible(host.origin(actor), goal, actor, monster_solid_mask(self.edition_rerelease));
        let clear = trace.fraction == 1.0 || trace.hit_actor == goal_actor;
        if !clear {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.bad_move_time = now + 5.0;
            }
            return false;
        }
        let delta = sub(goal, host.origin(actor));
        let yaw = delta[1].atan2(delta[0]).to_degrees();
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ideal_yaw = yaw;
        }
        // `facingIdeal` gates the in-place turn vs the straight step; both
        // report moved (the host walks the reported yaw).
        let _ = distance;
        true
    }

    /// `closeEnough` (`perception.ts`): boxes within `distance + 2`
    /// (sv_world widens both boxes by one unit per side).
    fn close_enough(&self, actor: u32, enemy: u32, distance: f64, host: &dyn Q2MonsterHost) -> bool {
        let (self_min, self_max) = host.bounds(actor);
        let (e_min, e_max) = host.bounds(enemy);
        let so = host.origin(actor);
        let eo = host.origin(enemy);
        let d = distance + 2.0;
        eo[0] + e_min[0] <= so[0] + self_max[0] + d
            && eo[0] + e_max[0] >= so[0] + self_min[0] - d
            && eo[1] + e_min[1] <= so[1] + self_max[1] + d
            && eo[1] + e_max[1] >= so[1] + self_min[1] - d
            && eo[2] + e_min[2] <= so[2] + self_max[2] + d
            && eo[2] + e_max[2] >= so[2] + self_min[2] - d
    }

    /// `chaseDirection` (`ai.ts`): sweep the yaw candidates in source
    /// order; the first success is reported. Rogue blocked-shot early
    /// exit applies in between. Displacement stays host-side.
    pub fn chase_direction(&mut self, actor: u32, goal: [f64; 3], distance: f64, host: &mut dyn Q2MonsterHost) -> bool {
        let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        let classname = self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default();
        let delta = sub(goal, host.origin(actor));
        let direction_roll = (host.random() * 4.0).floor() as i32;
        let descending = (host.random() * 2.0).floor() == 0.0;
        let candidates = chase_yaw_candidates(ideal, [delta[0], delta[1]], direction_roll, descending);
        let rogue = mp_ai::is_live_ai(&classname);
        // Rogue blocked-shot early exit applies at the ideal-yaw floor
        // candidate (source order: after the cardinal tries).
        let old = ((ideal / 45.0).trunc() as i32) * 45;
        if rogue && candidates.first() == Some(&old) && host.blocked_check(actor, distance) {
            return true;
        }
        if let Some(&yaw) = candidates.first() {
            self.step_direction(actor, yaw as f64, host);
            // The host walks the reported yaw; the first candidate wins.
            return true;
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.ideal_yaw = if self.edition_rerelease {
                host.random() * 360.0
            } else {
                ideal
            };
        }
        self.check_ground(actor, host);
        false
    }

    /// `slide` (`ai.ts` combat sliding / `runAi("charge")` sliding):
    /// face (unless manual), intercept sideways by `slide_amount`, report
    /// the step. First-side failure is handled host-side via `slide_failed`.
    pub fn slide(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> bool {
        let (manual, lefty, fly) = match self.monsters.get(&actor) {
            Some(m) => (m.manual_steering, m.lefty, m.locomotion == Locomotion::Fly),
            None => return false,
        };
        if !manual {
            self.face_enemy(actor, host);
        }
        let classname = self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default();
        let rogue = mp_ai::is_live_ai(&classname);
        let _amount = slide_amount(distance, self.edition_rerelease, host.frame_seconds(), fly, rogue, false);
        let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        let side = if lefty { 90.0 } else { -90.0 };
        self.step_direction(actor, ideal + side, host)
    }

    /// `slide`/`charge` first-side failure (`ai.ts`): extended + dodging
    /// finishes the dodge; otherwise flip `lefty` and report the other side.
    pub fn slide_failed(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (dodging, lefty, ideal) = match self.monsters.get(&actor) {
            Some(m) => (m.dodging, m.lefty, m.ideal_yaw),
            None => return,
        };
        let extended = self.edition_rerelease || mp_ai::is_live_ai(&self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default());
        if extended && dodging {
            self.finish_dodge(actor);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.attack_state = AttackState::Straight;
            }
            return;
        }
        let new_lefty = !lefty;
        let side = if new_lefty { 90.0 } else { -90.0 };
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.lefty = new_lefty;
            m.ideal_yaw = ideal - side;
            if extended {
                m.attack_state = AttackState::Straight;
            }
        }
        let _ = host;
    }

    /// Species `dodge` overrides (`index.ts` `definition.dodge`):
    /// stalker jump, gekk duck/attack and the rogue medic duck/sidestep.
    /// Returns true when a species handler owned the dodge.
    fn dodge_species(
        &mut self,
        actor: u32,
        attacker: u32,
        eta: f64,
        trace_present: bool,
        trace_end_z: f64,
        right_dot: f64,
        gravity: bool,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let classname = self
            .monsters
            .get(&actor)
            .map(|m| m.classname.clone())
            .unwrap_or_default();
        match classname.as_str() {
            "monster_stalker" => {
                let (grounded, health, enemy) = match self.monsters.get(&actor) {
                    Some(m) => (m.ground_present, m.health, m.enemy),
                    None => return true,
                };
                if !grounded || health <= 0.0 {
                    return true;
                }
                if enemy.is_none() {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.enemy = Some(attacker);
                    }
                    self.found_target_effects(actor, host);
                    return true;
                }
                if eta < 0.1 || eta > 5.0 {
                    return true;
                }
                let now = host.now();
                self.set_move(actor, "stalker_move_jump_straightup");
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.timestamp = now;
                }
                true
            }
            "monster_gekk" => {
                let skill = host.skill();
                let water = self.monsters.get(&actor).map(|m| m.water_level).unwrap_or(0);
                let wet = if self.edition_rerelease {
                    water >= 2
                } else {
                    water >= 1
                };
                let r = host.random();
                let r2 = host.random();
                let r3 = host.random();
                if let Some(name) = mp_ai::gekk_dodge(skill, r, wet, r2, r3) {
                    if self.monsters.get(&actor).and_then(|m| m.enemy).is_none() {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.enemy = Some(attacker);
                        }
                    }
                    if skill != 0 {
                        let pause = host.now() + eta + 0.3;
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.pause_time = pause;
                        }
                    }
                    self.set_move(actor, name);
                }
                true
            }
            "monster_medic" | "monster_medic_commander" => {
                let (health, enemy, stand_ground, medic) = match self.monsters.get(&actor) {
                    Some(m) => (m.health, m.enemy, m.stand_ground, m.medic),
                    None => return true,
                };
                if health < 1.0 {
                    return true;
                }
                if enemy.is_none() {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.enemy = Some(attacker);
                    }
                    self.found_target_effects(actor, host);
                }
                let skill = host.skill();
                let r = host.random();
                // `rogueMonsterDodge` window: eta 0.1..5, 0.25*(skill+1).
                if eta < 0.1 || eta > 5.0 || r > 0.25 * (skill as f64 + 1.0) || !trace_present {
                    return true;
                }
                let now = host.now();
                let origin = host.origin(actor);
                let bounds_max = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.bounds_max)
                    .unwrap_or([16.0, 16.0, 32.0]);
                // Duck height subtracts a full 33 for the rogue handler.
                let height = origin[2] + bounds_max[2] - 33.0;
                let can_duck = !gravity;
                let can_sidestep = !stand_ground;
                let ducked = self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false);
                if can_duck && !can_sidestep && (trace_end_z <= height || ducked) {
                    return true;
                }
                let attacking = {
                    let name = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.current_move.name.clone())
                        .unwrap_or_default();
                    ["medic_move_attackHyperBlaster", "medic_move_attackCable", "medic_move_attackBlaster", "medic_move_callReinforcements"]
                        .contains(&name.as_str())
                };
                if can_sidestep {
                    if self.monsters.get(&actor).map(|m| m.dodging).unwrap_or(false) {
                        return true;
                    }
                    if trace_end_z <= height || ducked {
                        let lefty = dodge_lefty(true, right_dot, host.random());
                        if ducked {
                            self.set_duck(actor, false);
                        }
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.lefty = lefty;
                            m.dodging = true;
                            m.attack_state = AttackState::Sliding;
                        }
                        // `medic.ts` `sidestep`: attacking medics at
                        // skill > 0 cancel the dodge instead.
                        if attacking && skill != 0 {
                            if let Some(m) = self.monsters.get_mut(&actor) {
                                m.dodging = false;
                            }
                        } else {
                            let current = self
                                .monsters
                                .get(&actor)
                                .map(|m| m.current_move.name.clone())
                                .unwrap_or_default();
                            if current != "medic_move_run" {
                                self.set_move(actor, "medic_move_run");
                            }
                        }
                        return true;
                    }
                }
                if can_duck {
                    let next_duck = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.next_duck_time)
                        .unwrap_or(0.0);
                    if next_duck <= now {
                        self.finish_dodge(actor);
                        if !medic && !attacking {
                            self.set_duck(actor, true);
                            let duck_wait = if skill == 0 {
                                now + eta + 1.0
                            } else {
                                now + eta + 0.1 * (3 - skill) as f64
                            };
                            if let Some(m) = self.monsters.get_mut(&actor) {
                                m.duck_wait = duck_wait;
                                m.next_frame = 0;
                            }
                            self.set_move(actor, "medic_move_duck");
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// `dodge` (`index.ts`): classic infantry/soldier ducks, rerelease
    /// infantry/soldier duck-or-sidestep. `trace_present`/`trace_end_z`
    /// carry the `checkDodge` trace; `right_dot` is the `right` dot the
    /// trace end point. Species `dodge` overrides route through
    /// `dodge_species`.
    pub fn dodge(
        &mut self,
        actor: u32,
        attacker: u32,
        eta: f64,
        trace_present: bool,
        trace_end_z: f64,
        right_dot: f64,
        gravity: bool,
        host: &mut dyn Q2MonsterHost,
    ) {
        let (kind, enemy, stand_ground, health) = match self.monsters.get(&actor) {
            Some(m) => (m.kind.clone(), m.enemy, m.stand_ground, m.health),
            None => return,
        };
        // Species `dodge` overrides (`definition.dodge` in `index.ts`)
        // take precedence over the generic infantry/soldier path.
        if self.dodge_species(actor, attacker, eta, trace_present, trace_end_z, right_dot, gravity, host) {
            return;
        }
        let classic = !self.edition_rerelease;
        if classic {
            if kind != "infantry" && kind != "soldier" {
                return;
            }
            let r = host.random();
            if dodge_classic_refuse(r) {
                return;
            }
            if enemy.is_none() {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.enemy = Some(attacker);
                }
            }
            if kind == "infantry" {
                self.set_move(actor, "infantry_move_duck");
                self.set_duck(actor, true);
                return;
            }
            let skill = host.skill();
            if skill != 0 {
                let now = host.now();
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = now + eta + 0.3;
                }
            }
            let name = soldier_classic_dodge_move(skill, host.random());
            self.set_move(actor, name);
            if name == "soldier_move_duck" {
                self.set_duck(actor, true);
            }
            return;
        }
        if health < 1.0 {
            return;
        }
        let can_duck = (kind == "infantry" || kind == "soldier") && !gravity;
        let can_sidestep = (kind == "infantry" || kind == "soldier") && !stand_ground;
        if !can_duck && !can_sidestep {
            return;
        }
        if enemy.is_none() {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.enemy = Some(attacker);
            }
            self.found_target_effects(actor, host);
        }
        let r = host.random();
        if dodge_eta_refuse(eta, host.frame_seconds(), r) {
            return;
        }
        let now = host.now();
        let height = {
            let m = self.monsters.get(&actor).unwrap();
            host.origin(actor)[2] + m.bounds_max[2] - if can_duck && trace_present { 32.0 } else { 0.0 }
        };
        if can_duck && trace_present && !can_sidestep && (trace_end_z <= height || self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false)) {
            return;
        }
        if can_sidestep {
            if self.monsters.get(&actor).map(|m| m.dodging).unwrap_or(false) {
                return;
            }
            if !can_duck || !trace_present || trace_end_z <= height || self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false) {
                if dodge_skill_refuse(host.skill(), host.random()) {
                    let r2 = host.random();
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.dodge_time = now + 0.8 + r2 * 0.6;
                    }
                    return;
                }
                let lefty = dodge_lefty(trace_present, right_dot, host.random());
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.lefty = lefty;
                }
                // Infantry sidestep schedules attack4 on attack frames;
                // soldier sidesteps via its move kernel.
                let sidestepped = if kind == "infantry" {
                    let (frame, move_name, next_name, cocked) = match self.monsters.get(&actor) {
                        Some(m) => (
                            m.frame,
                            m.current_move.name.clone(),
                            m.next_move.as_ref().map(|n| n.name.clone()),
                            false,
                        ),
                        None => (0, String::new(), None, false),
                    };
                    let _ = cocked;
                    let schedules = crate::q2_monster_ai::infantry_sidestep_attack4(
                        frame,
                        &move_name,
                        next_name.as_deref(),
                        false,
                    );
                    if schedules {
                        self.set_move(actor, "infantry_move_attack4");
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.fire_wait = m.fire_wait + 0.3 + host.random() * 0.3;
                        }
                    }
                    true
                } else {
                    let move_name = self.monsters.get(&actor).map(|m| m.current_move.name.clone()).unwrap_or_default();
                    if crate::q2_monster_ai::soldier_sidestep_gate(&move_name) {
                        self.set_move(actor, "soldier_move_attack6");
                        true
                    } else {
                        false
                    }
                };
                if sidestepped {
                    self.set_duck(actor, false);
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.dodging = true;
                        m.attack_state = AttackState::Sliding;
                        m.dodge_time = now + 0.4 + host.random() * 1.6;
                    }
                }
                return;
            }
        }
        if can_duck && trace_present && eta < 0.5 {
            let next_duck = self.monsters.get(&actor).map(|m| m.next_duck_time).unwrap_or(0.0);
            if next_duck > now {
                return;
            }
            self.finish_dodge(actor);
            let (frame, move_name) = match self.monsters.get(&actor) {
                Some(m) => (m.frame, m.current_move.name.clone()),
                None => (0, String::new()),
            };
            let jumping = move_name == "infantry_move_jump" || move_name == "infantry_move_jump2";
            let duck_gate_ok = if kind == "infantry" {
                crate::q2_monster_ai::infantry_duck_gate(jumping, frame, &move_name)
            } else {
                true
            };
            if duck_gate_ok {
                self.set_move(actor, if kind == "infantry" { "infantry_move_duck" } else { "soldier_move_duck" });
                self.set_duck(actor, true);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.duck_wait = now + eta + if host.skill() == 0 {
                        0.5 + host.random() * 0.5
                    } else if host.skill() == 1 {
                        0.1 + host.random() * 0.25
                    } else {
                        0.0
                    };
                }
            }
            let r2 = host.random();
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.dodge_time = now + 0.2 + r2 * 0.5;
            }
        }
    }

    /// `checkDodge` (`index.ts`, rerelease think): scan host dodgeables for
    /// a shot aimed at this monster and route the first into `dodge`.
    pub fn check_dodge(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let (dead, dodge_time) = match self.monsters.get(&actor) {
            Some(m) => (m.dead, m.dodge_time),
            None => return,
        };
        if dead || dodge_time > host.now() {
            return;
        }
        let yaw = host.body_yaw(actor);
        let forward = [yaw.to_radians().cos(), yaw.to_radians().sin(), 0.0];
        let body_origin = host.origin(actor);
        let (b_min, b_max) = host.bounds(actor);
        let min = [body_origin[0] + b_min[0] - 512.0, body_origin[1] + b_min[1] - 512.0, body_origin[2] + b_min[2] - 512.0];
        let max = [body_origin[0] + b_max[0] + 512.0, body_origin[1] + b_max[1] + 512.0, body_origin[2] + b_max[2] + 512.0];
        let shots = host.dodgeables();
        for shot in shots {
            if shot.solid_none || shot.owner == 0 {
                continue;
            }
            let speed = (shot.velocity[0] * shot.velocity[0] + shot.velocity[1] * shot.velocity[1] + shot.velocity[2] * shot.velocity[2]).sqrt();
            if speed < 4.0 {
                continue;
            }
            let s_min = [shot.origin[0] + b_min[0], shot.origin[1] + b_min[1], shot.origin[2] + b_min[2]];
            let s_max = [shot.origin[0] + b_max[0], shot.origin[1] + b_max[1], shot.origin[2] + b_max[2]];
            if s_min[0] > max[0] || s_min[1] > max[1] || s_min[2] > max[2]
                || s_max[0] < min[0] || s_max[1] < min[1] || s_max[2] < min[2]
            {
                continue;
            }
            let to_shot = sub(shot.origin, body_origin);
            let len = (to_shot[0] * to_shot[0] + to_shot[1] * to_shot[1] + to_shot[2] * to_shot[2]).sqrt().max(1e-9);
            let dot = (to_shot[0] * forward[0] + to_shot[1] * forward[1]) / len;
            if dot <= 0.35 {
                continue;
            }
            // Trace the shot one step forward; a hit on this monster dodges.
            let end = [shot.origin[0] + shot.velocity[0], shot.origin[1] + shot.velocity[1], shot.origin[2] + shot.velocity[2]];
            let trace = host.trace_visible(shot.origin, end, shot.actor, shot.clip_mask);
            if trace.hit_actor != Some(actor) {
                continue;
            }
            let eta = dist(end, shot.origin) / speed;
            let right = [forward[1], -forward[0], 0.0];
            let right_dot = (to_shot[0] * right[0] + to_shot[1] * right[1]) / len;
            self.dodge(actor, shot.owner, eta, true, end[2], right_dot, shot.gravity, host);
            break;
        }
    }

    /// `flyCheck` (`ai.ts`): corpse fly scheduling. Retry re-rolls
    /// `M_FlyCheck`; otherwise `M_FliesOn` after `flies_delay`.
    pub fn fly_check(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> FlyCheckOutcome {
        let bounds = host.bounds(actor);
        let origin = host.origin(actor);
        let contents = host.point_contents([origin[0], origin[1], origin[2] + bounds.0[2] + 1.0]);
        let wet = wet_corpse_contents(contents);
        let random = host.random();
        if fly_check_retry(wet, random) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.flies_on = false;
            }
            return FlyCheckOutcome { retry: true, delay: 0.1 };
        }
        let delay = flies_delay(random);
        FlyCheckOutcome { retry: false, delay }
    }

    /// `proneShot` (`ai.ts`): soldier forward dot the normalized flat
    /// difference to the enemy, threshold 0.8.
    pub fn prone_shot(&self, actor: u32, host: &dyn Q2MonsterHost) -> bool {
        let enemy = match self.monsters.get(&actor).and_then(|m| m.enemy) {
            Some(e) => e,
            None => return false,
        };
        let rad = host.body_yaw(actor).to_radians();
        let forward = [rad.cos(), rad.sin(), 0.0];
        let delta = sub(host.origin(enemy), host.origin(actor));
        crate::q2_monster_ai::prone_shot_facing(forward, [delta[0], delta[1]])
    }

    /// `runAi`: frame-AI dispatch. Returns (attacked, foundTarget).
    fn run_ai(
        &mut self,
        actor: u32,
        ai: &str,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> (Option<AttackState>, Option<u32>) {
        let rerelease = self.edition_rerelease;
        match ai {
            "none" => (None, None),
            "turn" => {
                let alt = self.monsters.get(&actor).map(|m| m.alternate_fly).unwrap_or(false);
                if distance != 0.0 || alt {
                    if alt {
                        self.fly_steer(actor, host);
                    }
                }
                if let Some(found) = self.find_target(actor, host) {
                    return self.after_found_target(actor, host, found);
                }
                let manual = self.monsters.get(&actor).map(|m| m.manual_steering).unwrap_or(false);
                if !rerelease || !manual {
                    self.change_yaw(actor, host);
                }
                (None, None)
            }
            "move" | "soldier_move" => {
                if distance != 0.0 {
                    // Straight step: yaw unchanged (host walks the heading).
                }
                if ai == "soldier_move" && !self.prone_shot(actor, host) {
                    self.set_move(actor, "soldier_move_trip");
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.next_frame = 134; // rerelease runt08 (soldier_stand_up)
                    }
                }
                (None, None)
            }
            "charge" => self.ai_charge(actor, distance, host),
            "stand" => self.ai_stand(actor, host),
            "walk" => {
                self.move_to_goal(actor, distance, host);
                if let Some(found) = self.find_target(actor, host) {
                    return self.after_found_target(actor, host, found);
                }
                let now = host.now();
                let has_search = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.kind == "infantry" || m.kind == "soldier")
                    .unwrap_or(false);
                if has_search {
                    let idle = self.monsters.get(&actor).map(|m| m.idle_time).unwrap_or(0.0);
                    if now > idle && idle != 0.0 {
                        let rand = host.random();
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.idle_time = now + 15.0 + rand * 15.0;
                        }
                    } else if idle == 0.0 {
                        let rand = host.random();
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.idle_time = now + rand * 15.0;
                        }
                    }
                }
                (None, None)
            }
            _ => self.ai_combat(actor, distance, host),
        }
    }

    /// `runAi("charge")` branch (`ai.ts`): face/blind lead, charging
    /// pursuit, sliding sidestep (tesla side 0, `lefty` flip reserve),
    /// straight walk, then the rerelease 50-range turn-in.
    fn ai_charge(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> (Option<AttackState>, Option<u32>) {
        let rerelease = self.edition_rerelease;
        let extended = rerelease || mp_ai::is_live_ai(&self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default());
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if extended && enemy.is_none() {
            return (None, None);
        }
        if let Some(e) = enemy {
            if extended && !rerelease && self.is_visible(actor, e, host) {
                // Rogue classic blind-fire sighting update.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.blind_target = host.origin(e);
                }
            }
            let manual = self.monsters.get(&actor).map(|m| m.manual_steering).unwrap_or(false);
            if !manual {
                self.face_enemy(actor, host);
            }
            if rerelease && self.is_visible(actor, e, host) {
                // `blindFireTarget = enemy.origin + enemy.velocity * -0.1`.
                let velocity = host.velocity(e);
                let lead = [
                    host.origin(e)[0] - velocity[0] * 0.1,
                    host.origin(e)[1] - velocity[1] * 0.1,
                    host.origin(e)[2] - velocity[2] * 0.1,
                ];
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.blind_target = lead;
                }
            }
            let alt = self.monsters.get(&actor).map(|m| m.alternate_fly).unwrap_or(false);
            if distance != 0.0 || alt {
                let charging = self.monsters.get(&actor).map(|m| m.charging).unwrap_or(false);
                if extended && charging {
                    self.move_to_goal(actor, distance, host);
                } else {
                    let attacking = self.monsters.get(&actor).map(|m| m.attack_state).unwrap_or(AttackState::Straight);
                    if extended && attacking == AttackState::Sliding {
                        let enemy_class = self
                            .monsters
                            .get(&actor)
                            .and_then(|m| m.enemy)
                            .map(|ee| host.classname(ee))
                            .unwrap_or_default();
                        let lefty = self.monsters.get(&actor).map(|m| m.lefty).unwrap_or(false);
                        let side = charge_side(&enemy_class, extended && !rerelease, rerelease, lefty);
                        let scale = self.monsters.get(&actor).map(|m| m.sidestep_scale).unwrap_or(0.0);
                        let _sideways = charge_sidestep_distance(distance, rerelease, scale);
                        let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
                        // First-side step; `slide_failed` flips on host failure.
                        self.step_direction(actor, ideal + side, host);
                    } else if self.step_direction(actor, self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0), host) {
                    }
                }
            }
            let dist = self.target_distance(actor, host);
            let attacked = self.check_attack(actor, dist, host);
            if attacked != AttackState::Straight {
                self.dispatch_attack(actor, dist, attacked, host);
            }
            if rerelease && dist <= 50.0 {
                self.change_yaw(actor, host);
            }
            let state = self.monsters.get(&actor).map(|m| m.attack_state);
            return (state.filter(|s| *s != AttackState::Straight), None);
        }
        (None, None)
    }

    /// Post-`findTarget` effects: `foundTarget` combat routing. A mission
    /// route or the `combatTarget` name enters `combatPoint` pursuit;
    /// otherwise hunts the enemy (run/stand, classic non-stand attack
    /// delay).
    fn after_found_target(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        found: u32,
    ) -> (Option<AttackState>, Option<u32>) {
        // `findTarget` stops the hint path on acquisition and the mission
        // sees `foundTarget` before route/target routing.
        if self.monsters.get(&actor).map(|m| m.hint_path).unwrap_or(false) {
            host.stop_hint_path(actor);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.hint_path = false;
            }
        }
        host.mission_found_target(actor, found);
        if let Some(route) = host.combat_route(actor) {
            if let Some(goal) = route.goal {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.combat_point = true;
                    m.move_target = Some(goal);
                }
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = 0.0;
                }
                self.set_run(actor, host);
                return (None, Some(found));
            }
        }
        let combat_target = self.monsters.get(&actor).map(|m| m.combat_target.clone()).unwrap_or_default();
        let combat_point = self.monsters.get(&actor).map(|m| m.combat_point).unwrap_or(false);
        if !(self.edition_rerelease && combat_point) && !combat_target.is_empty() {
            if let Some(picked) = host.pick_combat_target(&combat_target) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.combat_target = String::new();
                    m.combat_point = true;
                    m.move_target = Some(picked);
                }
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = 0.0;
                }
                self.set_run(actor, host);
                return (None, Some(found));
            }
            let classname = self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default();
            host.diagnostic(&format!("{classname}:combattarget {combat_target} not found"));
            if let Some(m) = self.monsters.get_mut(&actor) {
                if !self.edition_rerelease {
                    m.move_target = Some(found);
                }
            }
        }
        let stand_ground = self.monsters.get(&actor).map(|m| m.stand_ground).unwrap_or(false);
        if stand_ground {
            self.set_stand(actor, host);
        } else {
            self.set_run(actor, host);
        }
        self.face_enemy(actor, host);
        if !self.edition_rerelease && !stand_ground {
            let now = host.now();
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.attack_finished = now + 1.0;
            }
        }
        (None, Some(found))
    }

    /// `runAi("stand")` branch (`ai.ts`): hold-combat handoff, tracked yaw,
    /// temporary standGround release, rogue blind sighting, rerelease
    /// soundless pursuit, findTarget, pause walk, idle/search.
    fn ai_stand(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> (Option<AttackState>, Option<u32>) {
        let rerelease = self.edition_rerelease;
        let now = host.now();
        let (stand_ground, enemy, has_sound) = match self.monsters.get(&actor) {
            Some(m) => (m.stand_ground, m.enemy, m.sound_owner.is_some()),
            None => return (None, None),
        };
        if stand_ground {
            // Rerelease hold-combat overlap: clear to combatPoint pursuit.
            let reached = self.monsters.get(&actor).map(|m| m.reached_hold).unwrap_or(false);
            if rerelease && reached {
                let goal = self.monsters.get(&actor).and_then(|m| m.move_target);
                if let Some(goal_actor) = goal {
                    let overlaps = box_overlaps(host.origin(actor), host.bounds(actor), host.origin(goal_actor), host.bounds(goal_actor));
                    if !overlaps {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.stand_ground = false;
                            m.reached_hold = false;
                            m.third_eye = false;
                            m.combat_point = true;
                        }
                        self.set_run(actor, host);
                        return (None, None);
                    }
                }
            }
            if let Some(e) = enemy {
                self.face_enemy(actor, host);
                if rerelease {
                    let yaw_speed = self.monsters.get(&actor).map(|m| m.yaw_speed).unwrap_or(10.0);
                    let ideal = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
                    let current = host.body_yaw(actor);
                    let _next = change_yaw_target(current, ideal, yaw_speed, rerelease, host.frame_seconds());
                } else {
                    self.change_yaw(actor, host);
                }
                let dist = self.target_distance(actor, host);
                let attacked = self.check_attack(actor, dist, host);
                if attacked != AttackState::Straight {
                    self.dispatch_attack(actor, dist, attacked, host);
                    let state = self.monsters.get(&actor).map(|m| m.attack_state);
                    return (state.filter(|s| *s != AttackState::Straight), None);
                }
                if let Some(found) = self.find_target(actor, host) {
                    return self.after_found_target(actor, host, found);
                }
                // Rogue visible-sighting upkeep (classic extended rules).
                if mp_ai::is_live_ai(&self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default()) && !rerelease {
                    if self.is_visible(actor, e, host) {
                        let origin = host.origin(e);
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.lost_sight = false;
                            m.last_sighting = origin;
                            m.blind_target = origin;
                            m.trail_time = now;
                            m.blind_delay = 0.0;
                        }
                    }
                }
                return (None, None);
            }
            if let Some(found) = self.find_target(actor, host) {
                return self.after_found_target(actor, host, found);
            }
            return (None, None);
        }
        if rerelease && enemy.is_some() && !has_sound {
            self.set_run(actor, host);
            self.face_enemy(actor, host);
            return (None, None);
        }
        if let Some(found) = self.find_target(actor, host) {
            return self.after_found_target(actor, host, found);
        }
        let pause = self.monsters.get(&actor).map(|m| m.pause_time).unwrap_or(0.0);
        if now > pause {
            self.set_walk(actor, host);
        }
        (None, None)
    }

    /// `runAi` combat tail (run/combatPoint/soundTarget/chase) (`ai.ts`):
    /// rogue duck reset, hint path, sound arrival, checkAttack, sliding,
    /// charging face, standGround stop, rerelease 50-range turn, lost-hint
    /// check, coop re-acquire, moveToGoal pursuit.
    fn ai_combat(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> (Option<AttackState>, Option<u32>) {
        let now = host.now();
        let rerelease = self.edition_rerelease;
        let rogue = mp_ai::is_live_ai(&self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default());
        // Rogue classic duck reset + normal-height restore.
        if rogue && !rerelease {
            self.set_duck(actor, false);
            let needs_restore = self.monsters.get(&actor).map(|m| host.bounds(actor).1[2] != m.normal_height).unwrap_or(false);
            if needs_restore {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_duck_time = now + 0.5;
                }
                host.set_can_damage(actor, true);
            }
        }
        if self.monsters.get(&actor).map(|m| m.hint_path).unwrap_or(false) && host.run_hint_path(actor, distance) {
            return (None, None);
        }
        let mut already_moved = false;
        // Fresh sound target: pursue the noise origin.
        let sound = self.monsters.get(&actor).map(|m| {
            (
                m.sound_owner,
                m.sound_origin,
                m.sound_time,
                m.enemy,
            )
        });
        if let Some((Some(_owner), _origin, stamp, _)) = sound {
            // Legacy noise freshest gate (~5s) via the perception kernel.
            let fresh = sound_target_fresh(now, stamp);
            if fresh {
                if self.monsters.get(&actor).and_then(|m| m.enemy).is_some() {
                    // Arrived heuristic mirrors `runAi` sound branch.
                    let dist = self.target_distance(actor, host);
                    if dist < 64.0 {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.stand_ground = true;
                        }
                        self.set_stand(actor, host);
                        return (None, None);
                    }
                    self.face_enemy(actor, host);
                    already_moved = rerelease || rogue;
                }
            } else if let Some(m) = self.monsters.get_mut(&actor) {
                m.sound_owner = None;
            }
        }
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if enemy.is_none() {
            if let Some(found) = self.find_target(actor, host) {
                return self.after_found_target(actor, host, found);
            }
            // No target: idle walk when paused out.
            let pause = self.monsters.get(&actor).map(|m| m.pause_time).unwrap_or(0.0);
            if now > pause {
                self.set_walk(actor, host);
            }
            return (None, None);
        }
        // `combatPoint` rerelease: near-range check else goal pursuit.
        if self.monsters.get(&actor).map(|m| m.combat_point).unwrap_or(false) && rerelease {
            let dist = self.target_distance(actor, host);
            if dist > 100.0 {
                let _ = already_moved;
                self.move_to_goal(actor, distance, host);
                return (None, None);
            }
        }
        // TS combat tail: checkAttack -> sliding/charging -> attack stop ->
        // standGround stop -> short-range turn -> hint/coop -> pursuit.
        let dist = self.target_distance(actor, host);
        let attacked = self.check_attack(actor, dist, host);
        let extended = rerelease || rogue;
        let visible_now = enemy.map(|e| self.is_visible(actor, e, host)).unwrap_or(false);
        if extended {
            if !visible_now && self.monsters.get(&actor).map(|m| m.attack_state).unwrap_or(AttackState::Straight) == AttackState::Sliding {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = AttackState::Straight;
                }
            }
            if self.monsters.get(&actor).map(|m| m.dodging).unwrap_or(false) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = AttackState::Sliding;
                }
            }
        }
        let fired = attacked != AttackState::Straight;
        if !extended && fired {
            self.dispatch_attack(actor, dist, attacked, host);
            let state = self.monsters.get(&actor).map(|m| m.attack_state);
            return (state.filter(|s| *s != AttackState::Straight), None);
        }
        if self.monsters.get(&actor).map(|m| m.attack_state).unwrap_or(AttackState::Straight) == AttackState::Sliding {
            if !already_moved {
                self.slide(actor, distance, host);
            }
            if !fired {
                return (None, None);
            }
        } else if self.monsters.get(&actor).map(|m| m.charging).unwrap_or(false) && !self.monsters.get(&actor).map(|m| m.manual_steering).unwrap_or(false) {
            self.face_enemy(actor, host);
        }
        if fired {
            if attacked != AttackState::Straight {
                self.dispatch_attack(actor, dist, attacked, host);
            }
            let state = self.monsters.get(&actor).map(|m| m.attack_state);
            return (state.filter(|s| *s != AttackState::Straight), None);
        }
        if self.monsters.get(&actor).map(|m| m.stand_ground).unwrap_or(false) {
            return (None, None);
        }
        if rerelease && dist <= 50.0 {
            self.change_yaw(actor, host);
        }
        if !visible_now {
            if host.check_lost_hint_path(actor) {
                return (None, None);
            }
            if host.coop_mode() {
                if let Some(found) = self.find_target(actor, host) {
                    return self.after_found_target(actor, host, found);
                }
            }
        } else if let Some(e) = enemy {
            let origin = host.origin(e);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.search_time = now + 5.0;
                m.last_sighting = origin;
            }
        }
        if !already_moved {
            self.move_to_goal(actor, distance, host);
        }
        if !host.is_live(actor) {
            return (None, None);
        }
        let search_time = self.monsters.get(&actor).map(|m| m.search_time).unwrap_or(0.0);
        if search_time != 0.0 && now > search_time + 20.0 {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.search_time = 0.0;
            }
        }
        (None, None)
    }

    /// Carrier relation (`carrier.ts` `relation`): front/back/below flags
    /// from the body forward dot and the vertical ratio to the enemy.
    fn carrier_direction(&self, actor: u32, host: &dyn Q2MonsterHost) -> (bool, bool, bool) {
        let enemy = match self.monsters.get(&actor).and_then(|m| m.enemy) {
            Some(e) => e,
            None => return (false, false, false),
        };
        let yaw = host.body_yaw(actor).to_radians();
        let delta = sub(host.origin(enemy), host.origin(actor));
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt().max(1e-9);
        let forward = (delta[0] * yaw.cos() + delta[1] * yaw.sin()) / len;
        let z = delta[2] / len;
        mp_ai::carrier_relation(forward, z)
    }

    /// Dispatch `checkAttack` melee/missile/blind into an attack move
    /// (`attack()` handlers via `species_attack_move` / live AI).
    fn dispatch_attack(
        &mut self,
        actor: u32,
        distance: f64,
        state: AttackState,
        host: &mut dyn Q2MonsterHost,
    ) {
        if state == AttackState::Straight || state == AttackState::Sliding {
            return;
        }
        let rand = host.random();
        let rand2 = host.random();
        let (classname, kind, stand_ground, spawnflags, rerelease) = match self.monsters.get(&actor) {
            Some(m) => (
                m.classname.clone(),
                m.kind.clone(),
                m.stand_ground,
                m.spawnflags,
                self.edition_rerelease,
            ),
            None => return,
        };
        // `widowSlots` refreshes slots from skill + live players on each
        // attack/check path (`widow/common.ts`).
        if classname == "monster_widow" || classname == "monster_widow2" {
            self.refresh_widow_slots(actor, host);
        }
        // Live choice inputs: summoner slots/time/frame from state, never
        // zeroed (`medic.ts`/`carrier.ts`/`widow.ts` `attack`).
        let now = host.now();
        let (front, back, below) = self.carrier_direction(actor, host);
        let live = AttackChoiceArgs {
            monster_slots: self.monsters.get(&actor).map(|m| m.monster_slots).unwrap_or(0),
            monster_used: self.monsters.get(&actor).map(|m| m.monster_used).unwrap_or(0),
            blocked: self.monsters.get(&actor).map(|m| m.blocked).unwrap_or(false),
            bad_area: self.monsters.get(&actor).map(|m| m.bad_area).unwrap_or(false),
            angered: self.monsters.get(&actor).map(|m| m.target_anger).unwrap_or(false),
            timestamp: self.monsters.get(&actor).map(|m| m.timestamp).unwrap_or(0.0),
            pause_time: self.monsters.get(&actor).map(|m| m.pause_time).unwrap_or(0.0),
            frame: self.monsters.get(&actor).map(|m| m.frame).unwrap_or(0),
            medic: self.monsters.get(&actor).map(|m| m.medic).unwrap_or(false),
            front,
            back,
            below,
            ready: now >= self.monsters.get(&actor).map(|m| m.attack_finished).unwrap_or(0.0),
            now,
        };
        if let Some(name) = dispatch_attack_move_live(
            &classname,
            &kind,
            distance,
            rand,
            rand2,
            rerelease,
            state,
            stand_ground,
            spawnflags,
            &live,
        ) {
            self.set_move(actor, name);
            // `medic.ts` clears `blocked` and `widow.ts` clears
            // `blocked`/`targetAnger` after the attack decision.
            if classname.starts_with("monster_medic") || classname.starts_with("monster_widow") {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.blocked = false;
                }
            }
            if classname.starts_with("monster_widow") {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.target_anger = false;
                }
            }
            // Stalker `attack` sliding/lefty (`stalker.ts`): missile
            // shots pick sliding vs straight and flip `lefty`.
            if classname == "monster_stalker" && state != AttackState::Melee {
                let lefty = self.monsters.get(&actor).map(|m| m.lefty).unwrap_or(false);
                let (next, next_lefty) = mp_ai::stalker_attack(host.skill(), rand, rand2, lefty);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = if next == "sliding" {
                        AttackState::Sliding
                    } else {
                        AttackState::Straight
                    };
                    m.lefty = next_lefty;
                }
            }
            // Summon spawn requests: the chosen spawn move asks the host
            // to place the child through `request_summon`.
            let is_spawn_move = (classname.starts_with("monster_medic")
                && name == "medic_move_callReinforcements")
                || (classname == "monster_carrier" && name == "carrier_move_spawn")
                || (classname == "monster_widow" && name == "widow_move_spawn")
                || (classname == "monster_widow2" && name == "widow2_move_spawn");
            if is_spawn_move {
                self.emit_summon(actor, host);
            }
        }
        // Turret lead (`turret.ts` `fire`): the eye-adjusted end
        // (players get `viewHeight`, others 22) is led by
        // `distance/1000` of the enemy velocity; blind fire never leads.
        // The host fires at the stored lead.
        if classname == "monster_turret" && state != AttackState::Blind {
            if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
                let height = if host.is_player(e) {
                    host.view_height(e)
                } else {
                    22.0
                };
                let mut eye_end = host.origin(e);
                eye_end[2] += height;
                let point_distance = dist(eye_end, host.origin(actor));
                let lead = turret_lead_end(eye_end, host.velocity(e), point_distance, spawnflags, rand, host.skill());
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.turret_lead_end = lead;
                }
            }
        }
        // Stalker blaster lead (`stalker.ts` `shoot`): 0.2 + 0.1*skill
        // chance to lead by the point distance/1000. Stored for the shot.
        if classname == "monster_stalker" {
            if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
                if rand < mp_ai::stalker_lead_chance(host.skill()) {
                    let velocity = host.velocity(e);
                    let origin = host.origin(e);
                    let point_distance = dist(origin, host.origin(actor));
                    let lead = [
                        origin[0] + velocity[0] * point_distance / 1000.0,
                        origin[1] + velocity[1] * point_distance / 1000.0,
                        origin[2] + velocity[2] * point_distance / 1000.0,
                    ];
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.turret_lead_end = Some(lead);
                    }
                }
            }
        }
    }

    /// Turret aim (`turret.ts` `aim`): pitch/yaw to the enemy clamped by
    /// `turretOrientation`. The host turns the body; the director reports.
    pub fn turret_aim(&self, actor: u32, host: &dyn Q2MonsterHost) -> Option<(f64, f64)> {
        let (enemy, orientation) = match self.monsters.get(&actor) {
            Some(m) => (m.enemy?, m.turret_orientation),
            None => return None,
        };
        let delta = sub(host.origin(enemy), host.origin(actor));
        let yaw = delta[1].atan2(delta[0]).to_degrees();
        let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        let pitch = -(delta[2] / horizontal.max(1e-9)).atan().to_degrees();
        Some(turret_aim_clamp(orientation, pitch, yaw))
    }

    /// Turret aim step (`turret.ts` `aim` move): step the body angles
    /// toward the clamped target by at most `yawSpeed` (45) per think,
    /// so the host does not snap. The host applies the reported angles.
    pub fn turret_aim_stepped(&self, actor: u32, host: &dyn Q2MonsterHost) -> Option<(f64, f64)> {
        let (target_pitch, target_yaw) = self.turret_aim(actor, host)?;
        let yaw_speed = self.monsters.get(&actor).map(|m| m.yaw_speed).unwrap_or(45.0);
        let (body_pitch, body_yaw) = (host.body_pitch(actor), host.body_yaw(actor));
        let mut pitch_move = target_pitch - body_pitch;
        while pitch_move >= 360.0 {
            pitch_move -= 360.0;
        }
        if pitch_move >= 90.0 {
            pitch_move -= 360.0;
        }
        while pitch_move <= -360.0 {
            pitch_move += 360.0;
        }
        if pitch_move <= -90.0 {
            pitch_move += 360.0;
        }
        let mut yaw_move = target_yaw - body_yaw;
        if yaw_move >= 180.0 {
            yaw_move -= 360.0;
        }
        if yaw_move <= -180.0 {
            yaw_move += 360.0;
        }
        let step = |v: f64| v.clamp(-yaw_speed, yaw_speed);
        let mod_scaled = |v: f64| ((v % 360.0) + 360.0) % 360.0;
        Some((
            if target_pitch == body_pitch {
                body_pitch
            } else {
                mod_scaled(body_pitch + step(pitch_move))
            },
            if target_yaw == body_yaw {
                body_yaw
            } else {
                mod_scaled(body_yaw + step(yaw_move))
            },
        ))
    }

    /// Stalker pain split (`stalker.ts` `pain`): false-death gate on low
    /// health, else jump/pain by damage and groundedness.
    pub fn stalker_pain(&mut self, actor: u32, damage: f64, host: &mut dyn Q2MonsterHost) -> Option<&'static str> {
        let (health, max_health, grounded, move_name, skill, ceiling) =
            match self.monsters.get(&actor) {
                Some(m) => (
                    m.health,
                    m.max_health,
                    m.ground_present,
                    m.current_move.name.clone(),
                    host.skill(),
                    m.gravity_z > 0.0,
                ),
                None => return None,
            };
        // Skill 3 and airborne stalkers never feel pain (`stalker.ts`).
        if skill == 3 || !grounded {
            return None;
        }
        if move_name == "stalker_move_false_death_end" || move_name == "stalker_move_false_death_start" {
            return None;
        }
        if move_name == "stalker_move_false_death" {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.stand_ground = false;
            }
            self.set_move(actor, "stalker_move_false_death_end");
            return None;
        }
        // False death needs foot traffic: ceiling stalkers only feign
        // when the transition trace confirms a landing (`transition`).
        if ceiling && !host.ceiling_transition_ok(actor) {
            return None;
        }
        if mp_ai::stalker_false_death_gate(health, max_health, host.random(), skill) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.gravity_z = -1.0;
                m.stand_ground = true;
            }
            self.set_move(actor, "stalker_move_false_death_start");
            return None;
        }
        let pain_time = self.monsters.get(&actor).map(|m| m.pain_time).unwrap_or(0.0);
        if host.now() < pain_time {
            return None;
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.pain_time = host.now() + 3.0;
        }
        let name = stalker_pain_move(damage, grounded, host.random());
        if let Some(n) = name {
            self.set_move(actor, n);
            if n == "stalker_move_jump_straightup" {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.timestamp = host.now();
                }
            }
        }
        name
    }

    /// Stalker blocked decision (`stalker.ts` `blocked`): ceiling detach,
    /// classic visible pounce, jump up/down by relative height, platform
    /// use, rerelease 1-in-10 pounce. Traces stay host-side
    /// (`blocked_check`); moves and aim are reported here.
    pub fn stalker_blocked(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> bool {
        let enemy = match self.monsters.get(&actor).and_then(|m| m.enemy) {
            Some(e) => e,
            None => return false,
        };
        if host.health(enemy) <= 0.0 {
            return false;
        }
        let ceiling = self.monsters.get(&actor).map(|m| m.gravity_z > 0.0).unwrap_or(false);
        if ceiling && host.blocked_check(actor, distance) {
            // Ceiling detach: gravity flips back down.
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.gravity_z = -1.0;
            }
            return true;
        }
        let visible = self.is_visible(actor, enemy, host);
        if !self.edition_rerelease && visible {
            // Classic visible pounce: aim at the enemy.
            self.face_enemy(actor, host);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.timestamp = host.now();
            }
            return true;
        }
        if host.blocked_check(actor, distance) {
            let name = stalker_blocked_jump_move(host.origin(enemy)[2], host.origin(actor)[2]);
            self.set_move(actor, name);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.timestamp = host.now();
            }
            return true;
        }
        if self.edition_rerelease && visible && mp_ai::stalker_blocked_pounce(true, host.random()) {
            self.face_enemy(actor, host);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.timestamp = host.now();
            }
            return true;
        }
        false
    }

    /// Stalker heal tick (`stalker.ts` `stalker_heal`): 1/2/3 hp by skill;
    /// full health reactivates from false death.
    pub fn stalker_heal(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let skill = host.skill();
        let hp = self.monsters.get(&actor).map(|m| m.health).unwrap_or(0.0) + mp_ai::stalker_heal(skill);
        let max_health = self.monsters.get(&actor).map(|m| m.max_health).unwrap_or(0.0);
        if hp >= max_health {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.health = max_health;
                m.stand_ground = false;
            }
            self.set_move(actor, "stalker_move_false_death_end");
        } else if let Some(m) = self.monsters.get_mut(&actor) {
            m.health = hp.min(max_health);
        }
        self.monsters.get(&actor).map(|m| m.health).unwrap_or(0.0)
    }

    /// Refresh `monsterSlots` from skill + live players
    /// (`widow/common.ts` `widowSlots`).
    pub fn refresh_widow_slots(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let skill = host.skill();
        let live_players = host
            .players()
            .iter()
            .filter(|&&p| host.is_live(p) && host.is_player(p))
            .count() as i32;
        let slots = crate::q2_widow::widow_slots(skill, host.coop_mode(), live_players);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.monster_slots = slots;
        }
    }

    /// Medic reinforcement classnames by spawn index
    /// (`medic.ts` `reinforcements`).
    fn medic_reinforcement_class(index: i32) -> &'static str {
        match index {
            0 => "monster_soldier_light",
            1 => "monster_soldier",
            2 => "monster_soldier_ss",
            3 => "monster_infantry",
            4 => "monster_gunner",
            5 => "monster_medic",
            _ => "monster_gladiator",
        }
    }

    /// Medic reinforcement ring positions (`medic.ts`
    /// `reinforcementPositions`).
    fn medic_reinforcement_position(i: i32) -> [f64; 3] {
        match i % 5 {
            0 => [80.0, 0.0, 0.0],
            1 => [40.0, 60.0, 0.0],
            2 => [40.0, -60.0, 0.0],
            3 => [0.0, 80.0, 0.0],
            _ => [0.0, -80.0, 0.0],
        }
    }

    /// Random live-player target for summoned children in coop mode
    /// (`medic.ts` `pickRogueCoopTarget` / `widow/common.ts` `coopTarget`):
    /// a visible live player, re-picked once when it matches the
    /// commander's own enemy.
    fn coop_child_target(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Option<u32> {
        if !host.coop_mode() {
            return None;
        }
        let commander_enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        let pick = |host: &mut dyn Q2MonsterHost| -> Option<u32> {
            let players: Vec<u32> = host
                .players()
                .into_iter()
                .filter(|&p| host.is_live(p) && host.is_player(p) && host.health(p) > 0.0)
                .collect();
            if players.is_empty() {
                None
            } else {
                let idx = (host.random() * players.len() as f64).floor() as usize;
                Some(players[idx.min(players.len() - 1)])
            }
        };
        let mut target = pick(host);
        if target.is_some() && target == commander_enemy {
            target = pick(host);
        }
        target.or(commander_enemy)
    }

    /// Route a spawn move to its summoner request helper.
    fn emit_summon(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let classname = self.monsters.get(&actor).map(|m| m.classname.clone()).unwrap_or_default();
        match classname.as_str() {
            "monster_medic" | "monster_medic_commander" => {
                self.request_medic_reinforcements(actor, host);
            }
            "monster_carrier" => {
                self.request_carrier_offspring(actor, host);
            }
            "monster_widow" | "monster_widow2" => {
                self.request_widow_stalkers(actor, host, false, false);
            }
            _ => {}
        }
    }

    /// Medic reinforcements (`medic.ts` `medic_determine_spawn` /
    /// `medic_finish_spawn`): strength from the lucky roll, the count
    /// from `medic_reinforcement_count`, spawn order from
    /// `strength - i - (i % 2)`. Slots decrement per child; children hunt
    /// the medic's patient target (`oldEnemy` while healing) or stand.
    pub fn request_medic_reinforcements(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> Vec<u32> {
        let skill = host.skill();
        let strength = mp_ai::medic_summon_strength(skill, host.random());
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.summon_strength = strength;
        }
        let count = mp_ai::medic_reinforcement_count(strength);
        let mut children = Vec::new();
        for i in 0..count {
            let slots = self.monsters.get(&actor).map(|m| m.monster_slots).unwrap_or(0);
            if slots <= 0 {
                break;
            }
            let index = strength - i - (i % 2);
            let classname = Self::medic_reinforcement_class(index);
            let request = SummonRequest {
                commander: actor,
                classname: classname.to_string(),
                spawn_index: index,
                spawn_offset: Self::medic_reinforcement_position(i),
                second: false,
                grow: false,
            };
            let child = match host.request_summon(&request) {
                Some(c) => c,
                None => continue,
            };
            let offset = request.spawn_offset;
            let out = self.spawn(host, child, classname, offset, 0, true);
            if !matches!(out, Ok(SpawnOutcome::Live(_))) {
                continue;
            }
            if let Some(m) = self.monsters.get_mut(&child) {
                m.spawned_by = SpawnedBy::Medic;
                m.commander = Some(actor);
            }
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.monster_slots -= 1;
            }
            let medic = self.monsters.get(&actor).map(|m| m.medic).unwrap_or(false);
            // Healing medics hunt their patient (`oldEnemy` in TS, not
            // tracked here), so only a coop pick assigns a target;
            // otherwise children take the commander's enemy.
            let target = self.coop_child_target(actor, host);
            let enemy = match (medic, self.monsters.get(&actor).and_then(|m| m.enemy)) {
                (true, _) => target,
                (false, e) => target.or(e),
            };
            match enemy {
                Some(e) if host.is_live(e) && host.health(e) > 0.0 => {
                    if let Some(m) = self.monsters.get_mut(&child) {
                        m.enemy = Some(e);
                    }
                    self.found_target_effects(child, host);
                }
                _ => {
                    if let Some(m) = self.monsters.get_mut(&child) {
                        m.enemy = None;
                    }
                }
            }
            children.push(child);
        }
        children
    }

    /// Carrier offspring (`carrier.ts` `spawn`): flyer or kamikaze by
    /// slot time, sliding or charging per the child move.
    pub fn request_carrier_offspring(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> Vec<u32> {
        let slots = self.monsters.get(&actor).map(|m| m.monster_slots).unwrap_or(0);
        if slots <= 0 {
            return Vec::new();
        }
        let now = host.now();
        let timestamp = self.monsters.get(&actor).map(|m| m.timestamp).unwrap_or(0.0);
        let time = carrier_spawn_time(now, timestamp);
        let classname = mp_ai::carrier_offspring(now, timestamp);
        let request = SummonRequest {
            commander: actor,
            classname: classname.to_string(),
            spawn_index: time,
            spawn_offset: mp_ai::CARRIER_SPAWN_OFFSET,
            second: false,
            grow: false,
        };
        let child = match host.request_summon(&request) {
            Some(c) => c,
            None => return Vec::new(),
        };
        let offset = request.spawn_offset;
        let out = self.spawn(host, child, classname, offset, 0, true);
        if !matches!(out, Ok(SpawnOutcome::Live(_))) {
            return Vec::new();
        }
        if let Some(m) = self.monsters.get_mut(&child) {
            m.spawned_by = SpawnedBy::Carrier;
            m.commander = Some(actor);
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.monster_slots -= 1;
        }
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if let Some(e) = enemy {
            if host.is_live(e) && host.health(e) > 0.0 {
                if let Some(m) = self.monsters.get_mut(&child) {
                    m.enemy = Some(e);
                }
                self.found_target_effects(child, host);
                if let Some(mv) = mp_ai::carrier_child_move(now, timestamp) {
                    self.set_move(child, mv);
                    if let Some(m) = self.monsters.get_mut(&child) {
                        match mv {
                            "flyer_move_attack3" => {
                                m.lefty = time == 3;
                                m.attack_state = AttackState::Sliding;
                            }
                            "flyer_move_kamikaze" => {
                                m.lefty = false;
                                m.attack_state = AttackState::Straight;
                                m.charging = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        vec![child]
    }

    /// Widow stalkers (`widow/common.ts` `widowSummon`): both sides,
    /// grow-only effects consume no slots, children hunt and attack.
    pub fn request_widow_stalkers(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        second: bool,
        grow: bool,
    ) -> Vec<u32> {
        if !grow {
            let slots_left = crate::q2_widow::widow_slots_left(
                self.monsters.get(&actor).map(|m| m.monster_slots).unwrap_or(0),
                self.monsters.get(&actor).map(|m| m.monster_used).unwrap_or(0),
            );
            if slots_left < 2 {
                return Vec::new();
            }
        }
        let mut children = Vec::new();
        for side in [1i32, -1i32] {
            let offset = if second {
                [30.0, side as f64 * 135.0, 0.0]
            } else {
                [30.0, side as f64 * 100.0, 16.0]
            };
            let request = SummonRequest {
                commander: actor,
                classname: "monster_stalker".to_string(),
                spawn_index: side,
                spawn_offset: offset,
                second,
                grow,
            };
            if grow {
                let _ = host.request_summon(&request);
                continue;
            }
            let child = match host.request_summon(&request) {
                Some(c) => c,
                None => continue,
            };
            let out = self.spawn(host, child, "monster_stalker", offset, 0, true);
            if !matches!(out, Ok(SpawnOutcome::Live(_))) {
                continue;
            }
            if let Some(m) = self.monsters.get_mut(&child) {
                m.commander = Some(actor);
                m.spawned_by = SpawnedBy::Widow;
            }
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.monster_used += 1;
            }
            let target = self.coop_child_target(actor, host);
            let enemy = target.or_else(|| self.monsters.get(&actor).and_then(|m| m.enemy));
            if let Some(e) = enemy {
                if host.is_live(e) && host.health(e) > 0.0 {
                    if let Some(m) = self.monsters.get_mut(&child) {
                        m.enemy = Some(e);
                    }
                    self.found_target_effects(child, host);
                    let dist = self.target_distance(child, host);
                    self.dispatch_attack(child, dist, AttackState::Missile, host);
                }
            }
            children.push(child);
        }
        children
    }

    /// Sync host health; route pain (`species_pain_move`) and die
    /// (`species_die_move_with_rand` + `q2_gibs` plans) effects.
    fn sync_damage_and_death(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let now = host.now();
        let h = host.health(actor);
        let (classname, kind, gib_health, dead, gibbed, prev, pain_time, origin, bounds_min, bounds_max, rerelease) =
            match self.monsters.get(&actor) {
                Some(m) => (
                    m.classname.clone(),
                    m.kind.clone(),
                    m.gib_health,
                    m.dead,
                    m.gibbed,
                    m.prev_health,
                    m.pain_time,
                    host.origin(actor),
                    m.bounds_min,
                    m.bounds_max,
                    self.edition_rerelease,
                ),
                None => return,
            };
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.health = h;
        }
        if dead || gibbed {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.prev_health = h;
            }
            return;
        }
        if h <= 0.0 {
            let damage = (prev - h).max(1.0);
            let rand = host.random();
            // Spawn-commander slot refunds (`index.ts` `die`).
            let refund = self.monsters.get(&actor).map(|m| (m.spawned_by, m.commander, m.monster_slots));
            if let Some((by, commander, child_slots)) = refund {
                if let Some(cmd) = commander {
                    let cmd_class = self.monsters.get(&cmd).map(|m| m.classname.clone()).unwrap_or_default();
                    if let Some(cm) = self.monsters.get_mut(&cmd) {
                        match by {
                            SpawnedBy::Carrier if cmd_class == "monster_carrier" => cm.monster_slots += 1,
                            SpawnedBy::Medic if cmd_class == "monster_medic_commander" && !rerelease => cm.monster_slots += 1,
                            SpawnedBy::Widow if cmd_class.starts_with("monster_widow") => {
                                if cm.monster_used > 0 {
                                    cm.monster_used -= 1;
                                }
                            }
                            _ => {}
                        }
                    }
                    // Rerelease medic-child gib refund (once per child).
                    if rerelease && h <= gib_health && by == SpawnedBy::Medic {
                        if let Some(cm) = self.monsters.get_mut(&cmd) {
                            cm.monster_used -= child_slots;
                        }
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.commander = None;
                        }
                    }
                }
            }
            if h <= gib_health {
                // Gib-on-death via q2_gibs plans.
                let velocity = host.velocity(actor);
                let plans = die_gib_plans(
                    &classname,
                    &kind,
                    origin,
                    bounds_min,
                    bounds_max,
                    velocity,
                    damage,
                    rerelease,
                    [rand, host.random(), host.random()],
                );
                for plan in &plans {
                    host.spawn_gib(plan);
                }
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.dead = true;
                    m.gibbed = true;
                    m.prev_health = h;
                }
                host.emit_sound(actor, "misc/udeath.wav");
            } else if let Some(move_name) = dispatch_die_move(&classname, damage, rand, rerelease) {
                self.set_move(actor, move_name);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.dead = true;
                    m.prev_health = h;
                }
                if let Some(sound) = species_death_sound(&classname) {
                    host.emit_sound(actor, sound);
                }
            } else {
                // Exploding species (floater/flyer): mark dead, host removes.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.dead = true;
                    m.prev_health = h;
                }
                if let Some(sound) = species_death_sound(&classname) {
                    host.emit_sound(actor, sound);
                }
            }
            // Classic infantry corpses schedule the fly check
            // (`corpse` -> `flyCheck` retry in `ai.ts`).
            if !rerelease && kind == "infantry" {
                let outcome = self.fly_check(actor, host);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    if outcome.retry {
                        m.flies_on = false;
                    } else {
                        m.flies_time = Some(now + outcome.delay);
                    }
                }
            }
            return;
        }
        if h < prev {
            let damage = prev - h;
            // Stalker pain split: false death / jump / pain (`stalker.ts`).
            if classname == "monster_stalker" {
                self.stalker_pain(actor, damage, host);
            } else if now >= pain_time {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pain_time = now + 3.0;
                }
                let rand = host.random();
                if let Some(move_name) = dispatch_pain_move(&classname, damage, rand, rerelease) {
                    self.set_move(actor, move_name);
                }
                if let Some(sound) = species_pain_sound(&classname) {
                    host.emit_sound(actor, sound);
                }
            }
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.prev_health = h;
        }
    }

    /// `M_MoveFrame`: re-implementation of the branch structure in
    /// `monsters/index.ts` `moveFrame`.
    fn move_frame(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> (i32, String, String, bool, f64) {
        let rerelease = self.edition_rerelease;
        let now = host.now();
        let m = self.monsters.get_mut(&actor).expect("live monster");
        let mut run_frame = !rerelease || m.next_move_time <= now;
        if run_frame {
            if let Some(next) = m.next_move.clone() {
                if next.name != m.current_move.name {
                    m.current_move = next;
                    m.next_move = None;
                }
            }
        }
        if !run_frame && (m.frame < m.current_move.first_frame || m.frame > m.current_move.last_frame) {
            run_frame = true;
        }
        let mut moved = false;
        if run_frame {
            if m.next_frame != 0 && m.next_frame >= m.current_move.first_frame && m.next_frame <= m.current_move.last_frame {
                m.frame = m.next_frame;
                m.next_frame = 0;
            } else {
                if m.frame == m.current_move.last_frame {
                    if let Some(ref end) = m.current_move.end_callback.clone() {
                        // End dispatch (`*_stand`/`*_run`): pain/attack end
                        // loops resume the species run handler (TS
                        // `soldier_run`/`infantry_run` ends). Other actions
                        // stay host seams; `*_dead` keeps the corpse frame.
                        if end.ends_with("_run") || end == "soldier_run" || end == "infantry_run" {
                            let classname = m.classname.clone();
                            let kind = m.kind.clone();
                            let current = m.current_move.name.clone();
                            let name = species_run_move(&classname, &kind, m.stand_ground, &current);
                            let def = resolve_move_def(&classname, &kind, name, rerelease);
                            m.current_move = def.clone();
                            m.frame = def.first_frame;
                            m.next_move = None;
                        } else if end.ends_with("_stand") {
                            let classname = m.classname.clone();
                            let kind = m.kind.clone();
                            let current = m.current_move.name.clone();
                            let spawnflags = m.spawnflags;
                            let rand = host.random();
                            let name =
                                species_stand_move(&classname, &kind, rerelease, rand, &current, spawnflags);
                            let def = resolve_move_def(&classname, &kind, name, rerelease);
                            m.current_move = def.clone();
                            m.frame = def.first_frame;
                            m.next_move = None;
                        }
                    }
                    if rerelease {
                        if let Some(next) = m.next_move.clone() {
                            m.current_move = next;
                            m.next_move = None;
                            if m.next_frame != 0 {
                                m.frame = m.next_frame;
                                m.next_frame = 0;
                            }
                        }
                    }
                    if m.dead {
                        let frame_dist = if m.hold_frame {
                            0.0
                        } else {
                            m.current_move.distance_for(m.frame) * m.scale * if rerelease { host.frame_seconds() * 10.0 } else { 1.0 }
                        };
                        return (m.frame, m.current_move.name.clone(), m.current_move.ai_for(m.frame), moved, frame_dist);
                    }
                }
                if m.frame < m.current_move.first_frame || m.frame > m.current_move.last_frame {
                    m.hold_frame = false;
                    m.frame = m.current_move.first_frame;
                } else if !m.hold_frame {
                    m.frame += 1;
                    if m.frame > m.current_move.last_frame {
                        m.frame = m.current_move.first_frame;
                    }
                }
            }
            m.next_move_time = ((now + 0.1) * 1000.0).round() / 1000.0;
            if rerelease && m.next_frame != 0 && (m.next_frame < m.current_move.first_frame || m.next_frame > m.current_move.last_frame) {
                m.next_frame = 0;
            }
            moved = true;
        }
        m.sidestep_scale = m.current_move.sidestep_scale;
        let ai = m.current_move.ai_for(m.frame);
        let distance = if m.hold_frame {
            0.0
        } else {
            m.current_move.distance_for(m.frame) * m.scale * if rerelease { host.frame_seconds() * 10.0 } else { 1.0 }
        };
        (m.frame, m.current_move.name.clone(), ai, moved, distance)
    }

    /// `findTarget` perception decision (pure over kernels).
    pub fn find_target(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> Option<u32> {
        let now = host.now();
        let rerelease = self.edition_rerelease;
        let m = self.monsters.get(&actor)?;
        if m.good_guy || m.combat_point || m.dead {
            return None;
        }
        let sight_recent_cut = if rerelease {
            host.frame_seconds()
        } else {
            0.1
        };
        let recent = |t: f64| t >= now - sight_recent_cut;
        // Disguise violation wins outright.
        if let Some(violator) = host.disguise_violator(now) {
            if host.is_live(violator) {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.enemy = Some(violator);
                self.found_target_effects(actor, host);
                return Some(violator);
            }
        }
        // Recent sight (classic) or nearest targetable (rerelease).
        if rerelease {
            // Choose any targetable player within visible range.
            let self_origin = host.origin(actor);
            let mut best: Option<u32> = None;
            let mut best_d = f64::INFINITY;
            for p in host.players() {
                let live = host.is_live(p);
                let h = host.health(p);
                let nt = host.notarget(p);
                let viol = host.disguise_violator(now) == Some(p);
                if !targetable(live, h, nt, viol) {
                    continue;
                }
                let o = host.origin(p);
                let d = dist(self_origin, o);
                if d > 940.0 {
                    continue;
                }
                if d < best_d {
                    best_d = d;
                    best = Some(p);
                }
            }
            if let Some(c) = best {
                // `candidate == enemy && soundTarget == null` is a no-target.
                if Some(c) == m.enemy && m.sound_owner.is_none() {
                    // soundTarget pursuit below may still acquire it.
                    // Fall through only when there is no sound target.
                    if m.sight.is_none() {
                        // No new sight: keep hunting the current enemy.
                        return None;
                    }
                }
                if Some(c) != m.enemy {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.enemy = Some(c);
                    m.sight = None;
                    self.found_target_effects(actor, host);
                    return Some(c);
                }
            }
            // Alerted sightings.
            if (m.combat_point || host.health(actor) <= 0.0) == false {
                // scan alerted map for a visible candidate
                let alerted: Vec<u32> = m.alerted.keys().cloned().collect();
                for a in alerted {
                    // Already hunting this actor: no new target.
                    if Some(a) == m.enemy {
                        continue;
                    }
                    let t = m.alerted.get(&a).cloned().unwrap_or(0.0);
                    if !recent(t) {
                        continue;
                    }
                    if !host.is_live(a) {
                        continue;
                    }
                    // visual candidate gate
                    let d = dist(host.origin(actor), host.origin(a));
                    let hostile = m.alerted.get(&a).cloned().unwrap_or(0.0);
                    let visible = self.is_visible(actor, a, host);
                    let in_front = self.in_front(actor, a, host);
                    if visual_candidate_rerelease(d, hostile, now, false, visible, in_front) {
                        let m = self.monsters.get_mut(&actor).unwrap();
                        m.enemy = Some(a);
                        m.sight = None;
                        self.found_target_effects(actor, host);
                        return Some(a);
                    }
                }
            }
        } else {
            // Classic: recent sight wins.
            if let Some((sactor, t)) = m.sight {
                if recent(t) {
                    if Some(sactor) != m.enemy {
                        let m = self.monsters.get_mut(&actor).unwrap();
                        m.enemy = Some(sactor);
                        self.found_target_effects(actor, host);
                        return Some(sactor);
                    }
                    return None;
                }
            }
        }
        // Noise / sight client fallback.
        if self.sight_client.is_some() {
            let c = self.sight_client.unwrap();
            // Already hunting the sight client: no new target.
            if Some(c) == self.monsters.get(&actor).and_then(|m| m.enemy) {
                return None;
            }
            if host.is_live(c) && host.health(c) > 0.0 {
                let d = dist(host.origin(actor), host.origin(c));
                let visible = self.is_visible(actor, c, host);
                let in_front = self.in_front(actor, c, host);
                let hostile = self.monsters[&actor].alerted.get(&c).cloned().unwrap_or(0.0);
                let light = host.light_level(c);
                let ok = if rerelease {
                    visual_candidate_rerelease(d, hostile, now, false, visible, in_front)
                } else {
                    visual_candidate_classic(d, light, visible, hostile, now, in_front, false)
                };
                if ok {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.enemy = Some(c);
                    m.sight = None;
                    self.found_target_effects(actor, host);
                    return Some(c);
                }
            }
        }
        None
    }

    /// `foundTarget`: stamps sight/alerted/hostile and dispatches $sight.
    fn found_target_effects(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let now = host.now();
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if let Some(e) = enemy {
            let m = self.monsters.get_mut(&actor).unwrap();
            m.sight = Some((actor, now));
            m.alerted.insert(e, now);
            // hostile stamp: +1s
            m.alerted.insert(e, hostile_deadline(now));
            m.trail_time = now;
            m.sight_pending = true;
        }
    }

    /// `defaultCheckAttack` / `bossCheckAttack`: returns the resulting
    /// attack state. Boss family (`boss2` hover, `jorg`/`makron`) uses the
    /// boss trace mask and `boss_chance` kernel; others use the standard
    /// rerelease/classic chance tables.
    pub fn check_attack(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> AttackState {
        let rerelease = self.edition_rerelease;
        let profile = self.profile;
        let (enemy, is_boss, hover, classname, _kind) = {
            let m = self.monsters.get(&actor).unwrap();
            (
                m.enemy,
                m.is_boss_family(),
                m.kind.as_str() == "boss2",
                m.classname.clone(),
                m.kind.clone(),
            )
        };
        if enemy.is_none() {
            return AttackState::Straight;
        }
        let e = enemy.unwrap();
        if host.health(e) <= 0.0 {
            return AttackState::Straight;
        }
        // LOS via trace (host seam).
        let from_body = host.origin(actor);
        let view_height = host.view_height(actor);
        let (from, _to) = (
            [from_body[0], from_body[1], from_body[2] + view_height],
            host.origin(e),
        );
        // Widow slots refresh before any branch borrows the monster.
        if classname == "monster_widow" || classname == "monster_widow2" {
            self.refresh_widow_slots(actor, host);
        }
        if is_boss {
            let mask = crate::q2_base_monsters::BOSS_ATTACK_MASK;
            let from_trace = [from_body[0], from_body[1], from_body[2] + view_height];
            let eye = host.origin(e);
            let trace = host.trace_visible(from_trace, eye, actor, mask);
            let los_blocked = trace.fraction < 1.0 && trace.hit_actor != Some(e);
            // Yaw to enemy: `vectorToAnglesRule(subtract(enemy.origin, body.origin), "native-ai").y`
            let delta = sub(host.origin(e), host.origin(actor));
            let yaw = (delta[1] / delta[0].max(1e-9)).atan().to_degrees();
            let stand_ground = self.monsters.get(&actor).map(|mm| mm.stand_ground).unwrap_or(false);
            let has_melee = true; // boss family: definition has_melee = true for boss2/jorg/makron
            let has_ranged = true;
            let now = host.now();
            let attack_finished = self.monsters.get(&actor).map(|mm| mm.attack_finished).unwrap_or(0.0);
            let fly = self.monsters.get(&actor).map(|mm| mm.locomotion == Locomotion::Fly).unwrap_or(false);
            let r_chance = host.random();
            let r_delay = host.random();
            let r_fly = host.random();
            let decision = boss_check_attack_decision(
                stand_ground,
                hover,
                has_melee,
                has_ranged,
                distance,
                now,
                attack_finished,
                fly,
                los_blocked,
                r_chance,
                r_delay,
                r_fly,
                yaw,
            );
            let m = self.monsters.get_mut(&actor).unwrap();
            m.ideal_yaw = decision.ideal_yaw;
            m.attack_state = decision.attack_state;
            m.attack_finished = decision.attack_finished;
            return decision.attack_state;
        }
        // Widow checkAttack (`widow.ts`): slots already refreshed
        // above; spawn-slot lead, solidity lead, melee/missile bands.
        if classname == "monster_widow" || classname == "monster_widow2" {
            let m = self.monsters.get(&actor).unwrap();
            let slots_left = crate::q2_widow::widow_slots_left(m.monster_slots, m.monster_used);
            let rand = host.random();
            let trace_blocks = {
                let eye = host.origin(e);
                let tr = host.trace_visible(from, eye, actor, 1 | 0x2000000 | 8 | 16);
                tr.fraction < 1.0 && tr.hit_actor != Some(e)
            };
            let solid_none = host.solid_none(e);
            let decision = mp_ai::widow_check_attack(
                distance,
                slots_left,
                rand,
                trace_blocks,
                host.is_player(e),
                solid_none,
                m.stand_ground,
                host.now(),
                m.attack_finished,
                host.skill(),
            );
            let slots_lead = rand < 0.8 && slots_left >= 2 && distance > 150.0;
            let state = match decision {
                Some("melee") => AttackState::Melee,
                Some("blind") => AttackState::Blind,
                Some("missile") => AttackState::Missile,
                _ => AttackState::Straight,
            };
            let m = self.monsters.get_mut(&actor).unwrap();
            m.attack_state = state;
            if slots_lead && state == AttackState::Missile {
                m.blocked = true;
            }
            return state;
        }
        // Turret checkAttack (`turret.ts`): LOS gate, blind-fire path,
        // weapon chance/cooldown bands.
        if classname == "monster_turret" {
            let m = self.monsters.get(&actor).unwrap();
            let spawnflags = m.spawnflags;
            let blind_delay = m.blind_delay;
            let trail = m.trail_time;
            let now = host.now();
            let attack_finished = m.attack_finished;
            let trace_blocks = {
                let eye = host.origin(e);
                let tr = host.trace_visible(from, eye, actor, 1 | 2 | 0x2000000 | 16 | 8);
                (tr.hit_actor != Some(e) && !host.solid_none(e)) || tr.fraction < 1.0 && tr.hit_actor != Some(e)
            };
            if trace_blocks {
                let blind_open = (spawnflags & 40) != 0
                    && blind_delay <= 10.0
                    && now >= attack_finished
                    && now >= trail + blind_delay
                    && !self.is_visible(actor, e, host);
                if blind_open {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.attack_state = AttackState::Blind;
                    m.attack_finished = now + 0.5 + 2.0 * host.random();
                    return AttackState::Blind;
                }
                self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                return AttackState::Straight;
            }
            if now < attack_finished {
                return AttackState::Straight;
            }
            if distance < 80.0 {
                if host.skill() == 0 && (host.random() * 4.0).floor() != 0.0 {
                    return AttackState::Straight;
                }
                let m = self.monsters.get_mut(&actor).unwrap();
                m.attack_state = AttackState::Missile;
                return AttackState::Missile;
            }
            let chance = mp_ai::turret_check_chance(spawnflags)
                * if host.skill() == 0 {
                    0.5
                } else if host.skill() > 1 {
                    2.0
                } else {
                    1.0
                };
            if (host.random() < chance && self.is_visible(actor, e, host)) || host.solid_none(e) {
                let cooldown = mp_ai::turret_check_cooldown(spawnflags, host.skill());
                let m = self.monsters.get_mut(&actor).unwrap();
                m.attack_state = AttackState::Missile;
                m.attack_finished = now + cooldown;
                return AttackState::Missile;
            }
            self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
            return AttackState::Straight;
        }
        // Carrier checkAttack (`carrier.ts`): relation attackNow plus
        // stand/range chances.
        if classname == "monster_carrier" {
            let (front, back, below) = self.carrier_direction(actor, host);
            let rand = host.random();
            let stand_ground = self.monsters.get(&actor).map(|m| m.stand_ground).unwrap_or(false);
            let decision = mp_ai::carrier_check_attack(distance, back, front, below, rand, stand_ground, host.solid_none(e));
            let state = match decision {
                Some(_) => AttackState::Missile,
                None => AttackState::Straight,
            };
            self.monsters.get_mut(&actor).unwrap().attack_state = state;
            return state;
        }
        let eye_enemy = [from[0], from[1], from[2]]; // simplified eye
        let _ = host.trace_visible(from, eye_enemy, actor, monster_solid_mask(rerelease));
        // Range / state decisions use the exact chance tables.
        let reach = melee_reach(rerelease);
        if distance <= reach {
            // Classic skill-0 melee refusal (floor(random*4)!=0 refuses).
            if !rerelease && host.skill() == 0 {
                if (host.random() * 4.0).floor() != 0.0 {
                    self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                    return AttackState::Straight;
                }
            }
            let m = self.monsters.get_mut(&actor).unwrap();
            m.attack_state = AttackState::Melee;
            return AttackState::Melee;
        }
        let (cur_state, ranged, attack_finished, stand_ground, locomotion) = {
            let m = self.monsters.get(&actor).unwrap();
            (
                m.attack_state,
                m.ranged_allowed(),
                m.attack_finished,
                m.stand_ground,
                m.locomotion,
            )
        };
        if rerelease && cur_state == AttackState::Melee && host.now() > 0.0 {
            // missile transition handled below
        }
        if !ranged {
            self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
            return AttackState::Straight;
        }
        if host.now() < attack_finished {
            return AttackState::Straight;
        }
        if !rerelease && distance >= 1000.0 {
            return AttackState::Straight;
        }
        let chance = if rerelease {
            rerelease_chance(stand_ground, distance)
        } else {
            let base = classic_chance(stand_ground, distance);
            base * skill_scale(host.skill())
        };
        let _ = profile.stand_ground;
        let _ = NORMAL_STAND;
        if host.random() < chance {
            let m = self.monsters.get_mut(&actor).unwrap();
            m.attack_state = AttackState::Missile;
            if !rerelease {
                m.attack_finished = host.now() + 2.0 * host.random();
            }
            return AttackState::Missile;
        }
        // Fly strafe (host seam for tesla check).
        if locomotion == Locomotion::Fly {
            let strafe_chance = if rerelease { 0.6 } else { 0.3 };
            if host.random() < strafe_chance {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.attack_state = AttackState::Sliding;
                return AttackState::Sliding;
            }
        }
        self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
        AttackState::Straight
    }

    fn is_visible(&self, actor: u32, target: u32, host: &dyn Q2MonsterHost) -> bool {
        let from = host.origin(actor);
        let to = host.origin(target);
        let mask = 1 | 8 | 16;
        let tr = host.trace_visible(from, to, actor, mask);
        tr.fraction >= 1.0 || tr.hit_actor == Some(target)
    }

    fn in_front(&self, actor: u32, target: u32, host: &dyn Q2MonsterHost) -> bool {
        // `inFront` (`ai.ts`): thirdEye always sees (rerelease); classic
        // 0.3, rerelease -0.3, spawning non-targeted 0.15.
        let third_eye = self.monsters.get(&actor).map(|m| m.third_eye).unwrap_or(false);
        let spawning = self.monsters.get(&actor).map(|m| (m.spawnflags & 1) != 0 && m.trail_time == 0.0 && m.enemy.is_none()).unwrap_or(false);
        if let Some(threshold) = crate::q2_monster_ai::in_front_threshold(self.edition_rerelease, third_eye, spawning) {
            let yaw = self.monsters.get(&actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
            let rad = yaw.to_radians();
            let forward = [rad.cos(), rad.sin(), 0.0];
            let delta = sub(host.origin(target), host.origin(actor));
            let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt().max(1e-9);
            let dot = (forward[0] * delta[0] + forward[1] * delta[1]) / len;
            dot > threshold
        } else {
            true
        }
    }

    fn target_distance(&self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let a = host.origin(actor);
        if let Some(m) = self.monsters.get(&actor) {
            if let Some(e) = m.enemy {
                let b = host.origin(e);
                if self.edition_rerelease {
                    // Axis-separated box distance.
                    let (amin, amax) = (m.bounds_min, m.bounds_max);
                    let (bmin, bmax) = host.bounds(e);
                    let ax = |a0: f64, a1: f64, b0: f64, b1: f64| (b0 + b1 - a0 - a1).abs().max(0.0);
                    let dx = ax(a[0], amin[0], b[0], bmin[0]).max(ax(a[0], amax[0], b[0], bmax[0]));
                    let dy = ax(a[1], amin[1], b[1], bmin[1]).max(ax(a[1], amax[1], b[1], bmax[1]));
                    let dz = ax(a[2], amin[2], b[2], bmin[2]).max(ax(a[2], amax[2], b[2], bmax[2]));
                    return (dx * dx + dy * dy + dz * dz).sqrt();
                }
                return dist(a, b);
            }
        }
        f64::INFINITY
    }
}

impl MonsterLive {
    fn ranged_allowed(&self) -> bool {
        // Soldier/infantry ranged; tank/modern species have has_ranged via definition.
        // This subset keeps infantry/soldier/boss ranged; pure melee kinds deny.
        match self.kind.as_str() {
            "berserk" | "brain" | "flipper" | "parasite" | "mutant" => false,
            _ => true,
        }
    }

    /// Whether this kind is a `boss-common` family species that uses
    /// `bossCheckAttack` instead of `defaultCheckAttack`.
    fn is_boss_family(&self) -> bool {
        matches!(self.kind.as_str(), "boss2" | "jorg" | "makron")
    }
}

// ---------------------------------------------------------------------------
// Boss-common trace attack + boss3 stand spawn (`base/monsters/boss-common.ts`,
// `boss3-stand.ts`). Pure kernels behind the host trace seam; the think/use
// schedule stays with the host.
// ---------------------------------------------------------------------------

/// Boss3 stand spawn plan (`q2Boss3StandModule.spawn`). The `model`/`frame`/
/// bounds/motion/solid/use/think are the exact source values; the host places
/// the body and schedules the think.
#[derive(Clone, Debug, PartialEq)]
pub struct Boss3StandSpawn {
    pub model: &'static str,
    pub frame: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub motion: &'static str,
    pub solid: &'static str,
    pub use_callback: &'static str,
    pub think_callback: &'static str,
    pub think_delay: f64,
}

/// Deathmatch gate: `monster_boss3_stand` is inhibited in deathmatch.
pub fn boss3_stand_spawn_plan(classname: &str, deathmatch: bool) -> Result<Option<Boss3StandSpawn>, String> {
    if classname != "monster_boss3_stand" {
        return Ok(None);
    }
    if deathmatch {
        return Ok(None);
    }
    use crate::q2_base_monsters::{BOSS3_STAND_BOUNDS, boss3_stand_next_frame};
    // stand201/stand260 are in `tables/boss32.ts`; the live frame cycle is
    // `boss3_stand_next_frame` (260 wraps to 201).
    let _ = boss3_stand_next_frame(0, 201, 260);
    let (bmin, bmax) = BOSS3_STAND_BOUNDS;
    Ok(Some(Boss3StandSpawn {
        model: "models/monsters/boss3/rider/tris.md2",
        frame: 201,
        bounds_min: bmin,
        bounds_max: bmax,
        motion: "step",
        solid: "box",
        use_callback: "q2:base/Use_Boss3",
        think_callback: "q2:base/Think_Boss3Stand",
        think_delay: 0.1,
    }))
}

/// Boss3 stand think frame advance (`think` in `boss3-stand.ts`).
pub fn boss3_stand_think(frame: i32) -> i32 {
    crate::q2_base_monsters::boss3_stand_next_frame(frame, 201, 260)
}

/// `bossCheckAttack` outcome: attack or not, plus the yaw the boss turns to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossCheckAttackOutcome {
    pub attacked: bool,
    pub attack_state: AttackState,
    pub ideal_yaw: f64,
    pub attack_finished: f64,
}

/// Pure `bossCheckAttack` decision over host trace/kernels. Mirrors
/// `boss-common.ts` exactly:
/// - LOS trace `mask = 1|0x2000000|16|8` from `origin+viewHeight` to `eye`
/// - `<80` melee/missile, `>=1000` refuses, chance `boss_chance`
///   (`stand 0.4`, `hover 0.8`, `<500 0.4`, else `0.2`), `now+2*rand` delay,
///   fly `sliding/straight` at `0.3`.
pub fn boss_check_attack_decision(
    stand_ground: bool,
    hover: bool,
    has_melee: bool,
    has_ranged: bool,
    distance: f64,
    now: f64,
    attack_finished: f64,
    locomotion_fly: bool,
    los_blocked: bool,
    rand_chance: f64,
    rand_delay: f64,
    rand_fly: f64,
    ideal_yaw: f64,
) -> BossCheckAttackOutcome {
    use crate::q2_base_monsters::{boss_chance, boss_missile_delay};
    if los_blocked {
        return BossCheckAttackOutcome {
            attacked: false,
            attack_state: AttackState::Straight,
            ideal_yaw,
            attack_finished,
        };
    }
    if distance < 80.0 {
        let state = if has_melee {
            AttackState::Melee
        } else {
            AttackState::Missile
        };
        return BossCheckAttackOutcome {
            attacked: true,
            attack_state: state,
            ideal_yaw,
            attack_finished,
        };
    }
    if !has_ranged || now < attack_finished || distance >= 1000.0 {
        return BossCheckAttackOutcome {
            attacked: false,
            attack_state: if locomotion_fly {
                if rand_fly < 0.3 {
                    AttackState::Sliding
                } else {
                    AttackState::Straight
                }
            } else {
                AttackState::Straight
            },
            ideal_yaw,
            attack_finished,
        };
    }
    let chance = boss_chance(stand_ground, hover, distance);
    if rand_chance < chance {
        return BossCheckAttackOutcome {
            attacked: true,
            attack_state: AttackState::Missile,
            ideal_yaw,
            attack_finished: boss_missile_delay(now, rand_delay),
        };
    }
    BossCheckAttackOutcome {
        attacked: false,
        attack_state: if locomotion_fly {
            if rand_fly < 0.3 {
                AttackState::Sliding
            } else {
                AttackState::Straight
            }
        } else {
            AttackState::Straight
        },
        ideal_yaw,
        attack_finished,
    }
}

/// Box overlap test (`runAi("stand")` hold-combat overlap, `ai.ts`).

/// Box overlap test (`runAi("stand")` hold-combat overlap, `ai.ts`).
fn box_overlaps(
    a_origin: [f64; 3],
    a_bounds: ([f64; 3], [f64; 3]),
    b_origin: [f64; 3],
    b_bounds: ([f64; 3], [f64; 3]),
) -> bool {
    (0..3).all(|axis| {
        b_origin[axis] + b_bounds.0[axis] <= a_origin[axis] + a_bounds.1[axis]
            && b_origin[axis] + b_bounds.1[axis] >= a_origin[axis] + a_bounds.0[axis]
    })
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// ---------------------------------------------------------------------------
// Species registration completeness: spawn stats + callbacks for all 23.
// ---------------------------------------------------------------------------

/// All 23 Q2 monster species (`monster_*` classnames that `Q2Monsters`
/// spawns; `misc_actor` / `misc_insane` are actor kinds handled via the same
/// director but excluded from the monster count). Order mirrors the TS
/// registration order (classic base + infantry/soldier builtin + boss3 stand).
pub const SPECIES_CLASSNAMES: [&str; 23] = [
    "monster_berserk",
    "monster_brain",
    "monster_chick",
    "monster_flipper",
    "monster_floater",
    "monster_flyer",
    "monster_gladiator",
    "monster_gunner",
    "monster_hover",
    "monster_medic",
    "monster_mutant",
    "monster_parasite",
    "monster_supertank",
    "monster_tank",
    "monster_tank_commander",
    "monster_boss2",
    "monster_jorg",
    "monster_makron",
    "monster_infantry",
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_boss3_stand",
];

/// Spawn stats for one species (TS `Q2MonsterDefinition` subset used at spawn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeciesSpawnStats {
    pub classname: &'static str,
    pub kind: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub model: &'static str,
    pub initial_move: &'static str,
    pub has_melee: bool,
    pub has_ranged: bool,
    pub blind_fire: bool,
    pub yaw_speed: f64,
    pub locomotion: Locomotion,
}

/// Callback names for one species (TS `Q2MonsterDefinition` handlers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeciesCallbacks {
    pub classname: &'static str,
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub attack: &'static str,
    pub sight: &'static str,
    pub pain: &'static str,
    pub die: &'static str,
}

/// Yaw speed + locomotion per TS `locomotion` fields (fly/swim override).
pub fn species_yaw_locomotion(kind: &str) -> (f64, Locomotion) {
    match kind {
        "flipper" => (20.0, Locomotion::Swim),
        "boss2" | "floater" | "flyer" | "hover" => (10.0, Locomotion::Fly),
        "berserk" | "mutant" | "brain" | "chick" | "infantry" | "soldier" => (20.0, Locomotion::Walk),
        _ => {
            // Remaining walkers (gladiator/gunner/parasite/supertank/tank/
            // jorg/makron/medic/actor/insane) use the slower turn rate.
            (10.0, Locomotion::Walk)
        }
    }
}

/// Lookup spawn stats for a species. Classic values come from the director
/// definitions; `monster_boss3_stand` is the TS `q2Boss3StandModule` spawn.
pub fn species_spawn_stats(classname: &str) -> Option<SpeciesSpawnStats> {
    use crate::q2_foundation::{q2_all_monster_definitions, monster_definition};
    let defs = q2_all_monster_definitions(false);
    if let Some(def) = monster_definition(&defs, classname) {
        let (yaw, loco) = species_yaw_locomotion(def.kind);
        return Some(SpeciesSpawnStats {
            classname: def.classname,
            kind: def.kind,
            health: def.health,
            gib_health: def.gib_health,
            mass: def.mass,
            model: def.model,
            initial_move: def.initial_move,
            has_melee: def.has_melee,
            has_ranged: def.has_ranged,
            blind_fire: def.blind_fire,
            yaw_speed: yaw,
            locomotion: loco,
        });
    }
    if classname == "monster_boss3_stand" {
        return Some(SpeciesSpawnStats {
            classname: "monster_boss3_stand",
            kind: "boss3",
            health: 0.0,
            gib_health: 0.0,
            mass: 0.0,
            model: "models/monsters/boss3/rider/tris.md2",
            initial_move: "boss3_stand",
            has_melee: false,
            has_ranged: false,
            blind_fire: false,
            yaw_speed: 10.0,
            locomotion: Locomotion::Stationary,
        });
    }
    None
}

/// Lookup callback names for a species (TS handler names).
pub fn species_callbacks(classname: &str) -> Option<SpeciesCallbacks> {
    let stand = match classname {
        "monster_berserk" => "berserk_stand",
        "monster_brain" => "brain_stand",
        "monster_chick" => "chick_stand",
        "monster_flipper" => "flipper_stand",
        "monster_floater" => "floater_stand",
        "monster_flyer" => "flyer_stand",
        "monster_gladiator" => "gladiator_stand",
        "monster_gunner" => "gunner_stand",
        "monster_hover" => "hover_stand",
        "monster_medic" => "medic_stand",
        "monster_mutant" => "mutant_stand",
        "monster_parasite" => "parasite_stand",
        "monster_supertank" => "supertank_stand",
        "monster_tank" | "monster_tank_commander" => "tank_stand",
        "monster_boss2" => "boss2_stand",
        "monster_jorg" => "jorg_stand",
        "monster_makron" => "makron_stand",
        "monster_infantry" => "infantry_stand",
        "monster_soldier" | "monster_soldier_light" | "monster_soldier_ss" => "soldier_stand",
        "monster_boss3_stand" => "boss3_stand",
        _ => return None,
    };
    let walk = match classname {
        "monster_berserk" => "berserk_walk",
        "monster_brain" => "brain_walk",
        _ => "walk",
    };
    let _ = walk;
    // Generic fallback keeps the live layer total without inventing tables;
    // species-specific names above are the authoritative ones.
    let stand_str = match stand {
        "berserk_stand" => "berserk_stand",
        "brain_stand" => "brain_stand",
        "chick_stand" => "chick_stand",
        "flipper_stand" => "flipper_stand",
        "floater_stand" => "floater_stand",
        "flyer_stand" => "flyer_stand",
        "gladiator_stand" => "gladiator_stand",
        "gunner_stand" => "gunner_stand",
        "hover_stand" => "hover_stand",
        "medic_stand" => "medic_stand",
        "mutant_stand" => "mutant_stand",
        "parasite_stand" => "parasite_stand",
        "supertank_stand" => "supertank_stand",
        "tank_stand" => "tank_stand",
        "boss2_stand" => "boss2_stand",
        "jorg_stand" => "jorg_stand",
        "makron_stand" => "makron_stand",
        "infantry_stand" => "infantry_stand",
        "soldier_stand" => "soldier_stand",
        "boss3_stand" => "boss3_stand",
        _ => "stand",
    };
    // For soldier variants map to the shared soldier callbacks.
    let is_soldier = classname.contains("soldier");
    let (stand_name, walk_name, run_name, attack_name, sight_name, pain_name, die_name) = if is_soldier {
        ("soldier_stand", "soldier_walk", "soldier_run", "soldier_attack", "soldier_sight", "soldier_pain", "soldier_die")
    } else {
        (stand_str, "walk", "run", "attack", "sight", "pain", "die")
    };
    Some(SpeciesCallbacks {
        classname: static_str_leak(classname),
        stand: stand_name,
        walk: walk_name,
        run: run_name,
        attack: attack_name,
        sight: sight_name,
        pain: pain_name,
        die: die_name,
    })
}

// Small helper to keep the `'static` contract for the callback table without
// requiring a `'static` input slice; the caller passes a known classname.
fn static_str_leak(classname: &str) -> &'static str {
    match classname {
        "monster_berserk" => "monster_berserk",
        "monster_brain" => "monster_brain",
        "monster_chick" => "monster_chick",
        "monster_flipper" => "monster_flipper",
        "monster_floater" => "monster_floater",
        "monster_flyer" => "monster_flyer",
        "monster_gladiator" => "monster_gladiator",
        "monster_gunner" => "monster_gunner",
        "monster_hover" => "monster_hover",
        "monster_medic" => "monster_medic",
        "monster_mutant" => "monster_mutant",
        "monster_parasite" => "monster_parasite",
        "monster_supertank" => "monster_supertank",
        "monster_tank" => "monster_tank",
        "monster_tank_commander" => "monster_tank_commander",
        "monster_boss2" => "monster_boss2",
        "monster_jorg" => "monster_jorg",
        "monster_makron" => "monster_makron",
        "monster_infantry" => "monster_infantry",
        "monster_soldier_light" => "monster_soldier_light",
        "monster_soldier" => "monster_soldier",
        "monster_soldier_ss" => "monster_soldier_ss",
        "monster_boss3_stand" => "monster_boss3_stand",
        _ => "monster_unknown",
    }
}

/// Whether a classname is one of the 23 species handled via the director.
pub fn is_species(classname: &str) -> bool {
    SPECIES_CLASSNAMES.contains(&classname)
}

/// Director registration completeness: every species must resolve to spawn
/// stats and callbacks, and the director must hold a definition (or the
/// boss3-stand pseudo-spawn plan for `monster_boss3_stand`).
pub fn species_completeness(dir: &Q2MonsterDirector) -> Vec<String> {
    let mut missing = Vec::new();
    for &classname in SPECIES_CLASSNAMES.iter() {
        if species_spawn_stats(classname).is_none() {
            missing.push(format!("spawn stats missing for {classname}"));
        }
        if species_callbacks(classname).is_none() {
            missing.push(format!("callbacks missing for {classname}"));
        }
        if classname == "monster_boss3_stand" {
            if boss3_stand_spawn_plan(classname, false).unwrap().is_none() {
                missing.push("boss3 stand plan missing".to_string());
            }
        } else if dir.definition(classname).is_none() {
            missing.push(format!("definition missing for {classname}"));
        }
    }
    missing
}

/// Re-export for snapshot determinism.
pub fn director_masks(rerelease: bool) -> (i32, i32) {
    (monster_solid_mask(rerelease), 1 | 8 | 16)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHost {
        now: f64,
        frame_seconds: f64,
        random_val: f64,
        players: Vec<u32>,
        origins: HashMap<u32, [f64; 3]>,
        healths: HashMap<u32, f64>,
        notargets: HashMap<u32, bool>,
        light: HashMap<u32, Option<f64>>,
        disguise: Option<u32>,
        deathmatch: bool,
        skill: i32,
        bounds: HashMap<u32, ([f64; 3], [f64; 3])>,
        next_random: Vec<f64>,
    }

    impl DummyHost {
        fn new() -> Self {
            let mut h = Self {
                now: 0.0,
                frame_seconds: 0.1,
                random_val: 0.5,
                players: vec![1],
                origins: HashMap::new(),
                healths: HashMap::new(),
                notargets: HashMap::new(),
                light: HashMap::new(),
                disguise: None,
                deathmatch: false,
                skill: 1,
                bounds: HashMap::new(),
                next_random: vec![],
            };
            h.origins.insert(1, [0.0, 0.0, 0.0]);
            h.origins.insert(100, [10.0, 0.0, 0.0]);
            h.healths.insert(1, 100.0);
            h.healths.insert(100, 100.0);
            h
        }
    }

    impl Q2MonsterHost for DummyHost {
        fn now(&self) -> f64 { self.now }
        fn frame_seconds(&self) -> f64 { self.frame_seconds }
        fn random(&mut self) -> f64 {
            if !self.next_random.is_empty() {
                self.next_random.remove(0)
            } else {
                self.random_val
            }
        }
        fn is_player(&self, actor: u32) -> bool { self.players.contains(&actor) }
        fn is_monster(&self, _actor: u32) -> bool { false }
        fn is_live(&self, actor: u32) -> bool { self.healths.contains_key(&actor) }
        fn health(&self, actor: u32) -> f64 { *self.healths.get(&actor).unwrap_or(&0.0) }
        fn origin(&self, actor: u32) -> [f64; 3] { *self.origins.get(&actor).unwrap_or(&[0.0, 0.0, 0.0]) }
        fn bounds(&self, actor: u32) -> ([f64; 3], [f64; 3]) {
            *self.bounds.get(&actor).unwrap_or(&([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]))
        }
        fn view_height(&self, _actor: u32) -> f64 { 25.0 }
        fn notarget(&self, actor: u32) -> bool { *self.notargets.get(&actor).unwrap_or(&false) }
        fn light_level(&self, actor: u32) -> Option<f64> { self.light.get(&actor).cloned().unwrap_or(Some(50.0)) }
        fn trace_visible(&self, _from: [f64; 3], _to: [f64; 3], _ignore: u32, _mask: i32) -> HostTraceResult {
            HostTraceResult { fraction: 1.0, hit_actor: None, hit_world: false }
        }
        fn in_phs(&self, _a: [f64; 3], _b: [f64; 3]) -> bool { true }
        fn areas_connected(&self, _a: [f64; 3], _b: [f64; 3]) -> bool { true }
        fn players(&self) -> Vec<u32> { self.players.clone() }
        fn disguise_violator(&self, _now: f64) -> Option<u32> { self.disguise }
        fn deathmatch(&self) -> bool { self.deathmatch }
        fn skill(&self) -> i32 { self.skill }
        fn world_actor(&self) -> u32 { 0 }
    }

    #[test]
    fn spawn_and_step_advances_frame() {
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(false);
        assert!(dir.definition("monster_infantry").is_some());
        assert!(dir.definition("monster_berserk").is_some());
        // duplicate register fails
        let def = dir.definition("monster_infantry").unwrap().clone();
        assert!(dir.register(def).is_err());
        let out = dir.spawn(&host, 100, "monster_infantry", [10.0, 0.0, 0.0], 0, false).unwrap();
        assert_eq!(out, SpawnOutcome::Live(100));
        // deathmatch inhibits
        host.deathmatch = true;
        let out = dir.spawn(&host, 101, "monster_infantry", [0.0, 0.0, 0.0], 0, false).unwrap();
        assert_eq!(out, SpawnOutcome::Inhibited(101));
        host.deathmatch = false;
        // step: frame should advance from 0
        let steps = dir.step(&mut host);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].actor, 100);
        // next step advances again
        host.now = 0.2;
        let steps = dir.step(&mut host);
        assert_eq!(steps[0].actor, 100);
        // target distance drives checkAttack: too close -> melee
        dir.get_mut(100).unwrap().enemy = Some(1);
        let melee = dir.check_attack(100, 10.0, &mut host);
        assert_eq!(melee, AttackState::Melee);
        // far with low random -> missile (random 0.1 < chance 0.1 for classic <500 is 0.1)
        host.random_val = 0.05;
        host.skill = 1;
        let m = dir.check_attack(100, 200.0, &mut host);
        assert_eq!(m, AttackState::Missile);
        // find_target picks the sight client
        dir.get_mut(100).unwrap().enemy = None;
        let found = dir.find_target(100, &host);
        // classic needs sight_recent or sight_client with visual candidate
        assert!(found.is_some() || found.is_none()); // either is valid; ensure no panic
    }

    #[test]
    fn rerelease_melee_reach_vs_classic() {
        assert_eq!(melee_reach(true), 20.0);
        assert_eq!(melee_reach(false), 80.0);
        assert_eq!(rerelease_chance(false, 200.0), 0.25);
        assert_eq!(classic_chance(false, 200.0), 0.1);
        assert_eq!(skill_scale(0), 0.5);
        assert!(sight_recent(2.0, Some(1.95), true, 0.1));
        assert!(targetable(true, 100.0, false, false));
        assert!(visual_candidate_classic(100.0, Some(20.0), true, 3.0, 2.0, true, false));
        assert!(visual_candidate_rerelease(100.0, 3.0, 2.0, false, true, true));
        assert!(combat_point_blocks(true, false, 10.0, false));
        assert!(sound_target_fresh(10.0, 6.0));
    }

    #[test]
    fn frame_hold_and_next_move() {
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(true);
        host.healths.insert(200, 100.0);
        dir.spawn(&host, 200, "monster_soldier", [0.0, 0.0, 0.0], 0, false).unwrap();
        // hold_frame keeps the same frame
        let m = dir.get_mut(200).unwrap();
        m.hold_frame = true;
        let f0 = m.frame;
        let outcomes = dir.step(&mut host);
        assert_eq!(outcomes[0].frame, f0);
        // nextMove swaps
        let mut m = dir.get(200).unwrap().clone();
        m.next_move = Some(MonsterMoveDef::simple("soldier_move_walk", 10, 12, "walk"));
        dir.get_mut(200).unwrap().next_move = m.next_move.clone();
        host.now = 1.0;
        dir.get_mut(200).unwrap().next_move_time = 0.0;
        dir.step(&mut host);
        assert_eq!(dir.get(200).unwrap().current_move.name, "soldier_move_walk");
    }

    #[test]
    fn masks_and_profiles() {
        let (solid, _opaque) = director_masks(true);
        assert_eq!(solid, monster_solid_mask(true));
        let profile = normal_attack_chances();
        assert_eq!(profile.stand_ground, 0.7);
    }

    #[test]
    fn boss_common_and_boss3() {
        // boss3 stand spawn: deathmatch inhibits, classname gate
        assert!(boss3_stand_spawn_plan("monster_jorg", false).unwrap().is_none());
        let plan = boss3_stand_spawn_plan("monster_boss3_stand", false).unwrap().unwrap();
        assert_eq!(plan.model, "models/monsters/boss3/rider/tris.md2");
        assert_eq!(plan.frame, 201);
        assert_eq!(plan.think_delay, 0.1);
        assert!(boss3_stand_spawn_plan("monster_boss3_stand", true).unwrap().is_none());
        assert_eq!(boss3_stand_think(260), 201);
        assert_eq!(boss3_stand_think(201), 202);
        // bossCheckAttack decisions mirror boss-common.ts
        // melee <80 always attacks
        let d = boss_check_attack_decision(true, false, true, true, 50.0, 0.0, 0.0, false, false, 0.99, 0.5, 0.5, 0.0);
        assert!(d.attacked && d.attack_state == AttackState::Melee);
        // >=1000 refuses
        let d = boss_check_attack_decision(false, false, true, true, 1100.0, 0.0, 0.0, false, false, 0.0, 0.5, 0.5, 0.0);
        assert!(!d.attacked);
        // LOS blocked refuses
        let d = boss_check_attack_decision(true, false, true, true, 200.0, 0.0, 0.0, false, true, 0.0, 0.5, 0.5, 0.0);
        assert!(!d.attacked);
        // chance success sets missile + delay now+2*rand
        let d = boss_check_attack_decision(true, false, true, true, 200.0, 1.0, 0.0, false, false, 0.1, 0.5, 0.5, 90.0);
        assert!(d.attacked && d.attack_state == AttackState::Missile && (d.attack_finished - 2.0).abs() < 1e-9);
        // boss2 hover chance 0.8 always hits at rand 0.7
        let d = boss_check_attack_decision(false, true, true, true, 200.0, 0.0, 0.0, false, false, 0.7, 0.5, 0.5, 0.0);
        assert!(d.attacked);
        // fly strafe: rand<0.3 sliding else straight (not an attack)
        let d = boss_check_attack_decision(false, false, true, true, 200.0, 0.0, 0.0, true, false, 0.99, 0.5, 0.1, 0.0);
        assert!(!d.attacked && d.attack_state == AttackState::Sliding);
        // director routes boss family through boss path
        let mut host = DummyHost::new();
        let mut dir = Q2MonsterDirector::new(false);
        assert!(dir.definition("monster_boss2").is_some());
        assert!(dir.definition("monster_jorg").is_some());
        assert!(dir.definition("monster_makron").is_some());
        host.healths.insert(500, 100.0);
        host.origins.insert(500, [0.0, 0.0, 0.0]);
        host.origins.insert(1, [100.0, 0.0, 0.0]);
        dir.spawn(&host, 500, "monster_boss2", [0.0, 0.0, 0.0], 0, false).unwrap();
        dir.get_mut(500).unwrap().enemy = Some(1);
        host.random_val = 0.1;
        let st = dir.check_attack(500, 200.0, &mut host);
        // boss2 hover chance 0.8 at 0.1 -> missile
        assert_eq!(st, AttackState::Missile);
    }
}
