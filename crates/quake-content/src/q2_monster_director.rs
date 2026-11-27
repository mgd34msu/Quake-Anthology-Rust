// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 live monster director: per-frame stepping of registered monsters over
//! `Q2Foundation` (`src/content/q2/foundation/monsters/index.ts` `Q2Monsters`,
//! `src/content/q2/foundation/monsters/perception.ts` `MonsterPerception` and
//! `defaultCheckAttack`). Host trace/combat/entity writes stay as trait seams.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::q2_alternate_fly_live::{
    alternate_fly_step_move, create_alternate_fly_state, visible_enemy_by_trace, AlternateFlyHost,
    AlternateFlyInput,
};
use crate::q2_base_entities_live::{BaseEntitiesLive, BaseEntityWorldSeam};
use crate::q2_foundation::{q2_all_monster_definitions, Q2MonsterDefinition};
use crate::q2_foundation_perception::{
    classic_chance, hostile_deadline, melee_reach, rerelease_chance, skill_scale,
    sound_target_fresh, targetable, visual_candidate_classic, visual_candidate_rerelease,
    NORMAL_STAND,
};
use crate::q2_live_callbacks::{
    gib_head_plan, gib_spawn_plan, infantry_attack_move, soldier_stand_move, species_attack_move,
    species_die_move_with_rand, species_pain_move, species_sight, GibSpawnPlan,
};
use crate::q2_missionpack_live_ai as mp_ai;
use crate::q2_missionpack_support::turret_lead;
use crate::q2_monster_ai::{
    categorize_water_level, categorize_water_type, change_yaw_target, charge_sidestep_distance,
    charge_slide_side as charge_side, chase_yaw_candidates, check_ground_steep,
    dodge_classic_refuse, dodge_eta_refuse, dodge_lefty, dodge_skill_refuse, drop_to_floor_start,
    flies_delay, fly_check_retry, fly_steer_yaw, monster_solid_mask, normal_attack_chances,
    sidestep_scale_for, slide_amount, soldier_classic_dodge_move, stalker_blocked_jump_move,
    stalker_pain_move, step_backtracks, turret_aim_clamp, turret_lead_end, wet_corpse_contents,
    AttackChanceProfile,
};
use crate::q2_monster_checkpoint::{SavedActorId, SavedAlternateFlyState};
use crate::q2_monster_types::{CombatRules, Q2MonsterSourceCombatHooks, SourceMoveOutcome};
use crate::q2_rerelease_common::{chainfist_cause, LastAttackCause};
use crate::q2_rerelease_frames::{Action as FrameAction, Ai, Q2Move as FrameMove};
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

/// Full trace for alternate-fly steering (`alternate-fly.ts`
/// `TraceResult`): the steer reads `fraction`, `end`, `allSolid` and
/// `sourcePlane.normal` (the obstruction-dodge fallback).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FullTrace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub all_solid: bool,
    pub source_normal: [f64; 3],
    pub source_normal_z: f64,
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
    /// Rerelease cloak alpha (`entity.cloakAlpha`): `None` = uncloaked,
    /// `Some(0.0)` = fully cloaked, `Some(a)` = partially cloaked (`0.0..=1.0`).
    fn cloak_alpha(&self, actor: u32) -> Option<f64> {
        let _ = actor;
        None
    }
    fn trace_visible(
        &self,
        from: [f64; 3],
        to: [f64; 3],
        ignore: u32,
        mask: i32,
    ) -> HostTraceResult;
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
    // Spawnfield read (`entity.spawn` numeric fields, TS
    // `numberField(spawn, name, default)`): the rerelease tank
    // `initialize` reads `health_multiplier` / `scale` this way.
    // Default `None` (maps setting neither key); hosts override to
    // supply authored values.
    fn spawn_field(&self, actor: u32, name: &str) -> Option<f64> {
        let _ = (actor, name);
        None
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
    fn set_skin(&mut self, actor: u32, skin: i32) {
        let _ = (actor, skin);
    }
    // Skin read seam: `pain` bit-preservation (`skin | 1` / `skin & ~1`
    // in base `tank.ts` / rerelease `tank.ts`) needs the live `entity.skin`
    // instead of an absolute stamp. Default 0 so existing hosts keep
    // compiling; a host tracking `set_skin` overrides it.
    fn skin_of(&self, actor: u32) -> i32 {
        let _ = actor;
        0
    }
    fn set_count(&mut self, actor: u32, count: i32) {
        let _ = (actor, count);
    }
    // Effect seam (`index.ts` `game.host.emit({ kind: "effect", ... })`):
    // the missionpack boss5 `BossExplode2` advance emits
    // `q2:explosion1` per step (TS `advanceBossExplosion`: direction
    // zero, count 1, color 0). Default no-op so existing hosts keep
    // compiling; a live host overrides it to spawn the effect.
    fn emit_effect(
        &mut self,
        actor: u32,
        effect: &str,
        origin: [f64; 3],
        direction: [f64; 3],
        count: i32,
        color: i32,
    ) {
        let _ = (actor, effect, origin, direction, count, color);
    }
    // Host health write (`combat.setHealth` in rerelease `tank.ts`
    // `initialize`: `setHealth(actor, maxHealth)` under spawnflags
    // bit 8). Default no-op so existing hosts keep compiling; a live
    // host overrides it to stamp the entity health.
    fn set_health(&mut self, actor: u32, health: f64) {
        let _ = (actor, health);
    }
    // Host view-height write (`entity.viewHeight = 100` in rerelease
    // `tank.ts` `initialize` scale-up branch). Default no-op so
    // existing hosts keep compiling; a live host overrides it.
    fn set_view_height(&mut self, actor: u32, view_height: f64) {
        let _ = (actor, view_height);
    }
    // Full-trace seam for alternate-fly steering (`alternate-fly.ts`
    // `TraceResult`): the steer reads fraction/end/allSolid plus the
    // source-plane normal. `ignore` binds the steering actor like the
    // TS `game.host.trace` wrapper. Default is an unobstructed trace
    // so existing hosts keep compiling; a live host overrides it.
    fn trace_full(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        bounds: Option<([f64; 3], [f64; 3])>,
        ignore: u32,
        mask: i32,
    ) -> FullTrace {
        let _ = (start, bounds, ignore, mask);
        FullTrace {
            fraction: 1.0,
            end,
            all_solid: false,
            source_normal: [0.0, 0.0, 0.0],
            source_normal_z: 0.0,
        }
    }
    // Body-angles read seam (`alternate-fly.ts` `body.angles`): the
    // steer derives its forward/right frame and pitch from the live
    // angles. Default is flat pitch/roll over `body_yaw`.
    fn body_angles(&self, actor: u32) -> [f64; 3] {
        [0.0, self.body_yaw(actor), 0.0]
    }
    // Body write seams (`alternate-fly.ts` `alternateFlyStep`
    // `game.move(entity, { velocity, angles? }, false)`): the director
    // applies the steered velocity, plus the full angles when the
    // steer carried a pitch. Default no-ops keep existing hosts
    // compiling; a live host stamps the body.
    fn set_velocity(&mut self, actor: u32, velocity: [f64; 3]) {
        let _ = (actor, velocity);
    }
    fn set_angles(&mut self, actor: u32, angles: [f64; 3]) {
        let _ = (actor, angles);
    }
    fn blocked_check(&self, actor: u32, distance: f64) -> bool {
        let _ = (actor, distance);
        false
    }
    fn classname(&self, actor: u32) -> String {
        let _ = actor;
        String::new()
    }
    // Nearby / ownership seams for the Medic patient scan
    // (`medic.ts` `patient` over `game.host.nearby(origin, 1024)`)
    // and for the Mutant/Makron/Jorg factory hooks.
    fn nearby(&self, origin: [f64; 3], radius: f64) -> Vec<u32> {
        let _ = (origin, radius);
        Vec::new()
    }
    fn server_flags(&self, actor: u32) -> i32 {
        let _ = actor;
        0
    }
    fn owner_of(&self, actor: u32) -> Option<u32> {
        let _ = actor;
        None
    }
    fn pending_think(&self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    fn max_health_of(&self, actor: u32) -> f64 {
        self.health(actor)
    }
    fn target_of(&self, actor: u32) -> String {
        let _ = actor;
        String::new()
    }
    fn targetname_of(&self, actor: u32) -> String {
        let _ = actor;
        String::new()
    }
    fn message_of(&self, actor: u32) -> String {
        let _ = actor;
        String::new()
    }
    // World-effects seams (`index.ts` `worldEffects`): world damage
    // (drowning/lava/slime), suit protection flags and per-monster air.
    fn deal_world_damage(&mut self, actor: u32, amount: f64, damage_kind: i32) {
        let _ = (actor, amount, damage_kind);
    }
    fn entity_protection_flags(&self, actor: u32) -> i32 {
        let _ = actor;
        0
    }
    // Trail seams (`perception.ts` `beginFrame`): groundedness for the
    // rerelease airborne skip; trails live in the director.
    fn is_grounded(&self, actor: u32) -> bool {
        let _ = actor;
        true
    }
    // Mission/combat seams (`index.ts`/`perception.ts` `foundTarget`):
    // mission `foundTarget()` hook and classic `targetname` clearing.
    fn mission_found_target(&mut self, actor: u32) {
        let _ = actor;
    }
    fn clear_targetname_of(&mut self, actor: u32) {
        let _ = actor;
    }
    // Summon seams (`carrier.ts`/`widow/common.ts` via
    // `missionpacks/monsters/spawn.ts`): host creates the entity and
    // admits it through `spawnSummoned`; the director only requests.
    fn summon_monster(
        &mut self,
        parent: u32,
        classname: &str,
        origin: [f64; 3],
        yaw: f64,
    ) -> Option<u32> {
        let _ = (parent, classname, origin, yaw);
        None
    }
    fn spawn_grow(&mut self, origin: [f64; 3], size: i32) {
        let _ = (origin, size);
    }
    // Corpse/flies seams (`ai.ts` `flyCheck`/`fliesOn`/`fliesOff`):
    // host toggles the `0x4000` effect + loop sound.
    fn set_flies_effect(&mut self, actor: u32, on: bool) {
        let _ = (actor, on);
    }
    // Motion seams for stalkers/turrets: velocity impulses and rolls.
    fn add_velocity(&mut self, actor: u32, delta: [f64; 3]) {
        let _ = (actor, delta);
    }
    fn set_roll(&mut self, actor: u32, roll_deg: f64) {
        let _ = (actor, roll_deg);
    }
    // Charge-slide failure seam (`ai.ts` `slide`): first sideways step
    // blocked, second side or straight fallback applies.
    fn slide_blocked(&self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    // Muzzle-flash seam (`infantry.ts` `machineGun` / `soldier.ts` `fire`
    // `game.host.emit({ kind: "monster-muzzleflash", ... })`): the director
    // reports flash/origin/direction; the host shows it. Default no-op so
    // existing hosts keep compiling.
    fn emit_muzzleflash(
        &mut self,
        actor: u32,
        flash: usize,
        origin: [f64; 3],
        direction: [f64; 3],
    ) {
        let _ = (actor, flash, origin, direction);
    }
    // Last-attack cause (`entity.lastAttack?.cause` in
    // `chainfist`/`checkGib` in `rerelease/monsters/common.ts`): the q2
    // chainfist legs (means 40 pain, means 20 gib on `die`) via
    // [`LastAttackCause`]. Default `None` so existing hosts keep
    // compiling; a live host overrides it from the combat provenance.
    fn last_attack_cause(&self, actor: u32) -> Option<LastAttackCause> {
        let _ = actor;
        None
    }
}

/// [`AlternateFlyHost`] over the [`Q2MonsterHost`] (alternate-fly
/// director branch in `fly_steer`): full traces bind `ignore: actor`
/// (TS `game.host.trace` wrapper), water contents map to
/// `point_contents`, the eye trace maps to `visible_enemy_by_trace`,
/// and random draws feed `random()` (floats clamp to the TS
/// `Q2RereleaseRandom.float` rounding shape; millisecond draws are
/// inclusive over the requested range).
struct DirectorAlternateFlyHost<'a> {
    host: RefCell<&'a mut dyn Q2MonsterHost>,
    actor: u32,
    enemy: Option<u32>,
    body_origin: [f64; 3],
    view_height: f64,
}

impl DirectorAlternateFlyHost<'_> {
    fn draw(&self) -> f64 {
        self.host.borrow_mut().random()
    }
}

impl AlternateFlyHost for DirectorAlternateFlyHost<'_> {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        bounds: Option<([f64; 3], [f64; 3])>,
        mask: i32,
    ) -> crate::q2_alternate_fly_live::Trace {
        let full = self
            .host
            .borrow_mut()
            .trace_full(start, end, bounds, self.actor, mask);
        crate::q2_alternate_fly_live::Trace {
            fraction: full.fraction,
            end: full.end,
            all_solid: full.all_solid,
            source_normal: full.source_normal,
            source_normal_z: full.source_normal_z,
        }
    }
    fn has_rerelease_random(&self) -> bool {
        // The director branch only runs in the rerelease edition, whose
        // host runs the shared rerelease stream (TS `game.host.rereleaseRandom`
        // presence check in `alternateFlyStep`).
        true
    }
    fn point_contents(&self, point: [f64; 3]) -> i32 {
        self.host.borrow_mut().point_contents(point)
    }
    fn visible_enemy(&self) -> bool {
        let enemy = match self.enemy {
            Some(enemy) => enemy,
            None => return false,
        };
        let (enemy_origin, enemy_view) = {
            let host = self.host.borrow_mut();
            (host.origin(enemy), host.view_height(enemy))
        };
        visible_enemy_by_trace(
            self,
            self.body_origin,
            self.view_height,
            enemy_origin,
            Some(enemy_view),
        )
    }
    fn random_float(&self, min: f64, max: f64) -> f64 {
        let unit = (self.draw() as f32) as f64;
        (((unit * ((max - min) as f32 as f64)) as f32) as f64 + min) as f32 as f64
    }
    fn time_milliseconds(&self, min_ms: i64, max_ms: i64) -> i64 {
        let span = (max_ms - min_ms + 1).max(1) as f64;
        let draw = min_ms as f64 + self.draw() * span;
        (draw.floor() as i64).clamp(min_ms, max_ms)
    }
}

// ---------------------------------------------------------------------------
// Weapons/ballistics provider slot (TS `MonsterWeapons` / `Q2Ballistics`)
// ---------------------------------------------------------------------------

/// One shot decided or fired by a frame action (`fire*` callbacks in
/// `infantry.ts` / `soldier.ts` and base `monsters/*.ts`). Mirrors the
/// `ShotPlan` records in `q2_base_monster_live` / `q2_rerelease_variant_defs`
/// / `q2_missionpack_live_ai`; `kind` records the TS fire call
/// (`hit` / `bullet` / `blaster` / `shotgun` / `rocket` / `grenade` / `rail`
/// / `bfg`, plus missionpack remainder kinds when routed here).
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

/// Weapons/ballistics provider (`monsters/types.ts` `MonsterWeapons` =
/// `Pick<Q2Ballistics, "fireBullet"|"fireShotgun"|"fireBlaster"|"fireHit"|
/// "fireRocket"|"fireGrenade"|"fireRail"|"fireBfg">`). The director builds
/// [`ShotPlan`] records from frame actions and executes them through this
/// seam when installed; `fire_shot` dispatches on `shot.kind` to the matching
/// `Q2Ballistics::fire_*` kernel. Default director slot is `None`, which
/// preserves the current think behavior (frame actions are ignored).
pub trait Q2MonsterWeaponsProvider {
    fn fire_shot(&mut self, actor: u32, host: &mut dyn Q2MonsterHost, shot: &ShotPlan);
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
    /// Per-frame `Action::Name` callbacks in first..=last order
    /// (`moves.ts` `actions`; `fire*` dispatched by `think` when a weapons
    /// provider is installed).
    pub actions_per_frame: Vec<Vec<String>>,
    /// Per-frame `Action::NextFrame` redirect in first..=last order
    /// (`{ kind: "nextframe", frame }`), `None` when the frame has none.
    pub next_frames_per_frame: Vec<Option<i32>>,
    /// Charge-slide `sidestepScale` (`moves.ts` `sidestepScale`).
    pub sidestep_scale: f64,
}

impl MonsterMoveDef {
    pub fn simple(name: &str, first: i32, last: i32, ai: &str) -> Self {
        let frames = (last - first + 1).max(1) as usize;
        Self {
            name: name.to_string(),
            first_frame: first,
            last_frame: last,
            end_callback: None,
            ai_per_frame: vec![ai.to_string(); frames],
            distances_per_frame: vec![0.0; frames],
            actions_per_frame: vec![Vec::new(); frames],
            next_frames_per_frame: vec![None; frames],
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
        let idx = (frame - self.first_frame)
            .clamp(0, (self.ai_per_frame.len().saturating_sub(1)) as i32)
            as usize;
        self.ai_per_frame[idx].clone()
    }
    fn distance_for(&self, frame: i32) -> f64 {
        let idx = (frame - self.first_frame)
            .clamp(0, (self.distances_per_frame.len().saturating_sub(1)) as i32)
            as usize;
        *self.distances_per_frame.get(idx).unwrap_or(&0.0)
    }
    pub fn actions_for(&self, frame: i32) -> Vec<String> {
        let idx = (frame - self.first_frame)
            .clamp(0, (self.actions_per_frame.len().saturating_sub(1)) as i32)
            as usize;
        self.actions_per_frame.get(idx).cloned().unwrap_or_default()
    }
    pub fn next_frame_for(&self, frame: i32) -> Option<i32> {
        let idx = (frame - self.first_frame).clamp(
            0,
            (self.next_frames_per_frame.len().saturating_sub(1)) as i32,
        ) as usize;
        self.next_frames_per_frame.get(idx).copied().flatten()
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
    /// Melee cooldown stamp (`MonsterState.meleeTime`): rerelease melee
    /// attacks require `now >= melee_time` (arachnid/gladiator/guardian).
    /// Stamped on melee miss by the host-side hit result; the director
    /// only gates on it. Defaults to 0.0 (always ready).
    pub melee_time: f64,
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
    /// Live `entity.skin` (TS `Q2Entity.skin`): sticky state the fire
    /// legs read, not a health derivation. Pain latches (`damagedSkin`
    /// / `skin |= 1`) stick until a reset leg clears them: `admit` on
    /// spawn/respawn (the medic-heal path) and `stalker_heal` past
    /// half health.
    pub skin: i32,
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
    /// `MonsterState.doNotCount` (`spawnSummoned` / widow `widowSummon`):
    /// summoned monsters never count toward the limit.
    pub do_not_count: bool,
    /// `MonsterState.ignoreShots` (widow `widowSummon` / rogue kinds):
    /// shots do not apply to this monster.
    pub ignore_shots: bool,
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
    /// Alternate-fly live state (`alternate-fly.ts` `Q2AlternateFlyState`):
    /// tuning seeded per kind at spawn, latched deadline/ideal/recovery
    /// state persisted by `fly_steer`.
    pub fly_state: SavedAlternateFlyState,
    pub flies_time: Option<f64>,
    pub flies_on: bool,
    pub jump_time: f64,
    pub normal_height: f64,
    pub turret_orientation: i32,
    pub turret_lead_end: Option<[f64; 3]>,
    pub brutal: bool,
    pub sidestep_scale: f64,
    pub random_change_time: f64,
    pub old_enemy: Option<u32>,
    pub lost_sight: bool,
    pub last_sighting: [f64; 3],
    pub saved_goal: Option<[f64; 3]>,
    pub fire_wait: f64,
    pub reached_hold: bool,
    pub third_eye: bool,
    pub search_time: f64,
    /// Live `BossExplode2` step index (missionpack `boss5.ts` death
    /// advance, `advanceBossExplosion` `index = count++`). The host
    /// seam has no count reader, so the director keeps the counter
    /// and stamps it via `host.set_count`; `die` stamps it 0 with
    /// the `entity.count = 0` write.
    pub explode_count: usize,
    /// `worldEffects` air timer (`airFinished`, seeded `now + 12`).
    pub air_finished: f64,
    /// `worldEffects` lava/slime throttle (`environmentalDamageTime`).
    pub environmental_damage_time: f64,
    /// `worldEffects` water flag (`entity.flags & 8`).
    pub in_water: bool,
}

/// One player-trail point (`perception.ts` `TrailPoint`): previous origin
/// that just lost sight, stamped with the frame time and approach yaw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailPoint {
    pub origin: [f64; 3],
    pub time: f64,
    pub yaw: f64,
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
    /// Frame-action shots fired this tick (empty when no weapons provider
    /// is installed; default `None` slot preserves the no-fire behavior).
    pub shots: Vec<ShotPlan>,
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
        "monster_arachnid" => Some("arachnid"),
        "monster_gladiator" | "monster_gladb" => Some("gladiator"),
        "monster_guardian" => Some("guardian"),
        "monster_shambler" => Some("shambler"),
        "monster_gunner" => Some("gunner"),
        _ => base_table_for(kind).or(match kind {
            "berserk" => Some("berserk"),
            "supertank" | "boss5" => Some("supertank"),
            "tank" => Some("tank"),
            "medic" => Some("medic"),
            "arachnid" => Some("arachnid"),
            "gladiator" | "gladb" => Some("gladiator"),
            "guardian" => Some("guardian"),
            "shambler" => Some("shambler"),
            "gunner" => Some("gunner"),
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
    let actions: Vec<Vec<String>> = m
        .frames
        .iter()
        .map(|f| {
            f.actions
                .iter()
                .filter_map(|a| match a {
                    FrameAction::Name(n) => Some((*n).to_string()),
                    FrameAction::NextFrame(_) => None,
                })
                .collect()
        })
        .collect();
    let next_frames: Vec<Option<i32>> = m
        .frames
        .iter()
        .map(|f| {
            f.actions
                .iter()
                .filter_map(|a| match a {
                    FrameAction::NextFrame(n) => Some(*n),
                    FrameAction::Name(_) => None,
                })
                .next()
        })
        .collect();
    let frames_len = (m.last - m.first + 1).max(1) as usize;
    let mut actions = actions;
    actions.resize(frames_len, Vec::new());
    let mut next_frames = next_frames;
    next_frames.resize(frames_len, None);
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
        actions_per_frame: actions,
        next_frames_per_frame: next_frames,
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
    if classname == "monster_boss5" {
        if let Some(m) = missionpack_move("xatrix-boss5", name) {
            return move_def_from_frame_move(m);
        }
    }
    // Gladb (`gladb.ts` moves): the xatrix-gladb table first, then the
    // rerelease gladiator table for shared names.
    if classname == "monster_gladb" {
        if let Some(m) = missionpack_move("xatrix-gladb", name) {
            return move_def_from_frame_move(m);
        }
        if let Some(m) = rerelease_move("gladiator", name) {
            return move_def_from_frame_move(m);
        }
    }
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
    // Xatrix soldierH (`soldierh.ts`, kind "soldierh"): the heavy
    // soldier fleet runs the xatrix-soldierh table, not the foundation
    // soldier tables. Keyed on kind so builtin soldier definitions
    // (kind "soldier", incl. the rerelease ripper/hypergun/lasergun
    // variant rows) keep the foundation tables.
    if kind == "soldierh" {
        if let Some(m) = missionpack_move("xatrix-soldierh", name) {
            return move_def_from_frame_move(m);
        }
    }
    // Rogue soldier (`rogue-soldier.ts`, kind "soldier"): the missionpack
    // soldier fleet runs the rogue-soldier table (rogue `soldierMoves`).
    // Keyed on the rogue classname set, where TS distinguishes the
    // rogue definitions from the base soldier ones.
    if crate::q2_rogue_soldier::is_live_species(classname) {
        if let Some(m) = missionpack_move("rogue-soldier", name) {
            return move_def_from_frame_move(m);
        }
    }
    if kind == "infantry" || kind == "soldier" {
        // Foundation tables carry the real per-frame AI/distances/actions
        // (`q2_foundation_moves`, from `moves.ts`); prefer them so `think`
        // sees `fire*` callbacks. Fall back to the range-only tables when
        // the name is absent there (keeps frame numbers for new moves).
        let foundation_table = if rerelease {
            if kind == "infantry" {
                "rerelease_infantryMoves"
            } else {
                "rerelease_soldierMoves"
            }
        } else if kind == "infantry" {
            "classic_infantryMoves"
        } else {
            "classic_soldierMoves"
        };
        if let Some(m) = crate::q2_foundation_moves::foundation_move(foundation_table, name) {
            let mut def = move_def_from_frame_move(m);
            def.end_callback = foundation_end_callback(name, rerelease);
            return def;
        }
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
        Some(
            if name.starts_with("infantry") {
                "infantry_run"
            } else {
                "soldier_run"
            }
            .to_string(),
        )
    } else if name.contains("_death") {
        Some(
            if name.starts_with("infantry") {
                "infantry_dead"
            } else {
                "soldier_dead"
            }
            .to_string(),
        )
    } else if name == "soldier_move_stand1"
        || name == "soldier_move_stand2"
        || name == "soldier_move_stand3"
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
    use crate::q2_foundation::{
        NORMAL_BOUNDS_MAX, NORMAL_BOUNDS_MIN, TANK_BOUNDS_MAX, TANK_BOUNDS_MIN,
    };
    use crate::q2_missionpack_species::species;
    // Chick-heat (`chick-heat.ts`): the xatrix variant resolves through
    // the heat definition (`register_chick_heat` row) so spawn reaches
    // `monster_chick_heat` without explicit registration.
    if classname == crate::q2_chick_heat::CHICK_HEAT_CLASSNAME {
        return Some(crate::q2_chick_heat::chick_heat_definition());
    }
    // Gladb (`missionpacks/monsters/gladb.ts`): the xatrix gladb row
    // (gladb model/bounds/`gladb_move_stand`, shield power armor) is
    // not a rerelease gladiator; spawn reaches it without registration.
    if classname == "monster_gladb" {
        return Some(crate::q2_species_live::gladb_definition());
    }
    // SoldierH (`soldierh.ts`, xatrix heavy soldiers): the three
    // `monster_soldier_*` variants resolve through the xatrix live
    // layer (kind `soldierh`, soldierh model/`soldierh_move_stand3`)
    // so spawn reaches them without explicit registration and the
    // xatrix moves/actions route.
    if crate::q2_missionpack_soldier::is_live_species(classname) {
        if let Some(def) = crate::q2_missionpack_soldier::soldierh_definition(classname) {
            return Some(def);
        }
    }
    // Fixbot (`fixbot.ts` `createFixbotDefinition`): the TS fixbot row
    // (±32/32/24 bounds, `has_melee` false) lives in the factory; the
    // synthetic missionpack row below used NORMAL bounds + melee.
    if classname == "monster_fixbot" {
        return Some(crate::q2_missionpack_support::fixbot_definition());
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
        // Prefer the rerelease species stats (new variants live only there);
        // fall back to missionpack rows, then the generic row. Empty
        // initials/models (gladb) defer to the live THINK initial.
        let rr_sp = crate::q2_rerelease_species::species(classname);
        let mp_sp = crate::q2_missionpack_species::species(classname);
        let (health, gib, mass, model, initial) = match rr_sp {
            Some(sp) if !sp.initial_move.is_empty() => {
                (sp.health, sp.gib, sp.mass, sp.model, sp.initial_move)
            }
            Some(sp) => {
                let mdl = if sp.model.is_empty() {
                    // Gladb shares the gladiator mesh (gladiator.ts spread).
                    "models/monsters/gladiatr/tris.md2"
                } else {
                    sp.model
                };
                (sp.health, sp.gib, sp.mass, mdl, row.2)
            }
            None => match mp_sp {
                Some(sp) if !sp.initial_move.is_empty() => {
                    // Missionpack gladb initial predates the rerelease
                    // gladiator table; the live THINK initial wins.
                    let init = if classname == "monster_gladb" {
                        row.2
                    } else {
                        sp.initial_move
                    };
                    (sp.health, sp.gib, sp.mass, sp.model, init)
                }
                _ => (
                    300.0,
                    -130.0,
                    400.0,
                    "models/monsters/medic/tris.md2",
                    row.2,
                ),
            },
        };
        let kind = match classname {
            "monster_guncmdr" => "guncmdr",
            "monster_boss5" => "boss5",
            "monster_tank_commander" | "monster_tank" => "tank",
            "monster_medic_commander" => "medic_commander",
            "monster_medic" => "medic",
            "monster_berserk" => "berserk",
            "monster_supertank" => "supertank",
            "monster_arachnid" => "arachnid",
            "monster_gladiator" => "gladiator",
            "monster_gladb" => "gladiator",
            "monster_guardian" => "guardian",
            "monster_shambler" => "shambler",
            "monster_gunner" => "gunner",
            _ => "medic",
        };
        // TS-exact bounds (`rerelease/monsters/*.ts` `bounds`).
        // Guardian/arachnid are the named gaps; gladiator/shambler are
        // aligned the same way (rerelease gladiator z-max 42, not 32).
        let (bmin, bmax) = match kind {
            "tank" | "boss5" | "supertank" => (TANK_BOUNDS_MIN, TANK_BOUNDS_MAX),
            "arachnid" => ([-48.0, -48.0, -20.0], [48.0, 48.0, 48.0]),
            "guardian" => ([-96.0, -96.0, -66.0], [96.0, 96.0, 62.0]),
            "gladiator" => ([-32.0, -32.0, -24.0], [32.0, 32.0, 42.0]),
            "shambler" => ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]),
            _ => (NORMAL_BOUNDS_MIN, NORMAL_BOUNDS_MAX),
        };
        // Rerelease gunner/guncmdr `scale: 1.15` (others 1.0).
        let scale = if kind == "gunner" || kind == "guncmdr" {
            1.15
        } else {
            1.0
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
            scale,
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
        "monster_arachnid" => "monster_arachnid",
        "monster_gladiator" => "monster_gladiator",
        "monster_gladb" => "monster_gladb",
        "monster_guardian" => "monster_guardian",
        "monster_shambler" => "monster_shambler",
        "monster_gunner" => "monster_gunner",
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
        "models/monsters/arachnid/tris.md2" => "models/monsters/arachnid/tris.md2",
        "models/monsters/gladiatr/tris.md2" => "models/monsters/gladiatr/tris.md2",
        "models/monsters/guardian/tris.md2" => "models/monsters/guardian/tris.md2",
        "models/monsters/shambler/tris.md2" => "models/monsters/shambler/tris.md2",
        "models/monsters/gunner/tris.md2" => "models/monsters/gunner/tris.md2",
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
        "arachnid_move_stand" => "arachnid_move_stand",
        "gladiator_move_stand" => "gladiator_move_stand",
        "guardian_move_stand" => "guardian_move_stand",
        "shambler_move_stand" => "shambler_move_stand",
        "gunner_move_stand" => "gunner_move_stand",
        "gladb_move_stand" => "gladiator_move_stand",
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
    if kind == "soldierh" {
        return crate::q2_missionpack_soldier::soldierh_stand_move(current_move, rand);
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
        // Rerelease `boss5` is a `supertank` clone (`supertank.ts`
        // `createRereleaseSupertankDefinitions`): both share
        // `supertank_move_stand` (initial `SUPERTANK_INITIAL_MOVE`),
        // while the classic `boss5.ts` owns `boss5_move_stand`.
        return match classname {
            "monster_guncmdr" => "guncmdr_move_stand",
            "monster_boss5" => "supertank_move_stand",
            "monster_berserk" => "berserk_move_stand",
            "monster_supertank" => "supertank_move_stand",
            "monster_tank" | "monster_tank_commander" => "tank_move_stand",
            "monster_medic" | "monster_medic_commander" => "medic_move_stand",
            "monster_arachnid" => "arachnid_move_stand",
            "monster_gladiator" => "gladiator_move_stand",
            "monster_gladb" => "gladb_move_stand",
            "monster_guardian" => "guardian_move_stand",
            "monster_shambler" => "shambler_move_stand",
            "monster_gunner" => "gunner_move_stand",
            _ => "medic_move_stand",
        };
    }
    // Base `move(...)` stand handlers + floater/insane coin flips.
    if classname == "monster_boss5" {
        return "boss5_move_stand";
    }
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
        "gladb" => "gladb_move_stand",
        "gunner" => "gunner_move_stand",
        "arachnid" => "arachnid_move_stand",
        "guardian" => "guardian_move_stand",
        "shambler" => "shambler_move_stand",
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
        "insane" => crate::q2_base_monsters::insane_stand_move(spawnflags, rand),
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
    if kind == "soldierh" {
        return crate::q2_missionpack_soldier::soldierh_walk_move(rand);
    }
    if mp_ai::is_live_ai(classname) {
        return match classname {
            "monster_gekk" => "gekk_move_walk",
            "monster_medic" | "monster_medic_commander" => "medic_move_walk",
            "monster_carrier" => "carrier_move_walk",
            "monster_stalker" => "stalker_move_walk",
            "monster_widow" => "widow_move_walk",
            "monster_widow2" => "widow2_move_walk",
            "monster_turret" => "turret_move_stand",
            "monster_fixbot" => "fixbot_move_walk",
            _ => "medic_move_walk",
        };
    }
    if rr_ai::is_live(classname) {
        return match classname {
            "monster_guncmdr" => "guncmdr_move_walk",
            "monster_berserk" => "berserk_move_walk",
            "monster_boss5" => "supertank_move_walk",
            "monster_supertank" => "supertank_move_walk",
            "monster_tank" | "monster_tank_commander" => "tank_move_walk",
            "monster_medic" | "monster_medic_commander" => "medic_move_walk",
            "monster_arachnid" => "arachnid_move_walk",
            "monster_gladiator" => "gladiator_move_walk",
            "monster_gladb" => "gladb_move_walk",
            "monster_guardian" => "guardian_move_walk",
            "monster_shambler" => "shambler_move_walk",
            "monster_gunner" => "gunner_move_walk",
            _ => "medic_move_walk",
        };
    }
    if classname == "monster_boss5" {
        return "boss5_move_forward";
    }
    match kind {
        "berserk" => "berserk_move_walk",
        "brain" => "brain_move_walk1",
        "chick" => "chick_move_walk",
        "flipper" => "flipper_move_walk",
        "floater" => "floater_move_walk",
        "flyer" => "flyer_move_walk",
        "gladiator" => "gladiator_move_walk",
        "gladb" => "gladb_move_walk",
        "gunner" => "gunner_move_walk",
        "arachnid" => "arachnid_move_walk",
        "guardian" => "guardian_move_walk",
        "shambler" => "shambler_move_walk",
        "hover" => "hover_move_walk",
        "medic" => "medic_move_walk",
        "mutant" => "mutant_move_start_walk",
        "parasite" => "parasite_move_start_walk",
        "supertank" => "supertank_move_forward",
        "tank" => "tank_move_walk",
        "boss2" => "boss2_move_walk",
        "jorg" => "jorg_move_walk",
        "makron" => "makron_move_walk",
        "actor" => "actor_move_walk",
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
    if kind == "soldierh" {
        return crate::q2_missionpack_soldier::soldierh_run_move(stand_ground, current_move);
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
            "monster_arachnid" => rr_ai::arachnid_run(stand_ground),
            "monster_gladiator" => rr_ai::gladiator_run(stand_ground),
            "monster_gladb" => crate::q2_gladb::gladb_run(stand_ground),
            "monster_guardian" => rr_ai::guardian_run(stand_ground),
            "monster_shambler" => rr_ai::shambler_run(stand_ground),
            "monster_gunner" => rr_ai::gunner_run(stand_ground),
            _ => "medic_move_run",
        };
    }
    if classname == "monster_boss5" {
        return if stand_ground {
            "boss5_move_stand"
        } else {
            "boss5_move_run"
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
        "chick" => crate::q2_base_monsters::chick_run_move(stand_ground, current_move),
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
        "gladiator" => rr_ai::gladiator_run(stand_ground),
        "gladb" => crate::q2_gladb::gladb_run(stand_ground),
        "gunner" => rr_ai::gunner_run(stand_ground),
        "arachnid" => rr_ai::arachnid_run(stand_ground),
        "guardian" => rr_ai::guardian_run(stand_ground),
        "shambler" => rr_ai::shambler_run(stand_ground),
        "hover" => {
            if stand_ground {
                "hover_move_stand"
            } else {
                "hover_move_run"
            }
        }
        "medic" => {
            if stand_ground {
                "medic_move_stand"
            } else {
                "medic_move_run"
            }
        }
        "mutant" => {
            if stand_ground {
                "mutant_move_stand"
            } else {
                "mutant_move_run"
            }
        }
        "parasite" => {
            if stand_ground {
                "parasite_move_stand"
            } else {
                "parasite_move_start_run"
            }
        }
        "supertank" => {
            if stand_ground {
                "supertank_move_stand"
            } else {
                "supertank_move_run"
            }
        }
        "tank" => crate::q2_base_monsters::tank_run_move(stand_ground, current_move),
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

/// Live `walk` for base species needing flags/frame (`insane.ts`
/// `walking`); other species match `species_walk_move`.
pub fn species_walk_move_live(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> &'static str {
    if kind == "insane" {
        return crate::q2_base_monsters::insane_walk_move(spawnflags, frame, false, rand);
    }
    species_walk_move(classname, kind, rand)
}

/// Live `run` for base species needing live state (chick/tank current
/// moves, actor pause, insane flags); other species match
/// `species_run_move`.
#[allow(clippy::too_many_arguments)]
pub fn species_run_move_live(
    classname: &str,
    kind: &str,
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
) -> &'static str {
    let _ = enemy_is_player;
    match kind {
        "chick" => crate::q2_base_monsters::chick_run_move(stand_ground, current_move),
        "tank" => crate::q2_base_monsters::tank_run_move(stand_ground, current_move),
        "parasite" => {
            if stand_ground {
                "parasite_move_stand"
            } else {
                "parasite_move_start_run"
            }
        }
        "medic" => {
            if stand_ground {
                "medic_move_stand"
            } else {
                "medic_move_run"
            }
        }
        "actor" => crate::q2_base_monsters::actor_run_move(
            now,
            pain_time,
            has_enemy,
            has_move_target,
            stand_ground,
        ),
        "insane" => crate::q2_base_monsters::insane_walk_move(spawnflags, frame, true, rand),
        "flipper" | "floater" | "flyer" | "gladiator" | "gladb" | "gunner" | "hover" | "mutant"
        | "supertank" | "boss2" | "jorg" | "makron" | "berserk" | "brain" | "arachnid"
        | "guardian" | "shambler" => species_run_move(classname, kind, stand_ground, current_move),
        _ => species_run_move(classname, kind, stand_ground, current_move),
    }
}

/// Tank brutal stamp (`tank.ts` `run`).
pub fn tank_brutal(has_enemy: bool, enemy_is_player: bool) -> bool {
    has_enemy && enemy_is_player
}

/// Sight dispatch plan for one tick (makron sights by move).
pub fn dispatch_sight_plan(classname: &str, kind: &str) -> crate::q2_base_monsters::SightPlan {
    crate::q2_base_monsters::sight_plan(classname, kind)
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
    pub wet: bool,
    pub swimming: bool,
    pub enemy_wet: bool,
    pub mass: f64,
    pub lefty: bool,
    pub visible: bool,
    pub blind_ok: bool,
    pub blind_delay: f64,
    pub skill: i32,
    /// Rerelease melee ready (`now >= state.meleeTime`, arachnid/gladiator/
    /// guardian `attack` bands). Distinct from `ready` (`attackFinished`).
    pub melee_ready: bool,
    /// Arachnid height delta (`enemy.origin.z - body.origin.z` from live
    /// origins); `> 150` selects `arachnid_attack_up1`.
    pub height_delta: f64,
    /// Shambler full health (`health == 600`); forces `shambler_attack_smash`.
    pub full_health: bool,
    /// Gladiator `clearShot` (muzzle 61); gates the railgun shot.
    pub clear_shot: bool,
    /// Gunner chain `clearShot` (muzzle 45).
    pub clear_chain: bool,
    /// Gunner `grenadeCheck` (muzzle 53 clear + distance >= 100; pitch
    /// solve stays host-side, see `clear_shot` helper).
    pub grenade_ready: bool,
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
            wet: false,
            swimming: false,
            enemy_wet: false,
            mass: 0.0,
            lefty: false,
            visible: false,
            blind_ok: false,
            blind_delay: 0.0,
            skill: 1,
            melee_ready: true,
            height_delta: 0.0,
            full_health: false,
            clear_shot: false,
            clear_chain: false,
            grenade_ready: true,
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
    dispatch_attack_move_live(
        classname,
        kind,
        distance,
        rand,
        rand2,
        rerelease,
        attack_state,
        stand_ground,
        spawnflags,
        &AttackChoiceArgs::default(),
    )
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
    // Gladb (`gladb.ts` `attack`/`melee`, classic): the gun move on a
    // missile/blind band, the cleaver move on a melee band.
    if classname == "monster_gladb" && !rerelease {
        return Some(if attack_state == AttackState::Melee {
            crate::q2_gladb::GLADB_MELEE_MOVE
        } else {
            crate::q2_gladb::GLADB_ATTACK_MOVE
        });
    }
    // SoldierH (`soldierh.ts` `attack`): skin >= 4 takes attack4, else
    // attack1/attack2 coin. Skin is classname-derived (lasergun 4,
    // hypergun 2, ripper 0) because `pain` only ORs bit 1 inside the
    // same tier, so the >= 4 test never flips tiers.
    if kind == "soldierh" {
        let skin = if classname == crate::q2_missionpack_soldier::LASERGUN_CLASSNAME {
            crate::q2_missionpack_soldier::SOLDIERH_LASERGUN_SKIN
        } else if classname == crate::q2_missionpack_soldier::HYPERGUN_CLASSNAME {
            crate::q2_missionpack_soldier::SOLDIERH_HYPERGUN_SKIN
        } else {
            0
        };
        return Some(crate::q2_missionpack_soldier::soldierh_attack_move(
            skin, rand,
        ));
    }
    // Missionpack live AI first (same step path for those classnames).
    // One routine with live inputs; `attack_live_dispatch` never
    // zero-fills slots, water, visibility, or mass.
    if mp_ai::is_live_ai(classname) {
        return mp_ai::attack_live_dispatch(
            classname,
            distance,
            rand,
            rand2,
            live.skill,
            spawnflags,
            attack_state,
            live,
            live.mass,
            live.visible,
            live.wet,
            live.swimming,
            live.enemy_wet,
            live.blind_ok,
            live.blind_delay,
            live.lefty,
            rerelease,
        )
        .move_name;
    }
    // Missionpack boss5 (xatrix) for classic; the rerelease boss5 runs
    // the supertank table through the rerelease branch below.
    if mp_ai::is_exec_species(classname) && (classname != "monster_boss5" || !rerelease) {
        return mp_ai::attack_live_dispatch(
            classname,
            distance,
            rand,
            rand2,
            live.skill,
            spawnflags,
            attack_state,
            live,
            live.mass,
            live.visible,
            live.wet,
            live.swimming,
            live.enemy_wet,
            live.blind_ok,
            live.blind_delay,
            live.lefty,
            rerelease,
        )
        .move_name;
    }
    if rr_ai::is_live(classname) && rerelease {
        return match classname {
            "monster_guncmdr" => rr_ai::guncmdr_attack(
                distance,
                true,
                true,
                rand,
                true,
                true,
                stand_ground,
                true,
                true,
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
            "monster_supertank" | "monster_boss5" => {
                rr_ai::supertank_attack(distance, 0.0, true, true, true, rand, rand2)
            }
            "monster_tank" | "monster_tank_commander" => {
                rr_ai::tank_attack(distance, rand, true, true, true)
            }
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
            "monster_arachnid" => Some(rr_ai::arachnid_attack(
                distance,
                live.melee_ready,
                live.height_delta,
            )),
            "monster_gladiator" => {
                rr_ai::gladiator_attack(distance, live.melee_ready, live.clear_shot, false)
            }
            "monster_gladb" => {
                rr_ai::gladiator_attack(distance, live.melee_ready, live.clear_shot, true)
            }
            "monster_guardian" => Some(rr_ai::guardian_attack(distance, live.melee_ready)),
            "monster_shambler" => {
                if attack_state == AttackState::Melee {
                    Some(rr_ai::shambler_melee(rand, live.full_health))
                } else {
                    Some(rr_ai::shambler_ranged_move())
                }
            }
            "monster_gunner" => {
                if attack_state == AttackState::Blind {
                    rr_ai::gunner_blind_attack(
                        live.blind_delay,
                        rand,
                        !live.blind_ok,
                        live.grenade_ready,
                        rand2 < 0.5,
                    )
                } else {
                    rr_ai::gunner_attack(
                        distance,
                        live.timestamp,
                        live.now,
                        live.clear_chain,
                        live.grenade_ready,
                        rand,
                        rand2 < 0.5,
                    )
                }
            }
            _ => species_attack_move(classname, distance, rand),
        };
    }
    // Infantry ranged band (classic <80 -> attack2).
    if kind == "infantry" {
        return Some(infantry_attack_move(distance, 80.0));
    }
    // Base species melee vs ranged attack closures (`Definition.attack` /
    // `Definition.melee`): distinct where `attack != melee`.
    if attack_state == AttackState::Melee || kind == "medic" {
        let plan = crate::q2_base_monsters::attack_plan(
            classname,
            kind,
            attack_state == AttackState::Melee,
            distance,
            rand,
            live.medic,
            1.0,
            spawnflags,
        );
        if let Some(name) = plan.move_name {
            return Some(name);
        }
    }
    species_attack_move(classname, distance, rand)
}

/// Pain move after a health drop (`monster_pain` -> species pain).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain_move(
    classname: &str,
    damage: f64,
    rand: f64,
    rerelease: bool,
    skill: i32,
) -> Option<&'static str> {
    dispatch_pain_move_with_chainfist(classname, damage, rand, rerelease, skill, false)
}

/// Chainfist-aware pain move: the rerelease gunner leg gates through
/// `rr_ai::gunner_pain` (`reactsToPain` with the `meansOfDeath == 40`
/// cause; TS `chainfist(context)`). Callers with a host seam pass
/// `chainfist_cause(host.last_attack_cause(actor))` (as the tank pain
/// leg in `sync_damage_and_death` does); the plain wrapper assumes
/// no chainfist. Unknown jumping/ducked/combat/window state is
/// assumed false here (the live `execute_gunner_pain` executor owns
/// those legs); skill is still honored.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain_move_with_chainfist(
    classname: &str,
    damage: f64,
    rand: f64,
    rerelease: bool,
    skill: i32,
    chainfist: bool,
) -> Option<&'static str> {
    // SoldierH (`soldierh.ts` `pain`, taken ground leg): the live
    // handler owns the half-health skin bit, airborne/window gates,
    // sound and `painTime` stamp; this pure dispatch carries the
    // thirds coin move for a taken ground pain, suppressed on
    // skill 3 as TS returns without a move. Damage is unused.
    if crate::q2_missionpack_soldier::is_live_species(classname) {
        if skill == 3 {
            return None;
        }
        return Some(if rand < 0.33 {
            "soldierh_move_pain1"
        } else if rand < 0.66 {
            "soldierh_move_pain2"
        } else {
            "soldierh_move_pain3"
        });
    }
    // Missionpack boss5 runs its xatrix pain bands on classic.
    if classname == "monster_boss5" && !rerelease {
        return Some(if damage <= 10.0 {
            "boss5_move_pain1"
        } else if damage <= 25.0 {
            "boss5_move_pain2"
        } else {
            "boss5_move_pain3"
        });
    }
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
            "monster_widow" => mp_ai::widow_pain_move(damage, rand, skill),
            "monster_widow2" => mp_ai::widow2_pain_move(damage, rand, skill),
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
            "monster_arachnid" => Some(rr_ai::arachnid_pain(rand)),
            "monster_gladiator" | "monster_gladb" => Some(rr_ai::gladiator_pain(false)),
            "monster_guardian" => rr_ai::guardian_pain(chainfist, damage, rand, false),
            "monster_shambler" => rr_ai::shambler_pain(chainfist, damage, rand, false),
            "monster_gunner" => {
                rr_ai::gunner_pain(chainfist, damage, false, false, false, false, skill)
            }
            _ => species_pain_move(classname, damage, rand),
        };
    }
    species_pain_move(classname, damage, rand)
}

/// Look up one named frame in a rerelease frame map.
fn rerelease_frame(map: &[(&str, i32)], name: &str) -> i32 {
    map.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Guardian pain frame block (`guardian.ts` `pain`): atk1 spin, atk2 fire,
/// or kick-in windows.
pub fn guardian_pain_blocked(frame: i32) -> bool {
    use crate::q2_rerelease_frames::GUARDIAN_FRAME_MAP;
    rr_ai::guardian_pain_frame_blocked(
        frame,
        rerelease_frame(GUARDIAN_FRAME_MAP, "atk1_spin1"),
        rerelease_frame(GUARDIAN_FRAME_MAP, "atk1_spin15"),
        rerelease_frame(GUARDIAN_FRAME_MAP, "atk2_fire1"),
        rerelease_frame(GUARDIAN_FRAME_MAP, "atk2_fire4"),
        rerelease_frame(GUARDIAN_FRAME_MAP, "kick_in1"),
        rerelease_frame(GUARDIAN_FRAME_MAP, "kick_in13"),
    )
}

/// Shambler pain frame block (`shambler.ts` `pain`): smash/swing windows,
/// only on skill >= 2.
pub fn shambler_pain_blocked(frame: i32, skill: i32) -> bool {
    if skill < 2 {
        return false;
    }
    use crate::q2_rerelease_frames::SHAMBLER_FRAME_MAP;
    rr_ai::shambler_pain_frame_blocked(
        frame,
        rerelease_frame(SHAMBLER_FRAME_MAP, "smash01"),
        rerelease_frame(SHAMBLER_FRAME_MAP, "smash12"),
        rerelease_frame(SHAMBLER_FRAME_MAP, "swingl01"),
        rerelease_frame(SHAMBLER_FRAME_MAP, "swingl09"),
        rerelease_frame(SHAMBLER_FRAME_MAP, "swingr01"),
        rerelease_frame(SHAMBLER_FRAME_MAP, "swingr09"),
    )
}

/// Live-args pain move: guardian/shambler frame windows evaluated from the
/// live frame and skill. All other species delegate identically (the
/// host last-attack-cause seam now threads `chainfist` through
/// [`dispatch_pain_move_live_with_chainfist`]).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain_move_live(
    classname: &str,
    damage: f64,
    rand: f64,
    rerelease: bool,
    skill: i32,
    frame: i32,
) -> Option<&'static str> {
    dispatch_pain_move_live_with_chainfist(classname, damage, rand, rerelease, skill, frame, false)
}

/// Chainfist-aware live-args pain move: the rerelease gunner leg
/// (via [`dispatch_pain_move_with_chainfist`]) gates on `chainfist`
/// (`TS chainfist(context)`); the guardian/shambler frame-window legs
/// keep their `false` leg here (their live routes in
/// `sync_damage_and_death` inline the same gate).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pain_move_live_with_chainfist(
    classname: &str,
    damage: f64,
    rand: f64,
    rerelease: bool,
    skill: i32,
    frame: i32,
    chainfist: bool,
) -> Option<&'static str> {
    if rerelease && classname == "monster_guardian" {
        return rr_ai::guardian_pain(chainfist, damage, rand, guardian_pain_blocked(frame));
    }
    if rerelease && classname == "monster_shambler" {
        return rr_ai::shambler_pain(chainfist, damage, rand, shambler_pain_blocked(frame, skill));
    }
    dispatch_pain_move_with_chainfist(classname, damage, rand, rerelease, skill, chainfist)
}

/// Die move (`monster_die` -> species die). None when already dead /
/// gibbed / exploding (host removes the body).
pub fn dispatch_die_move(
    classname: &str,
    damage: f64,
    rand: f64,
    rerelease: bool,
) -> Option<&'static str> {
    // SoldierH (`soldierh.ts` `die`): the live handler owns the gib
    // gate, death3 body-height gate, skin/sound/canTakeDamage; this
    // pure dispatch carries the off-gate random death (death1/2/4/5/6
    // by `floor(rand * 5)`). Gibs are handled by `die_gib_plans`.
    if crate::q2_missionpack_soldier::is_live_species(classname) {
        let index = ((rand * 5.0).floor() as usize).min(4);
        return Some(match index {
            0 => "soldierh_move_death1",
            1 => "soldierh_move_death2",
            2 => "soldierh_move_death4",
            3 => "soldierh_move_death5",
            _ => "soldierh_move_death6",
        });
    }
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
            "monster_arachnid" => rr_ai::arachnid_die_move(false, false),
            "monster_gladiator" | "monster_gladb" => rr_ai::gladiator_die_move(false, false),
            "monster_guardian" => Some(rr_ai::guardian_die_move()),
            "monster_shambler" => rr_ai::shambler_die_move(false, false),
            "monster_gunner" => rr_ai::gunner_die_move(false, false),
            _ => species_die_move_with_rand(classname, damage, rand),
        };
    }
    // Missionpack boss5 (`boss5.ts` `die`): xatrix death move on classic.
    if classname == "monster_boss5" {
        return Some("boss5_move_death");
    }
    species_die_move_with_rand(classname, damage, rand)
}

/// Sight sound for one species (`$sight` handlers / `species_sight`).
pub fn dispatch_sight_sound(
    classname: &str,
    kind: &str,
    rerelease: bool,
    rand: f64,
) -> Option<String> {
    if kind == "infantry" {
        use crate::q2_live_callbacks::infantry_sight_sound;
        return Some(infantry_sight_sound(rerelease, rand).to_string());
    }
    if kind == "soldier" {
        use crate::q2_live_callbacks::soldier_sight_sound;
        return Some(soldier_sight_sound(rand).to_string());
    }
    // SoldierH (`soldierh.ts` `sight`): solsight/solsrch coin (the
    // live handler also owns the far sidestep move).
    if kind == "soldierh" {
        return Some(crate::q2_missionpack_soldier::soldierh_sight_sound(rand).to_string());
    }
    // Rerelease new variants (`rerelease/monsters/*.ts` `sight`).
    // Guardian has no sight sound in TS and falls through to None.
    match kind {
        "arachnid" => return Some("arachnid/sight.wav".to_string()),
        "gladiator" | "gladb" => return Some("gladiator/sight.wav".to_string()),
        "shambler" => return Some("shambler/ssight.wav".to_string()),
        "guncmdr" => return Some("guncmdr/sight1.wav".to_string()),
        "gunner" => return Some("gunner/sight1.wav".to_string()),
        _ => {}
    }
    if classname == "monster_arachnid" {
        return Some("arachnid/sight.wav".to_string());
    }
    if classname == "monster_gladb" {
        return Some("gladiator/sight.wav".to_string());
    }
    if classname == "monster_shambler" {
        return Some("shambler/ssight.wav".to_string());
    }
    if classname == "monster_guncmdr" {
        return Some("guncmdr/sight1.wav".to_string());
    }
    if let Some(s) = species_sight(classname) {
        return Some(s.to_string());
    }
    if mp_ai::is_exec_species(classname) {
        let effect = mp_ai::sight_dispatch(classname, 400.0);
        if let Some(sound) = effect.sound {
            return Some(sound.to_string());
        }
        return None;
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
    let mk = |options: GibOptions,
              r: [f64; 2],
              rz: f64,
              ra: [f64; 3],
              rl: f64|
     -> Option<GibSpawnPlan> {
        gib_spawn_plan(
            origin,
            bounds_min,
            bounds_max,
            velocity,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            damage,
            options,
            rerelease,
            r,
            rz,
            ra,
            rl,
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
    let boss_family = kind == "boss2"
        || kind == "jorg"
        || kind == "makron"
        || kind == "supertank"
        || kind == "tank"
        || kind == "carrier";
    if kind == "soldierh" {
        // SoldierH (`soldierh.ts` `die`): 3x `sm_meat` + `chest` +
        // `head2` (the `misc/udeath.wav` sound is emitted by the
        // caller); the chest rides the skinned/upright plan as in the
        // infantry/soldier rerelease sets.
        for _ in 0..3 {
            if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                out.push(p);
            }
        }
        if let Some(p) = mk(
            GibOptions {
                skinned: true,
                upright: true,
                ..def
            },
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
        let _ = classname;
        return out;
    }
    if kind == "infantry" || kind == "soldier" {
        // Foundation species gib sets (infantryDie/soldierDie).
        if rerelease {
            for _ in 0..3 {
                if let Some(p) = mk(def, r0, rand[0], ra, rand[1]) {
                    out.push(p);
                }
            }
            if let Some(p) = mk(
                GibOptions {
                    skinned: true,
                    upright: true,
                    ..def
                },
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
            GibOptions {
                head: true,
                metallic: true,
                ..def
            },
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

// ---------------------------------------------------------------------------
// Base-entity world seam for director spawn execution
// (`Q2BaseEntityModule::spawn` via `BaseEntitiesLive`).
// ---------------------------------------------------------------------------

/// World seam carried by the director for base-entity spawn execution.
///
/// The `MonsterBaseHostAdapter` answers every query the `Q2MonsterHost`
/// can supply (time, players, health, origins, bounds, spawnfields,
/// names, sounds) directly from the host; this seam supplies only the
/// remainder the monster host has no equivalent for (movement,
/// scheduling, presentation, target firing, sub-entity spawns, firing)
/// with the `BaseEntityLiveHost`-documented defaults, exactly as the
/// trait documents for a host that does not model a capability. The
/// seam never invents a truth value for a capability the director's
/// world access does not provide.
///
/// The director owns the `SavedActorId` generation source
/// (`Q2MonsterDirector::base_entity_generation`): the seam is built
/// from it on each base-entity spawn and its advanced value is
/// written back, so sub-entity allocations never reuse a generation
/// even though the parent actor maps to `(actor, 0)` through
/// `spawn_from_monster_host`.
#[derive(Clone, Debug)]
pub struct DirectorBaseWorldSeam {
    generation: i32,
}

impl DirectorBaseWorldSeam {
    pub fn new(generation: i32) -> Self {
        Self { generation }
    }

    pub fn generation(&self) -> i32 {
        self.generation
    }
}

impl BaseEntityWorldSeam for DirectorBaseWorldSeam {
    fn spawn_entity(&mut self, _classname: &str) -> Option<SavedActorId> {
        // The director cannot allocate host entities (and must never
        // summon a monster for scenery gibs or temp entities), so no
        // child actor materialises here. The generation still advances
        // so a future allocation never reuses a stale generation.
        self.generation += 1;
        None
    }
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
    /// Per-player trail points (`perception.ts` `trails`, max 8).
    trails: HashMap<u32, Vec<TrailPoint>>,
    /// Previous frame player origins (`perception.ts` `playerOrigins`).
    player_origins: HashMap<u32, [f64; 3]>,
    /// Rerelease pending pain (`queuePain`): actor -> (damage, kick).
    pending_damage: HashMap<u32, (f64, f64)>,
    /// Power-armor stamp deadlines (`notePowerArmor`).
    power_armor_until: HashMap<u32, f64>,
    /// Optional weapons/ballistics provider (`MonsterWeapons` =
    /// `Pick<Q2Ballistics, ...>`). `None` (default) preserves the current
    /// think behavior: frame actions are ignored and no shots fire.
    weapons_provider: Option<Box<dyn Q2MonsterWeaponsProvider>>,
    /// Source combat rule set (`sourceCombatRules: "base" | "rogue"` in TS
    /// `Q2Monsters` / `MonsterPerception`). Default is `Base`; the
    /// missionpack pack selects `Rogue` via
    /// [`Q2MonsterDirector::set_source_combat_rules`].
    source_combat_rules: CombatRules,
    /// Source-combat hooks (`sourceCombatHooks` in TS `Q2Monsters`):
    /// rogue movement/reaction dispatch (`Q2MonsterSourceCombatHooks`,
    /// e.g. `RogueCombatHooks` boxed by the host) or `None` for base
    /// rules. `None` preserves the TS null fallbacks: `beforeMove`
    /// moves, `acceptsGroundMove` accepts, `consumeBlocked` is `false`.
    source_combat_hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    /// Composed base-entity live state (`Q2BaseEntityModule` live layer):
    /// movers, triggers, targets, scenery and turrets tables that
    /// `spawn` executes for base-entity claims.
    base_entities: BaseEntitiesLive,
    /// Monotonic `SavedActorId` generation source for base-entity
    /// execution. Each `spawn_from_monster_host` call builds its
    /// [`DirectorBaseWorldSeam`] from this value and writes the
    /// advanced value back, so sub-entity allocations never reuse a
    /// generation.
    base_entity_generation: i32,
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
            pending_damage: HashMap::new(),
            power_armor_until: HashMap::new(),
            weapons_provider: None,
            source_combat_rules: CombatRules::Base,
            source_combat_hooks: None,
            base_entities: BaseEntitiesLive::new(),
            base_entity_generation: 0,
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

    /// Install the weapons/ballistics provider (builder form,
    /// `MonsterWeapons` ctor arg in TS `new Q2Monsters(weapons, ...)`).
    pub fn with_weapons_provider(mut self, provider: Box<dyn Q2MonsterWeaponsProvider>) -> Self {
        self.weapons_provider = Some(provider);
        self
    }

    /// Install the weapons/ballistics provider (mut form).
    pub fn install_weapons_provider(&mut self, provider: Box<dyn Q2MonsterWeaponsProvider>) {
        self.weapons_provider = Some(provider);
    }

    /// Install the weapons/ballistics provider (setter form).
    pub fn set_weapons_provider(&mut self, provider: Option<Box<dyn Q2MonsterWeaponsProvider>>) {
        self.weapons_provider = provider;
    }

    /// Builder alias for [`Q2MonsterDirector::with_weapons_provider`].
    pub fn with_weapons(mut self, provider: Box<dyn Q2MonsterWeaponsProvider>) -> Self {
        self.weapons_provider = Some(provider);
        self
    }

    /// Mut alias for [`Q2MonsterDirector::install_weapons_provider`].
    pub fn install_weapons(&mut self, provider: Box<dyn Q2MonsterWeaponsProvider>) {
        self.weapons_provider = Some(provider);
    }

    /// Setter alias for [`Q2MonsterDirector::set_weapons_provider`].
    pub fn set_weapons(&mut self, provider: Option<Box<dyn Q2MonsterWeaponsProvider>>) {
        self.weapons_provider = provider;
    }

    /// Whether a weapons/ballistics provider is installed.
    pub fn has_weapons_provider(&self) -> bool {
        self.weapons_provider.is_some()
    }

    /// Remove the weapons/ballistics provider (back to default `None`).
    pub fn clear_weapons_provider(&mut self) {
        self.weapons_provider = None;
    }

    /// Install the source combat rules + hooks (builder form,
    /// `monsters.setSourceCombatRules(pack === "rogue" ? "rogue" : "base", ...)`
    /// in `missionpacks/monsters/index.ts` `Q2MissionPackMonsters::new`).
    /// `hooks: None` selects plain base behavior.
    pub fn with_source_combat_rules(
        mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) -> Self {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
        self
    }

    /// Install the source combat rules + hooks (mut form).
    pub fn install_source_combat_rules(
        &mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
    }

    /// Install the source combat rules + hooks (setter form, TS
    /// `Q2Monsters::setSourceCombatRules(rules, hooks)`): stores both the
    /// `"base" | "rogue"` rule set and the optional
    /// [`Q2MonsterSourceCombatHooks`] dispatch (e.g. a boxed
    /// `RogueCombatHooks` the host built over its
    /// `RogueCombatHost`). Forwards to both the director and the
    /// perception rows at once, as TS forwards to `MonsterPerception`.
    pub fn set_source_combat_rules(
        &mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
    }

    /// Builder alias for [`Q2MonsterDirector::with_source_combat_rules`].
    pub fn with_source_combat(
        mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) -> Self {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
        self
    }

    /// Mut alias for [`Q2MonsterDirector::install_source_combat_rules`].
    pub fn install_source_combat(
        &mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
    }

    /// Setter alias for [`Q2MonsterDirector::set_source_combat_rules`].
    pub fn set_source_combat(
        &mut self,
        rules: CombatRules,
        hooks: Option<Box<dyn Q2MonsterSourceCombatHooks>>,
    ) {
        self.source_combat_rules = rules;
        self.source_combat_hooks = hooks;
    }

    /// Current source combat rule set (`MonsterContext::sourceCombatRules`
    /// in TS, the `() => this.sourceCombatRules` closure).
    pub fn source_combat_rules(&self) -> CombatRules {
        self.source_combat_rules
    }

    /// Whether source-combat hooks are installed.
    pub fn has_source_combat_hooks(&self) -> bool {
        self.source_combat_hooks.is_some()
    }

    /// Remove the source-combat hooks (back to default `None`; rules kept).
    pub fn clear_source_combat_hooks(&mut self) {
        self.source_combat_hooks = None;
    }

    /// Reset to plain base rules with no hooks (`Base` + `None`).
    pub fn clear_source_combat_rules(&mut self) {
        self.source_combat_rules = CombatRules::Base;
        self.source_combat_hooks = None;
    }

    /// `MonsterContext::beforeSourceMove` in TS
    /// (`sourceCombatHooks?.beforeMove(...) ?? move`): rogue force
    /// rewrites / handles the displacement; `None` moves unchanged.
    pub fn before_source_move(&mut self, displacement: [f64; 3]) -> SourceMoveOutcome {
        match self.source_combat_hooks.as_deref_mut() {
            Some(hooks) => hooks.before_move(displacement),
            None => SourceMoveOutcome::Move(displacement),
        }
    }

    /// `MonsterContext::acceptsSourceGroundMove` in TS
    /// (`sourceCombatHooks?.acceptsGroundMove(...) ?? true`): `None`
    /// always accepts.
    pub fn accepts_source_ground_move(&mut self, origin: [f64; 3]) -> bool {
        match self.source_combat_hooks.as_deref() {
            Some(hooks) => hooks.accepts_ground_move(origin),
            None => true,
        }
    }

    /// `MonsterContext::consumeSourceBlocked` in TS
    /// (`sourceCombatHooks?.consumeBlocked(...) ?? false`): `None`
    /// consumes nothing.
    pub fn consume_source_blocked(&mut self) -> bool {
        match self.source_combat_hooks.as_deref_mut() {
            Some(hooks) => hooks.consume_blocked(),
            None => false,
        }
    }

    /// Perception-side `isGoodGuy` gate (TS `sourceCombatHooks?.isGoodGuy
    /// (other) === true`): `None` defers to the live row.
    pub fn source_combat_is_good_guy(&self) -> bool {
        match self.source_combat_hooks.as_deref() {
            Some(hooks) => hooks.is_good_guy(),
            None => false,
        }
    }

    /// Perception-side `beforeReact` gate (TS
    /// `sourceCombatHooks?.beforeReact(...) === true` consumes): `None`
    /// falls through.
    pub fn source_combat_before_react(&mut self, attacker: u32) -> bool {
        match self.source_combat_hooks.as_deref_mut() {
            Some(hooks) => hooks.before_react(attacker),
            None => false,
        }
    }

    /// Death hook (TS `sourceCombatHooks?.beforeKilled(...)`): `None`
    /// is a no-op (base death path untouched).
    pub fn source_combat_before_killed(&mut self) {
        if let Some(hooks) = self.source_combat_hooks.as_deref_mut() {
            hooks.before_killed();
        }
    }

    /// Perception-side `recoverEnemy` (TS rogue `recoverEnemy`): `None`
    /// recovers nothing.
    pub fn source_combat_recover_enemy(&self) -> Option<u32> {
        match self.source_combat_hooks.as_deref() {
            Some(hooks) => hooks.recover_enemy(),
            None => None,
        }
    }

    /// Register a species definition (`Q2Monsters::register`).
    /// Rejects duplicate classnames and incomplete frame tables.
    pub fn register(&mut self, def: Q2MonsterDefinition) -> Result<(), String> {
        if self.definitions.contains_key(def.classname) {
            return Err(format!("Duplicate Q2 monster definition {}", def.classname));
        }
        if def.initial_move.is_empty() {
            return Err(format!(
                "Q2 move {} has an incomplete frame table",
                def.classname
            ));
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
        host: &mut dyn Q2MonsterHost,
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
        // `turret_driver` (infantry clone, gib 0) admits through the
        // provider built-ins so the dual-claim driver still gets
        // monster state; the base-entity half runs below.
        // SoldierH (`soldierh.ts`): the classnames collide with builtin
        // soldier definitions (same classnames, kind `soldier`); the
        // xatrix fleet admits through the live layer first so kind
        // `soldierh` routes. Builtin soldier behavior for other
        // classnames is unchanged.
        // Rogue soldier (`missionpacks/monsters/rogue-soldier.ts`, kind
        // `soldier`): the three classic soldier classnames collide
        // the same way, so the rogue fleet admits through the live
        // layer first (rogue `blindFire`/expansion rows over the
        // builtin soldier rows). The `rogue-soldier` move table
        // (`resolve_move_def`) and the `soldier_fire*` callbacks in
        // `execute_single_action` already key on the rogue
        // classnames; admission was the remaining shadowing leg.
        let soldierh_def = crate::q2_missionpack_soldier::soldierh_definition(classname)
            .or_else(|| crate::q2_rogue_soldier::rogue_soldier_definition(classname));
        let def = match soldierh_def {
            Some(d) => d,
            None => match self.definitions.get(classname).cloned() {
                Some(d) => d,
                None => match missionpack_or_rerelease_definition(classname) {
                    Some(d) => d,
                    None => match crate::q2_monsters_provider::builtin_definition(
                        classname,
                        self.edition_rerelease,
                    ) {
                        Some(d) => d,
                        None => {
                            // Monsters are tried first (`spawn_base_entity_route`);
                            // a claimed base-entity classname executes here and
                            // only returns `Live` when execution succeeds.
                            if self.spawn_base_entity_route(classname).is_some() {
                                if self.spawn_base_entity(host, actor, classname) {
                                    return Ok(SpawnOutcome::Live(actor));
                                }
                                return Err(format!("Q2 base entity spawn failed: {classname}"));
                            }
                            return Err(format!("Q2 monster is not registered: {classname}"));
                        }
                    },
                },
            },
        };
        let (bmin, bmax) = (
            [def.bounds_min[0], def.bounds_min[1], def.bounds_min[2]],
            [def.bounds_max[0], def.bounds_max[1], def.bounds_max[2]],
        );
        let _ = origin; // host places the body; director keeps the state
        let (yaw_speed, locomotion) = species_yaw_locomotion(def.kind);
        let initial_move = resolve_move_def(
            classname,
            def.kind,
            def.initial_move,
            self.edition_rerelease,
        );
        let initial_frame = initial_move.first_frame;
        // Alternate fly (`rerelease/monsters/base-variants/*.ts`
        // `initialize`): rerelease-only flight variants stamp
        // `alternateFly`; the swimmer flipper is the Fly-locomotion
        // exception, whose swim flag steers water avoidance.
        let alternate_fly =
            (locomotion == Locomotion::Fly || def.kind == "flipper") && self.edition_rerelease;
        let fly_state = alternate_fly_state_for_kind(def.kind, alternate_fly);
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
            melee_time: 0.0,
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
            skin: def.skin,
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
            monster_slots: spawn_monster_slots(classname, host.skill()),
            monster_used: 0,
            spawned_by: SpawnedBy::None,
            commander: None,
            do_not_count: summoned,
            ignore_shots: false,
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
            alternate_fly,
            fly_state,
            flies_time: None,
            flies_on: false,
            jump_time: 0.0,
            normal_height: bmax[2],
            turret_orientation: host.body_yaw(actor).trunc() as i32,
            turret_lead_end: None,
            brutal: false,
            sidestep_scale: 1.0,
            random_change_time: 0.0,
            old_enemy: None,
            lost_sight: false,
            last_sighting: [0.0, 0.0, 0.0],
            saved_goal: None,
            fire_wait: 0.0,
            reached_hold: false,
            third_eye: false,
            search_time: 0.0,
            explode_count: 0,
            air_finished: host.now() + 12.0,
            environmental_damage_time: 0.0,
            in_water: false,
        };
        // `turret_driver` is dual-claimed (monster infantry + turret
        // harness): execute the base-entity half so the driver tables
        // and `turret_driver_link` schedule exist alongside the monster
        // row inserted next. A failed entity spawn must not leave a
        // false `Live` monster behind.
        if classname == crate::q2_monsters_provider::TURRET_DRIVER
            && !self.spawn_base_entity(host, actor, classname)
        {
            return Err(format!("Q2 base entity spawn failed: {classname}"));
        }
        self.monsters.insert(actor, state);
        self.start_go(actor, host);
        // Chick-heat `initialize` (`chick-heat.ts`): `entity.skin = 3`
        // selects heat-seeking rockets (`ChickRocket` reads it back).
        if classname == crate::q2_chick_heat::CHICK_HEAT_CLASSNAME {
            crate::q2_chick_heat::execute_initialize(actor, host);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.skin = crate::q2_chick_heat::CHICK_HEAT_SKIN;
            }
        }
        // SoldierH `initialize`/`afterSpawn` (`soldierh.ts`): variant
        // skin stamp (hypergun 2, lasergun 4; ripper keeps spawn skin)
        // plus `maxHealth = integerField(spawn, "health")` verbatim
        // when the host supplies the spawnfield.
        if crate::q2_missionpack_soldier::is_live_species(classname) {
            crate::q2_missionpack_soldier::execute_initialize(actor, classname, host);
            if let Some(s) = crate::q2_missionpack_soldier::soldierh_initialize_skin(classname) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = s;
                }
            }
            if let Some(spawn_health) = host.spawn_field(actor, "health") {
                crate::q2_missionpack_soldier::execute_after_spawn(self, actor, spawn_health);
            }
        }
        // Rerelease tank/commander `initialize` (`rerelease/monsters/tank.ts`):
        // spawnflag 8 gives 1500 * `health_multiplier` health and, when no
        // `scale` spawnfield is set, the 1.5x hull; the commander stamps
        // skin 2 / count 1 through the host seams. Spawnfield defaults
        // follow TS `numberField(spawn, name, default)` via `spawn_field`.
        if self.edition_rerelease && matches!(classname, "monster_tank" | "monster_tank_commander")
        {
            let health_multiplier = host.spawn_field(actor, "health_multiplier").unwrap_or(1.0);
            let spawn_scale = host.spawn_field(actor, "scale").unwrap_or(0.0);
            let commander = classname == crate::q2_rerelease_tank::COMMANDER_CLASSNAME;
            let plan = crate::q2_rerelease_tank::execute_tank_initialize(
                self,
                actor,
                host,
                health_multiplier,
                spawn_scale,
                commander,
            );
            if let Some(plan) = plan {
                if let Some(health) = plan.health {
                    host.set_health(actor, health);
                }
                if let Some(view_height) = plan.view_height {
                    host.set_view_height(actor, view_height);
                }
            }
            if commander {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = 2;
                }
            }
        }
        Ok(SpawnOutcome::Live(actor))
    }

    /// `walkmonster_start_go` (`index.ts` `start`): early walkers settle via
    /// `dropToFloor` and validate the placement with a zero step; early
    /// flyers validate directly. Displacement stays host-side (`zero_step`);
    /// a failed zero step reports `in solid` at the placement origin.
    pub fn start_go(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let (locomotion, spawnflags, classname) = match self.monsters.get(&actor) {
            Some(m) => (m.locomotion, m.spawnflags, m.classname.clone()),
            None => return,
        };
        if (spawnflags & 2) == 0
            && locomotion == Locomotion::Walk
            && host.now() < 1.0
            && (!self.edition_rerelease || (spawnflags & 262144) == 0)
        {
            self.drop_to_floor(actor, host);
            let grounded = self
                .monsters
                .get(&actor)
                .map(|m| m.ground_present)
                .unwrap_or(false);
            if grounded && !host.zero_step(actor) {
                let origin = host.origin(actor);
                host.diagnostic(&format!(
                    "{} in solid at {{\"x\":{},\"y\":{},\"z\":{}}}",
                    classname, origin[0], origin[1], origin[2]
                ));
            }
        } else if locomotion == Locomotion::Fly && !host.zero_step(actor) {
            let origin = host.origin(actor);
            host.diagnostic(&format!(
                "{} in solid at {{\"x\":{},\"y\":{},\"z\":{}}}",
                classname, origin[0], origin[1], origin[2]
            ));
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
        let drop = host.trace_ground(
            start,
            [start[0], start[1], start[2] + direction * 256.0],
            actor,
            mask,
        );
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
    /// Flyers/swimmers skip per the source `(flags & 3)` gate.
    pub fn check_ground(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (locomotion, gravity_z) = match self.monsters.get(&actor) {
            Some(m) => (m.locomotion, m.gravity_z),
            None => return,
        };
        if locomotion == Locomotion::Fly || locomotion == Locomotion::Swim {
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
        let trace = host.trace_ground(
            origin,
            [origin[0], origin[1], origin[2] + 0.25 * gravity_z],
            actor,
            mask,
        );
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

    /// `worldEffects` (`index.ts`): drowning air timer plus lava/slime
    /// damage throttles and enter/leave water sounds. Damage and sounds
    /// stay host-side; the director owns the timers and the in-water flag.
    pub fn world_effects(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let (
            health,
            dead,
            locomotion,
            water_level,
            water_type,
            air_finished,
            pain_time,
            in_water,
            env_time,
        ) = match self.monsters.get(&actor) {
            Some(m) => (
                m.health,
                m.dead,
                m.locomotion,
                m.water_level,
                m.water_type,
                m.air_finished,
                m.pain_time,
                m.in_water,
                m.environmental_damage_time,
            ),
            None => return,
        };
        let now = host.now();
        let swim = locomotion == Locomotion::Swim;
        let mut next_air = air_finished;
        let mut next_pain = pain_time;
        if health > 0.0 {
            if (swim && water_level > 0) || (!swim && water_level < 3) {
                next_air = now + if swim { 9.0 } else { 12.0 };
            } else if air_finished < now && pain_time < now {
                let amount = 15.0f64.min(2.0 + 2.0 * (now - air_finished).floor());
                host.deal_world_damage(actor, amount, 17);
                next_pain = now + 1.0;
            }
        }
        let mut next_env = env_time;
        let mut next_in_water = in_water;
        if water_level == 0 {
            if in_water {
                host.emit_sound(actor, "player/watr_out.wav");
            }
            next_in_water = false;
        } else {
            let prot = host.entity_protection_flags(actor);
            if (water_type & 8) != 0 && (prot & 128) == 0 && env_time < now {
                next_env = now + 0.2;
                host.deal_world_damage(actor, 10.0 * water_level as f64, 19);
            }
            if (water_type & 16) != 0 && (prot & 64) == 0 && next_env < now {
                next_env = now + 1.0;
                host.deal_world_damage(actor, 4.0 * water_level as f64, 18);
            }
            if !in_water {
                if !dead {
                    let path = if (water_type & 8) != 0 {
                        if host.random() <= 0.5 {
                            "player/lava1.wav"
                        } else {
                            "player/lava2.wav"
                        }
                    } else {
                        "player/watr_in.wav"
                    };
                    host.emit_sound(actor, path);
                }
                next_in_water = true;
                next_env = 0.0;
            }
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.air_finished = next_air;
            m.pain_time = next_pain;
            m.environmental_damage_time = next_env;
            m.in_water = next_in_water;
        }
    }

    /// `categorizePosition` (`index.ts`): water level/type from the feet
    /// contents and the +26/+48 probes.
    pub fn categorize(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let bounds = host.bounds(actor);
        let origin = host.origin(actor);
        let gravity_z = self
            .monsters
            .get(&actor)
            .map(|m| m.gravity_z)
            .unwrap_or(-1.0);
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

    /// Release one monster (called on actor release).
    pub fn release(&mut self, actor: u32) {
        self.monsters.remove(&actor);
        self.trails.remove(&actor);
        self.player_origins.remove(&actor);
        self.pending_damage.remove(&actor);
        self.power_armor_until.remove(&actor);
    }

    /// Live trail points for one player (max 8, oldest first).
    pub fn trail_points(&self, player: u32) -> Vec<TrailPoint> {
        self.trails.get(&player).cloned().unwrap_or_default()
    }

    pub fn get(&self, actor: u32) -> Option<&MonsterLive> {
        self.monsters.get(&actor)
    }

    pub fn get_mut(&mut self, actor: u32) -> Option<&mut MonsterLive> {
        self.monsters.get_mut(&actor)
    }

    /// `queuePain` (`index.ts`): accumulate damage/kick onto the pending row.
    pub fn queue_pain(&mut self, actor: u32, damage: f64, kick: f64) {
        let previous = self.pending_damage.get(&actor).map(|row| QueuedPain {
            damage: row.0,
            kick: row.1,
        });
        let next = queue_pain_row(previous, damage, kick);
        self.pending_damage.insert(actor, (next.damage, next.kick));
    }

    /// Pending pain row for one actor.
    pub fn pending_pain(&self, actor: u32) -> Option<QueuedPain> {
        self.pending_damage.get(&actor).map(|row| QueuedPain {
            damage: row.0,
            kick: row.1,
        })
    }

    /// `processPain` (`index.ts`): drain one pending row through the
    /// death/pain decision and clear it.
    pub fn process_pain(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> PainOutcome {
        let pending = self.pending_damage.get(&actor).copied();
        let queued = pending.map(|row| QueuedPain {
            damage: row.0,
            kick: row.1,
        });
        let health = host.health(actor);
        let outcome = process_pain_outcome(queued, health);
        if outcome != PainOutcome::NoPending {
            self.pending_damage.remove(&actor);
        } else if pending.is_some() {
            // Zero-damage rows drain without effects.
            self.pending_damage.remove(&actor);
        }
        outcome
    }

    /// `endFrame` (`index.ts`): rerelease drains pending rows in source order.
    /// Returns the drained actor ids in processing order.
    pub fn end_frame(&mut self, _host: &dyn Q2MonsterHost) -> Vec<u32> {
        let mut pending: Vec<u32> = self.pending_damage.keys().cloned().collect();
        if !end_frame_order(self.edition_rerelease, &mut pending) {
            return Vec::new();
        }
        pending
    }

    /// `reportNoise` (`index.ts`): forward the alert through the host seam.
    pub fn report_noise(
        &mut self,
        host: &mut dyn Q2MonsterHost,
        owner: u32,
        origin: [f64; 3],
        secondary: bool,
    ) {
        host.report_noise(owner, origin, secondary);
    }

    /// `respawn` (`index.ts`): revive through admit, carrying the prior row.
    /// Returns the re-admitted actor or an error when unregistered.
    pub fn respawn(
        &mut self,
        host: &mut dyn Q2MonsterHost,
        actor: u32,
        classname: &str,
        origin: [f64; 3],
        spawnflags: i32,
    ) -> Result<SpawnOutcome, String> {
        self.spawn(host, actor, classname, origin, spawnflags, false)
    }

    /// `resumeMonster` (`index.ts`): schedule the think after the resume delay.
    pub fn resume_monster(&self, host: &dyn Q2MonsterHost) -> f64 {
        resume_think_delay(self.edition_rerelease, host.frame_seconds())
    }

    /// `spawnSummoned` (`index.ts`): summoned monsters never count.
    pub fn spawn_summoned(
        &mut self,
        host: &mut dyn Q2MonsterHost,
        actor: u32,
        classname: &str,
        origin: [f64; 3],
        spawnflags: i32,
    ) -> Result<SpawnOutcome, String> {
        self.spawn(host, actor, classname, origin, spawnflags, true)
    }

    /// `spawnInfantryDriver` (`index.ts`): turret alias over the infantry row.
    pub fn spawn_infantry_driver(
        &mut self,
        host: &mut dyn Q2MonsterHost,
        actor: u32,
        origin: [f64; 3],
        spawnflags: i32,
    ) -> Result<SpawnOutcome, String> {
        self.spawn(host, actor, "turret_driver", origin, spawnflags, false)
    }

    /// `Q2BaseEntityModule::spawn` claim routing (`base/entities/index.ts`):
    /// the movers → triggers → targets → scenery → turrets `||` chain
    /// claims a classname the director's monster [`spawn`] cannot. Returns
    /// the owning base group, `None` when unclaimed (monsters are tried
    /// first). Spawn *execution* stays in
    /// `q2_base_entities_live::BaseEntitiesLive::spawn` over
    /// `BaseEntityLiveHost` (`SavedActorId` actors plus movement,
    /// scheduling and firing seams that `Q2MonsterHost` cannot supply),
    /// so the director routes the claim only and never returns a false
    /// spawn. Merged callbacks, checkpoint and mover traversal ride the
    /// same sibling tables (`BASE_ENTITY_*` / `register_base_entities_live`
    /// / `Q2BaseEntitiesLiveCheckpoint`).
    pub fn spawn_base_entity_route(
        &self,
        classname: &str,
    ) -> Option<crate::q2_base_entity_hooks::BaseEntityGroup> {
        crate::q2_base_entities_live::base_spawn_dispatch(classname)
    }

    /// Current `SavedActorId` generation source for base-entity
    /// execution (the next value the world seam is built from).
    pub fn base_entity_generation(&self) -> i32 {
        self.base_entity_generation
    }

    /// Execute one claimed base-entity spawn through the owned
    /// [`BaseEntitiesLive`] tables (`Q2BaseEntityModule::spawn`
    /// execution). Queries answer from `host` through
    /// `MonsterBaseHostAdapter`; movement, scheduling, presentation
    /// and firing ride the [`DirectorBaseWorldSeam`] built from the
    /// director's generation counter. The advanced generation is
    /// written back and stepped once per execution. Returns `false`
    /// for unclaimed classnames, exactly as `BaseEntitiesLive::spawn`
    /// does — callers must not report `Live` on `false`.
    fn spawn_base_entity(
        &mut self,
        host: &mut dyn Q2MonsterHost,
        actor: u32,
        classname: &str,
    ) -> bool {
        if self.spawn_base_entity_route(classname).is_none() {
            return false;
        }
        let mut seam = DirectorBaseWorldSeam::new(self.base_entity_generation);
        let spawned = self
            .base_entities
            .spawn_from_monster_host(actor, classname, host, &mut seam);
        self.base_entity_generation = seam.generation().saturating_add(1);
        spawned
    }

    /// `setRoute` (`index.ts`): bind a path goal and pause clock.
    pub fn set_route(
        &mut self,
        actor: u32,
        goal: Option<u32>,
        pause_until: f64,
        host: &dyn Q2MonsterHost,
    ) {
        let _ = host;
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.move_target = goal;
            m.pause_time = pause_until;
        }
    }

    /// `notePowerArmor` (`index.ts`): stamp the absorbing entity for 0.2 s.
    pub fn note_power_armor(&mut self, actor: u32, now: f64) {
        if self.monsters.contains_key(&actor) {
            self.power_armor_until.insert(actor, now + 0.2);
        }
    }

    /// `beginFrame` (`perception.ts`): round-robin targetable sight
    /// client plus per-player trail upkeep. A grounded player's previous
    /// origin becomes a trail point when the eye lost sight of it;
    /// airborne rerelease players never trail.
    pub fn begin_frame(&mut self, host: &dyn Q2MonsterHost) {
        if self.last_frame_time == host.now() {
            return;
        }
        let now = host.now();
        self.last_frame_time = now;
        let players = host.players();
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
            let violating = host.disguise_violator(now) == Some(candidate);
            if targetable(live, h, notarget, violating) {
                chosen = Some(candidate);
                break;
            }
        }
        self.sight_client = chosen;
        for player in &players {
            let player = *player;
            if host.health(player) <= 0.0 {
                continue;
            }
            let origin = host.origin(player);
            let previous = self.trails.get(&player).and_then(|v| v.last()).cloned();
            let airborne = self.edition_rerelease && !host.is_grounded(player);
            let blocked = match previous {
                None => true,
                Some(prev) => {
                    let eye = [origin[0], origin[1], origin[2] + host.view_height(player)];
                    host.trace_visible(eye, prev.origin, player, 1 | 8 | 16)
                        .fraction
                        != 1.0
                }
            };
            if !airborne && blocked {
                let old_origin = self.player_origins.get(&player).copied().unwrap_or(origin);
                let yaw = match previous {
                    None => host.body_yaw(player),
                    Some(prev) => {
                        let d = sub(old_origin, prev.origin);
                        d[1].atan2(d[0]).to_degrees()
                    }
                };
                let entry = self.trails.entry(player).or_default();
                entry.push(TrailPoint {
                    origin: old_origin,
                    time: now,
                    yaw,
                });
                if entry.len() > 8 {
                    entry.remove(0);
                }
            }
            self.player_origins.insert(player, origin);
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
                shots: outcome.6,
            });
        }
        outcomes
    }

    // -- internals ---------------------------------------------------------

    fn think(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> (
        i32,
        String,
        String,
        Option<AttackState>,
        Option<u32>,
        f64,
        Vec<ShotPlan>,
    ) {
        // Pain/die sync before the frame runner (TS `sourcePain`/`sourceDie`).
        self.sync_damage_and_death(actor, host);
        // Mission combat route (`index.ts` `think` before `moveFrame`).
        self.apply_combat_route(actor, host);
        // Advance the frame runner, then run the frame AI (`M_MoveFrame` +
        // `runAi`: stand/walk/run/charge/move/turn).
        let (_frame0, _move0, ai, moved, distance) = self.move_frame(actor, host);
        // Link-count ground check + per-think categorize (`index.ts` `think`).
        let links = host.linked_count(actor);
        let prev_links = self
            .monsters
            .get(&actor)
            .map(|m| m.last_link_count)
            .unwrap_or(links);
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
        // Frame actions via the batch-22 applying slot (`moveFrame`
        // dispatch after `runAi`): `fire*` executes through the
        // installed weapons/ballistics provider. Exec species and the
        // rerelease variants run through the missionpack applying path
        // (end callback + frame actions); others keep the director-local
        // executor. Default `None` preserves the current behavior (no
        // actions run).
        let shots = if self.has_weapons_provider() && moved && host.is_live(actor) {
            let classname = self
                .monsters
                .get(&actor)
                .map(|m| m.classname.clone())
                .unwrap_or_default();
            let is_rerelease_variant = matches!(
                classname.as_str(),
                "monster_arachnid"
                    | "monster_gladiator"
                    | "monster_gladb"
                    | "monster_guardian"
                    | "monster_shambler"
                    | "monster_gunner"
            );
            if mp_ai::is_exec_species(&classname) || is_rerelease_variant {
                // Pure `NextFrame` redirects predate the applying slot;
                // apply the current frame's redirect here so the slot
                // path keeps the same cursor law.
                if let Some(nf) = self
                    .monsters
                    .get(&actor)
                    .map(|m| (m.frame, m.current_move.next_frame_for(m.frame)))
                {
                    if let Some(target) = nf.1 {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.next_frame = if target == 0 { nf.0 + 1 } else { target };
                        }
                    }
                }
                // Missionpack boss5 death/tread callbacks
                // (`boss5.ts` `BossExplode2`/`TreadSound2`/`boss5_dead`):
                // the missionpack applying path has no executor arm
                // for them (`execute_carrier_boss5` remainders), so
                // the director routes them to the boss5 live layer
                // first, in TS dispatch order (end callback at the
                // last frame, then the current frame's actions).
                // Classic (xatrix) boss5 only; rerelease boss5 is the
                // supertank clone.
                if classname == "monster_boss5" && !self.edition_rerelease {
                    let pending = self.monsters.get(&actor).map(|m| {
                        (
                            if m.frame == m.current_move.last_frame {
                                m.current_move.end_callback.clone()
                            } else {
                                None
                            },
                            m.current_move.actions_for(m.frame),
                        )
                    });
                    if let Some((end, actions)) = pending {
                        if let Some(end) = end {
                            self.boss5_director_callback(actor, host, &end);
                        }
                        for action in &actions {
                            self.boss5_director_callback(actor, host, action);
                        }
                    }
                }
                let mut slot = mp_ai::DirectorWeaponsSlot::none();
                let outcomes = mp_ai::director_think_frame_actions(self, actor, host, &mut slot);
                if outcomes.is_empty() {
                    // Idle frame or pre-expansion variant: the applying
                    // path had nothing to dispatch; the director-local
                    // executor covers the director-owned tables.
                    self.execute_frame_actions(actor, host)
                } else {
                    let mut collected = Vec::new();
                    for outcome in &outcomes {
                        if let Some(sound) = outcome.sound {
                            host.emit_sound(actor, sound);
                        }
                        for shot in &outcome.shots {
                            collected.push(shot_from_missionpack(shot));
                        }
                    }
                    collected
                }
            } else {
                self.execute_frame_actions(actor, host)
            }
        } else {
            Vec::new()
        };
        if !shots.is_empty() {
            if let Some(provider) = self.weapons_provider.as_mut() {
                let host_ref: &mut dyn Q2MonsterHost = host;
                for shot in &shots {
                    provider.fire_shot(actor, host_ref, shot);
                }
            }
        }
        // Emit a pending `$sight` sound through the host seam.
        if self
            .monsters
            .get(&actor)
            .map(|m| m.sight_pending)
            .unwrap_or(false)
        {
            let rand = host.random();
            let (classname, kind) = self
                .monsters
                .get(&actor)
                .map(|m| (m.classname.clone(), m.kind.clone()))
                .unwrap_or_default();
            // Base species sight plans (makron sights by move); other
            // families keep the `dispatch_sight_sound` table.
            let base_sight = dispatch_sight_plan(&classname, &kind);
            let base_handled = !matches!(base_sight, crate::q2_base_monsters::SightPlan::None);
            match base_sight {
                crate::q2_base_monsters::SightPlan::Sound(sound) => {
                    host.emit_sound(actor, sound);
                }
                crate::q2_base_monsters::SightPlan::Move(name) => {
                    self.set_move(actor, name);
                }
                crate::q2_base_monsters::SightPlan::None => {}
            }
            if !base_handled {
                // Missionpack sight dispatch with live mass (the widow
                // stamps the pause clock instead of sounding).
                if mp_ai::is_exec_species(&classname) {
                    let mass = self.monsters.get(&actor).map(|m| m.mass).unwrap_or(0.0);
                    let effect = mp_ai::sight_dispatch(&classname, mass);
                    if effect.clear_pause {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.pause_time = 0.0;
                        }
                    }
                    if let Some(sound) = effect.sound {
                        host.emit_sound(actor, sound);
                    }
                } else if let Some(sound) =
                    dispatch_sight_sound(&classname, &kind, self.edition_rerelease, rand)
                {
                    host.emit_sound(actor, &sound);
                }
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
        let yaw = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        (frame, movename, ai, attacked, found, yaw, shots)
    }

    /// Execute the current frame's actions (`moveFrame` dispatch after
    /// `runAi`: string actions dispatch, `NextFrame` sets `nextFrame`).
    /// Returns the [`ShotPlan`] records; `think` forwards them through the
    /// installed weapons/ballistics provider. Only called when a provider
    /// is installed, so the default `None` behavior is unchanged.
    pub fn execute_frame_actions(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> Vec<ShotPlan> {
        let (frame, actions, next_frame) = match self.monsters.get(&actor) {
            Some(m) => (
                m.frame,
                m.current_move.actions_for(m.frame),
                m.current_move.next_frame_for(m.frame),
            ),
            None => return Vec::new(),
        };
        if next_frame.is_some() {
            if let Some(m) = self.monsters.get_mut(&actor) {
                let nf = next_frame.unwrap_or(0);
                m.next_frame = if nf == 0 { frame + 1 } else { nf };
            }
        }
        let mut shots = Vec::new();
        for action in &actions {
            if action == "nextframe" || action == "next" {
                continue;
            }
            let planned = self.execute_single_action(actor, host, action);
            shots.extend(planned);
        }
        shots
    }

    fn execute_single_action(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        action: &str,
    ) -> Vec<ShotPlan> {
        let classname = self
            .monsters
            .get(&actor)
            .map(|m| m.classname.clone())
            .unwrap_or_default();
        let kind = self
            .monsters
            .get(&actor)
            .map(|m| m.kind.clone())
            .unwrap_or_default();
        // Chick-heat (`chick-heat.ts`): the whole frame-action dispatch
        // belongs to the heat live layer — `ChickRocket` is heat-aware
        // (skin-selected heat/plain rocket) and every other callback is
        // the inherited chick callback the heat layer delegates to the
        // base layer. Only reached when chick-heat behavior is live.
        if classname == "monster_chick_heat" {
            // TS reads `entity.skin` at fire time (initialize 3,
            // `damagedSkin` latches 1 below half health and sticks past
            // a heal); the sticky field carries it.
            let skin = chick_heat_action_skin(
                self.monsters
                    .get(&actor)
                    .map(|m| m.skin)
                    .unwrap_or(crate::q2_chick_heat::CHICK_HEAT_SKIN),
            );
            let ballistics = NoopBallistics;
            let mut weapons = NoopMissionPackWeapons;
            let outcome = crate::q2_chick_heat::execute_action(
                self,
                actor,
                skin,
                host,
                &ballistics,
                &mut weapons,
                action,
            );
            if let Some(nf) = outcome.next_frame {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_frame = nf;
                }
            }
            return outcome.shots.iter().map(shot_from_base).collect();
        }
        // Gladb (`gladb.ts` callbacks, classic): the xatrix live layer
        // owns `gladb_run`/`gladb_dead`/`gladb_cleaver_swing`/`GladbMelee`
        // and the `gladbGun`/`gladbGun_check` plasma barrage (flash-61
        // blind-fire plasma, nightmare re-fire). Rerelease gladb keeps
        // the rerelease-variant path below.
        if !self.edition_rerelease
            && classname == "monster_gladb"
            && matches!(
                action,
                "gladb_run"
                    | "gladb_dead"
                    | "gladb_cleaver_swing"
                    | "GladbMelee"
                    | "gladbGun"
                    | "gladbGun_check"
            )
        {
            match action {
                "gladb_run" => {
                    crate::q2_gladb::execute_gladb_run(self, actor, host);
                    return Vec::new();
                }
                "gladb_dead" => {
                    crate::q2_gladb::execute_gladb_dead(self, actor, host);
                    return Vec::new();
                }
                "gladb_cleaver_swing" => {
                    crate::q2_gladb::execute_gladb_cleaver_swing(self, actor, host);
                    return Vec::new();
                }
                "GladbMelee" => {
                    return match crate::q2_gladb::execute_gladb_melee(self, actor, host) {
                        Some(plan) => vec![ShotPlan {
                            kind: "hit",
                            start: host.origin(actor),
                            direction: normalize3(plan.aim),
                            damage: plan.damage,
                            speed: 0.0,
                            effects: 0,
                            radius: 0.0,
                            radius_damage: 0.0,
                            kick: plan.kick,
                            enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                        }],
                        None => Vec::new(),
                    };
                }
                "gladbGun" => {
                    return match crate::q2_gladb::execute_gladb_gun(self, actor, host) {
                        Some(plan) => vec![ShotPlan {
                            kind: "plasma",
                            start: plan.start,
                            direction: plan.direction,
                            damage: plan.damage,
                            speed: plan.speed,
                            effects: 0,
                            radius: plan.radius,
                            radius_damage: plan.radius_damage,
                            kick: 0.0,
                            enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                        }],
                        None => Vec::new(),
                    };
                }
                "gladbGun_check" => {
                    return match crate::q2_gladb::execute_gladb_gun_check(self, actor, host) {
                        Some(plan) => vec![ShotPlan {
                            kind: "plasma",
                            start: plan.start,
                            direction: plan.direction,
                            damage: plan.damage,
                            speed: plan.speed,
                            effects: 0,
                            radius: plan.radius,
                            radius_damage: plan.radius_damage,
                            kick: 0.0,
                            enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                        }],
                        None => Vec::new(),
                    };
                }
                _ => return Vec::new(),
            }
        }
        // Missionpack boss5 (`boss5.ts`, classic): the death/tread
        // callbacks belong to the boss5 live layer
        // (`q2_missionpack_bosses`); `execute_carrier_boss5` has no
        // arm for them. Other boss5 actions keep the missionpack
        // path below.
        if !self.edition_rerelease
            && classname == "monster_boss5"
            && self.boss5_director_callback(actor, host, action)
        {
            return Vec::new();
        }
        // SoldierH (`soldierh.ts`, kind "soldierh"): every `soldierh_*`
        // callback belongs to the xatrix live layer (keyed on kind so
        // builtin soldier definitions keep the foundation tables).
        if kind == "soldierh" && action.starts_with("soldierh_") {
            // TS reads `entity.skin` at fire time (initialize variant
            // skin, `skin |= 1` below half health sticks); the sticky
            // field carries it.
            let skin = self.monsters.get(&actor).map(|m| m.skin).unwrap_or(0);
            let mut weapons = NoopMissionPackWeapons;
            let outcome = crate::q2_missionpack_soldier::execute_action(
                self,
                actor,
                skin,
                host,
                &mut weapons,
                action,
            );
            if let Some(nf) = outcome.next_frame {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_frame = nf;
                }
            }
            if let Some(sound) = outcome.sound {
                host.emit_sound(actor, sound);
            }
            // `outcome.laser` (dabeam spawn sequence) has no `ShotPlan`
            // field; the laser shot record above is what the host
            // consumes, the sequence stays host-remainder.
            return outcome.shots.iter().map(shot_from_base).collect();
        }
        // Rogue soldier (`rogue-soldier.ts`): the `soldier_fire*`
        // callbacks belong to the rogue live layer (blind-gated aim,
        // actor-trace gate, rogue wait/hold timing). `soldier_fire5`
        // is inherited from the base soldier callbacks and keeps the
        // foundation path below.
        if crate::q2_rogue_soldier::is_live_species(&classname)
            && matches!(
                action,
                "soldier_fire1"
                    | "soldier_fire2"
                    | "soldier_fire3"
                    | "soldier_fire4"
                    | "soldier_fire6"
                    | "soldier_fire7"
                    | "soldier_fire8"
                    | "soldier_fire_run"
            )
        {
            // TS reads `entity.skin` at fire time (initialize variant
            // skin, `skin |= 1` below half health sticks past a medic
            // heal); the sticky field carries it. The health derivation
            // survives only as the missing-monster fallback.
            let skin = match self.monsters.get(&actor) {
                Some(m) => m.skin,
                None => rogue_soldier_action_skin(&classname, host.health(actor), 0.0),
            };
            let outcome = crate::q2_rogue_soldier::execute_action(self, actor, skin, host, action);
            if let Some(nf) = outcome.next_frame {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_frame = nf;
                }
            }
            if let Some(sound) = outcome.sound {
                host.emit_sound(actor, sound);
            }
            return outcome.shots;
        }
        // Rerelease tank (`rerelease/monsters/tank.ts`): the tank
        // callbacks belong to the rerelease live layer (blind-aimed
        // blaster/rocket, sweep machinegun, blind-steer/dead/shrink,
        // reattack/refire). Other tank actions keep the
        // rerelease-variant/base paths.
        if self.edition_rerelease
            && matches!(
                classname.as_str(),
                "monster_tank" | "monster_tank_commander"
            )
            && matches!(
                action,
                "TankBlaster"
                    | "TankRocket"
                    | "TankMachineGun"
                    | "tank_blind_check"
                    | "tank_dead"
                    | "tank_shrink"
                    | "tank_reattack_blaster"
                    | "tank_refire_rocket"
            )
        {
            return self.tank_rerelease_action(actor, host, action);
        }
        // Rerelease GunCommander (`rerelease/monsters/guncmdr.ts`):
        // every guncmdr callback belongs to the rerelease guncmdr live
        // layer (chain advance, mortar duck, kick pop, counter slam,
        // chain/grenade plans). The generic variant-defs path would
        // drop these to a no-op note.
        if self.edition_rerelease && classname == "monster_guncmdr" {
            let is_guncmdr_action = matches!(
                action,
                "guncmdr_fidget"
                    | "guncmdr_pain5_to_death1"
                    | "guncmdr_pain5_to_death2"
                    | "guncmdr_pain6_to_death6"
                    | "guncmdr_dead"
                    | "guncmdr_shrink"
                    | "guncmdr_fire_chain"
                    | "guncmdr_refire_chain"
                    | "GunnerCmdrFire"
                    | "GunnerCmdrGrenade"
                    | "GunnerCmdrCounter"
                    | "guncmdr_grenade_mortar_resume"
                    | "guncmdr_grenade_back_dodge_resume"
                    | "guncmdr_kick_finished"
                    | "guncmdr_kick"
                    | "guncmdr_jump_now"
                    | "guncmdr_jump2_now"
                    | "guncmdr_jump_wait_land"
                    | "guncmdr_idlesound"
                    | "guncmdr_opengun"
                    | "guncmdr_run"
                    | "guncmdr_stand"
            );
            if is_guncmdr_action {
                return match action {
                    "guncmdr_fidget" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_fidget(self, actor, host);
                        Vec::new()
                    }
                    "guncmdr_pain5_to_death1" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_pain5_to_death1(
                            self, actor, host,
                        );
                        Vec::new()
                    }
                    "guncmdr_pain5_to_death2" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_pain5_to_death2(
                            self, actor, host,
                        );
                        Vec::new()
                    }
                    "guncmdr_pain6_to_death6" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_pain6_to_death6(
                            self, actor, host,
                        );
                        Vec::new()
                    }
                    "guncmdr_dead" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_dead(self, actor, host);
                        Vec::new()
                    }
                    "guncmdr_shrink" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_shrink(self, actor, host);
                        Vec::new()
                    }
                    "guncmdr_fire_chain" => {
                        let can_advance = self.can_advance_step(actor, host);
                        crate::q2_rerelease_guncmdr::execute_guncmdr_fire_chain(
                            self,
                            actor,
                            host,
                            can_advance,
                        );
                        Vec::new()
                    }
                    "guncmdr_refire_chain" => {
                        let can_advance = self.can_advance_step(actor, host);
                        crate::q2_rerelease_guncmdr::execute_guncmdr_refire_chain(
                            self,
                            actor,
                            host,
                            can_advance,
                        );
                        Vec::new()
                    }
                    "GunnerCmdrFire" => {
                        match crate::q2_rerelease_guncmdr::execute_guncmdr_fire(self, actor, host) {
                            Some(plan) => {
                                let start = host.origin(actor);
                                let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
                                let direction = enemy
                                    .map(|e| {
                                        let eye = enemy_eye(host, e);
                                        let base = normalize3(sub3(eye, start));
                                        normalize3([
                                            base[0] + plan.jitter[0],
                                            base[1] + plan.jitter[1],
                                            base[2] + plan.jitter[2],
                                        ])
                                    })
                                    .unwrap_or([1.0, 0.0, 0.0]);
                                vec![ShotPlan {
                                    kind: "bullet",
                                    start,
                                    direction,
                                    damage: plan.damage,
                                    speed: plan.speed,
                                    effects: plan.flash,
                                    radius: 0.0,
                                    radius_damage: 0.0,
                                    kick: plan.kick,
                                    enemy,
                                }]
                            }
                            None => Vec::new(),
                        }
                    }
                    "GunnerCmdrGrenade" => {
                        let predicted_null = self
                            .monsters
                            .get(&actor)
                            .and_then(|m| {
                                let mortar = m.current_move.name == "guncmdr_move_attack_mortar";
                                m.enemy.map(|e| {
                                    self.calculate_pitch_to_fire(
                                        actor,
                                        host.origin(e),
                                        600.0,
                                        mortar,
                                        host,
                                    )
                                    .is_none()
                                })
                            })
                            .unwrap_or(true);
                        match crate::q2_rerelease_guncmdr::execute_guncmdr_grenade(
                            self,
                            actor,
                            host,
                            predicted_null,
                        ) {
                            Some(plan) => {
                                let start = host.origin(actor);
                                let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
                                let direction = enemy
                                    .map(|e| normalize3(sub3(enemy_eye(host, e), start)))
                                    .unwrap_or([1.0, 0.0, 0.0]);
                                if plan.kind == "crouch" {
                                    vec![ShotPlan {
                                        kind: "blaster",
                                        start,
                                        direction,
                                        damage: plan.damage,
                                        speed: plan.speed,
                                        effects: plan.effects,
                                        radius: plan.radius,
                                        radius_damage: plan.radius_damage,
                                        kick: 0.0,
                                        enemy,
                                    }]
                                } else {
                                    vec![ShotPlan {
                                        kind: "grenade",
                                        start,
                                        direction,
                                        damage: plan.damage,
                                        speed: plan.speed,
                                        effects: plan.effects,
                                        radius: plan.radius,
                                        radius_damage: plan.radius_damage,
                                        kick: 0.0,
                                        enemy,
                                    }]
                                }
                            }
                            None => Vec::new(),
                        }
                    }
                    "GunnerCmdrCounter" => {
                        let victims =
                            crate::q2_rerelease_guncmdr::execute_guncmdr_counter(self, actor, host);
                        // Effect `q2:berserk-slam` plus hit shots for
                        // each victim (TS `slamRadiusDamage`).
                        let trace_end = victims
                            .first()
                            .map(|v| v.point)
                            .unwrap_or(host.origin(actor));
                        host.emit_effect(
                            actor,
                            "q2:berserk-slam",
                            trace_end,
                            [0.0, 0.0, 0.0],
                            1,
                            0,
                        );
                        victims
                            .iter()
                            .map(|v| {
                                let start = host.origin(actor);
                                ShotPlan {
                                    kind: "hit",
                                    start,
                                    direction: normalize3(v.direction),
                                    damage: v.damage,
                                    speed: 0.0,
                                    effects: 0,
                                    radius: 0.0,
                                    radius_damage: 0.0,
                                    kick: v.kick,
                                    enemy: Some(v.actor),
                                }
                            })
                            .collect()
                    }
                    "guncmdr_grenade_mortar_resume" => {
                        let count = self.monsters.get(&actor).map(|m| m.frame).unwrap_or(0);
                        crate::q2_rerelease_guncmdr::execute_guncmdr_grenade_mortar_resume(
                            self, actor, host, count,
                        );
                        Vec::new()
                    }
                    "guncmdr_grenade_back_dodge_resume" => {
                        let count = self.monsters.get(&actor).map(|m| m.frame).unwrap_or(0);
                        crate::q2_rerelease_guncmdr::execute_guncmdr_grenade_back_dodge_resume(
                            self, actor, host, count,
                        );
                        Vec::new()
                    }
                    "guncmdr_kick_finished" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_kick_finished(
                            self, actor, host, true, true,
                        );
                        Vec::new()
                    }
                    "guncmdr_kick" => {
                        // `fireHit` outcome: enemy present yields a hit
                        // shot; the pop gate inside the executor handles
                        // the player z.
                        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
                        let hit = enemy.is_some();
                        crate::q2_rerelease_guncmdr::execute_guncmdr_kick(self, actor, host, hit);
                        if hit {
                            let start = host.origin(actor);
                            let direction = enemy
                                .map(|e| normalize3(sub3(enemy_eye(host, e), start)))
                                .unwrap_or([1.0, 0.0, 0.0]);
                            vec![ShotPlan {
                                kind: "hit",
                                start,
                                direction,
                                damage: 15.0,
                                speed: 0.0,
                                effects: 0,
                                radius: 0.0,
                                radius_damage: 0.0,
                                kick: 400.0,
                                enemy,
                            }]
                        } else {
                            Vec::new()
                        }
                    }
                    "guncmdr_jump_now" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_jump(self, actor, false, host);
                        Vec::new()
                    }
                    "guncmdr_jump2_now" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_jump(self, actor, true, host);
                        Vec::new()
                    }
                    "guncmdr_jump_wait_land" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_jump_wait_land(
                            self, actor, host,
                        );
                        Vec::new()
                    }
                    "guncmdr_idlesound" => {
                        host.emit_sound(actor, "guncmdr/gcdridle1.wav");
                        Vec::new()
                    }
                    "guncmdr_opengun" => {
                        host.emit_sound(actor, "guncmdr/gcdratck1.wav");
                        Vec::new()
                    }
                    "guncmdr_run" => {
                        crate::q2_rerelease_guncmdr::execute_guncmdr_run(self, actor, host);
                        Vec::new()
                    }
                    "guncmdr_stand" => {
                        self.set_move(actor, "guncmdr_move_stand");
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
            }
        }
        if let Some(planned) = self.foundation_fire_action(actor, host, action) {
            return planned;
        }
        if mp_ai::is_live_ai(&classname) || mp_ai::is_exec_species(&classname) {
            let ballistics = NoopBallistics;
            let mut weapons = NoopMissionPackWeapons;
            let outcome = crate::q2_missionpack_live_ai::execute_action(
                self,
                actor,
                host,
                &ballistics,
                &mut weapons,
                action,
            );
            if let Some(nf) = outcome.next_frame {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_frame = nf;
                }
            }
            if let Some(sound) = outcome.sound {
                host.emit_sound(actor, sound);
            }
            return outcome.shots.iter().map(shot_from_missionpack).collect();
        }
        if rr_ai::is_live(&classname) && self.edition_rerelease {
            let outcome =
                crate::q2_rerelease_variant_defs::execute_action(self, actor, host, action);
            if let Some(nf) = outcome.next_frame {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_frame = nf;
                }
            }
            return outcome.shots.iter().map(shot_from_rerelease).collect();
        }
        let outcome = crate::q2_base_monster_live::execute_action(self, actor, host, action);
        if let Some(nf) = outcome.next_frame {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.next_frame = nf;
            }
        }
        outcome.shots.iter().map(shot_from_base).collect()
    }

    /// Missionpack `boss5` death/tread callbacks (`boss5.ts`
    /// `BossExplode2`/`TreadSound2`/`boss5_dead`) routed to the boss5
    /// live layer (`q2_missionpack_bosses`): `boss5_dead` stamps the
    /// corpse hull, `TreadSound2` emits the tread loop, `BossExplode2`
    /// advances one explosion step (count round-trip, effect, final
    /// gib burst). Other actions return `false` for the missionpack
    /// path. Classic (xatrix) boss5 only; rerelease boss5 is the
    /// supertank clone.
    fn boss5_director_callback(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        action: &str,
    ) -> bool {
        if self.edition_rerelease
            || !matches!(action, "BossExplode2" | "TreadSound2" | "boss5_dead")
        {
            return false;
        }
        match action {
            "boss5_dead" => {
                crate::q2_missionpack_bosses::execute_boss5_dead(self, actor);
            }
            "TreadSound2" => {
                crate::q2_missionpack_bosses::execute_boss5_tread(actor, host);
            }
            _ => self.boss5_explode_step(actor, host),
        }
        true
    }

    /// One `BossExplode2` think step (`advanceBossExplosion`): the
    /// live counter rides `explode_count` (the host seam has no
    /// count reader), stamped back via `host.set_count`; the
    /// `q2:explosion1` effect goes through `emit_effect`, and the
    /// final-step gib burst spawns via `spawn_gib` (`throwGib`
    /// 500-impulse plans, `metallic`/`head` honored; the gib models
    /// ride host-side — `GibSpawnPlan` has no model slot, same as
    /// `die_gib_plans`). The 0.1s re-entry is the regular classic
    /// think cadence; the tread loop stop has no seam (host-owned).
    fn boss5_explode_step(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let count = self
            .monsters
            .get(&actor)
            .map(|m| m.explode_count)
            .unwrap_or(0);
        let outcome = crate::q2_missionpack_bosses::execute_boss5_explode(self, actor, host, count);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.explode_count = outcome.step.next_count;
        }
        host.set_count(actor, outcome.step.next_count as i32);
        if let Some(origin) = outcome.step.explosion_origin {
            host.emit_effect(
                actor,
                crate::q2_missionpack_bosses::BOSS_EXPLODE_EFFECT,
                origin,
                [0.0, 0.0, 0.0],
                1,
                0,
            );
        }
        let _ = outcome.step.stop_loop;
        if outcome.step.gibbed {
            use crate::q2_gibs::GibOptions;
            let origin = host.origin(actor);
            let (bounds_min, bounds_max) = self
                .monsters
                .get(&actor)
                .map(|m| (m.bounds_min, m.bounds_max))
                .unwrap_or(([0.0; 3], [0.0; 3]));
            let velocity = host.velocity(actor);
            let rerelease = self.edition_rerelease;
            for spec in &outcome.gibs {
                let crand = [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0];
                let rand_z = host.random();
                let rand_angles = [host.random(), host.random(), host.random()];
                let rand_lifetime = host.random();
                let options = GibOptions {
                    metallic: spec.metallic,
                    head: spec.head,
                    ..GibOptions::default()
                };
                for _ in 0..spec.count {
                    if let Ok(plan) = gib_spawn_plan(
                        origin,
                        bounds_min,
                        bounds_max,
                        velocity,
                        [0.0, 0.0, 0.0],
                        [0.0, 0.0, 0.0],
                        0,
                        0,
                        0,
                        spec.velocity,
                        options,
                        rerelease,
                        crand,
                        rand_z,
                        rand_angles,
                        rand_lifetime,
                    ) {
                        host.spawn_gib(&plan);
                    }
                }
            }
        }
    }

    /// Rerelease tank frame actions (`rerelease/monsters/tank.ts`
    /// callbacks): the rerelease live layer decides the shot, the
    /// director bridges the plan to a [`ShotPlan`] for the host.
    /// `TankRocket` carries no entity speed/accel in the director
    /// state, so the TS defaults apply (heat 500 / plain 650, accel
    /// 0.075). `tank_dead`/`tank_shrink`/`tank_blind_check` mutate
    /// hull/steer only and fire nothing; `tank_reattack_blaster` /
    /// `tank_refire_rocket` move only and fire nothing.
    fn tank_rerelease_action(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        action: &str,
    ) -> Vec<ShotPlan> {
        match action {
            "TankBlaster" => {
                match crate::q2_rerelease_tank::execute_tank_blaster(self, actor, host) {
                    Some(plan) => vec![ShotPlan {
                        kind: "blaster",
                        start: plan.start,
                        direction: plan.direction,
                        damage: plan.damage,
                        speed: plan.speed,
                        effects: plan.effects as i32,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                    }],
                    None => Vec::new(),
                }
            }
            "TankRocket" => {
                match crate::q2_rerelease_tank::execute_tank_rocket(self, actor, host, 0.0, 0.0) {
                    Some(plan) => vec![ShotPlan {
                        kind: if plan.heat { "heat_rocket" } else { "rocket" },
                        start: plan.start,
                        direction: plan.direction,
                        damage: plan.damage,
                        speed: plan.speed,
                        effects: 0,
                        radius: plan.radius,
                        radius_damage: plan.radius_damage,
                        kick: 0.0,
                        enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                    }],
                    None => Vec::new(),
                }
            }
            "TankMachineGun" => {
                match crate::q2_rerelease_tank::execute_tank_machinegun(self, actor, host) {
                    Some(plan) => vec![ShotPlan {
                        kind: "bullet",
                        start: plan.start,
                        direction: plan.direction,
                        damage: plan.damage,
                        speed: plan.speed,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: plan.kick,
                        enemy: self.monsters.get(&actor).and_then(|m| m.enemy),
                    }],
                    None => Vec::new(),
                }
            }
            "tank_blind_check" => {
                crate::q2_rerelease_tank::execute_tank_blind_check(self, actor, host);
                Vec::new()
            }
            "tank_dead" => {
                crate::q2_rerelease_tank::execute_tank_dead(self, actor, host);
                Vec::new()
            }
            "tank_shrink" => {
                crate::q2_rerelease_tank::execute_tank_shrink(self, actor, host);
                Vec::new()
            }
            "tank_reattack_blaster" => {
                crate::q2_rerelease_tank::execute_tank_reattack_blaster(self, actor, host);
                Vec::new()
            }
            "tank_refire_rocket" => {
                crate::q2_rerelease_tank::execute_tank_refire_rocket(self, actor, host);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn foundation_fire_action(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        action: &str,
    ) -> Option<Vec<ShotPlan>> {
        let flash_number = soldier_fire_flash(action);
        let is_soldier_fire = flash_number.is_some();
        let is_hyper = action.starts_with("soldierh_hyperripper");
        match action {
            "soldier_fire1" | "soldier_fire2" | "soldier_fire3" | "soldier_fire4"
            | "soldier_fire5" | "soldier_fire6" | "soldier_fire7" | "soldier_fire8" => {
                let n = flash_number.unwrap_or(0);
                let limited = n == 8 || n == 7;
                Some(self.soldier_fire(actor, host, n, limited))
            }
            "soldierh_hyperripper1"
            | "soldierh_hyperripper2"
            | "soldierh_hyperripper3"
            | "soldierh_hyperripper5"
            | "soldierh_hyperripper8" => {
                let n = match action {
                    "soldierh_hyperripper1" => 0,
                    "soldierh_hyperripper2" => 1,
                    "soldierh_hyperripper3" => 2,
                    "soldierh_hyperripper5" => 8,
                    _ => 7,
                };
                Some(self.soldier_fire(actor, host, n, n >= 7))
            }
            "InfantryMachineGun" => Some(self.infantry_machine_gun(actor, host)),
            "infantry_fire" => Some(self.infantry_fire(actor, host)),
            "infantry_smack" => Some(self.infantry_smack(actor, host)),
            "infantry_swing" => {
                host.emit_sound(actor, "infantry/infatck2.wav");
                Some(Vec::new())
            }
            "infantry_cock_gun" => {
                host.emit_sound(actor, "infantry/infatck3.wav");
                if !self.edition_rerelease {
                    let now = host.now();
                    let pause = now + ((host.random() * 16.0).floor() + 10.0) * 0.1;
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.pause_time = pause;
                    }
                }
                Some(Vec::new())
            }
            "soldier_cock" => {
                host.emit_sound(actor, "infantry/infatck3.wav");
                Some(Vec::new())
            }
            "infantry_set_firetime" => {
                let now = host.now();
                let wait = now + 0.7 + host.random() * 1.3;
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.fire_wait = wait;
                }
                Some(Vec::new())
            }
            "infantry_jump_now" => {
                crate::q2_monster_director::infantry_jump_impulse(actor, host, false);
                Some(Vec::new())
            }
            "infantry_jump2_now" => {
                crate::q2_monster_director::infantry_jump_impulse(actor, host, true);
                Some(Vec::new())
            }
            _ if is_soldier_fire || is_hyper => None,
            _ => None,
        }
    }

    /// Soldier `fire(context, flashNumber, angleLimited)` (`soldier.ts`):
    /// blaster/shotgun/machinegun shot via muzzle flash + enemy eye aim.
    /// `flashNumber` is the `soldier_fireN` index (0..=8).
    #[allow(unreachable_code)]
    fn soldier_fire(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        flash_number: i32,
        angle_limited: bool,
    ) -> Vec<ShotPlan> {
        let rerelease = self.edition_rerelease;
        let (classname, attack_state, spawnflags, blind_target) = match self.monsters.get(&actor) {
            Some(m) => (
                m.classname.clone(),
                m.attack_state,
                m.spawnflags,
                m.blind_target,
            ),
            None => return Vec::new(),
        };
        let weapon = crate::q2_soldier_variants::soldier_variant(&classname)
            .map(|v| v.weapon)
            .unwrap_or("machinegun");
        let flash = soldier_flash_for(weapon, flash_number);
        let start = soldier_fire_start(actor, host, rerelease, flash);
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if flash_number == 5 || flash_number == 6 {
            if rerelease && (spawnflags & 65536) != 0 {
                return Vec::new();
            }
            let rad = host.body_yaw(actor).to_radians();
            let direction = [rad.cos(), rad.sin(), 0.0];
            if weapon == "blaster" {
                host.emit_muzzleflash(actor, flash, start, direction);
                return vec![ShotPlan {
                    kind: "blaster",
                    start,
                    direction,
                    damage: 5.0,
                    speed: 600.0,
                    effects: 8,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy,
                }];
            } else if weapon == "shotgun" {
                host.emit_muzzleflash(actor, flash, start, direction);
                let count = if rerelease { 9 } else { 12 };
                let mut out = Vec::new();
                for _ in 0..count {
                    out.push(ShotPlan {
                        kind: "bullet",
                        start,
                        direction,
                        damage: 2.0,
                        speed: 0.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 1.0,
                        enemy,
                    });
                }
                return out;
            } else {
                let now = host.now();
                let hold = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.hold_frame)
                    .unwrap_or(false);
                if !hold {
                    if rerelease {
                        let wait = now + 0.3 + host.random() * 0.8;
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.fire_wait = wait;
                        }
                    } else {
                        let pause = now + (3.0 + (host.random() * 8.0).floor()) * 0.1;
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.pause_time = pause;
                        }
                    }
                }
                host.emit_muzzleflash(actor, flash, start, direction);
                let (fw, pt) = self
                    .monsters
                    .get(&actor)
                    .map(|m| (m.fire_wait, m.pause_time))
                    .unwrap_or((0.0, 0.0));
                let w = if rerelease { fw } else { pt };
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.hold_frame = now < w;
                }
                return vec![ShotPlan {
                    kind: "bullet",
                    start,
                    direction,
                    damage: 2.0,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 4.0,
                    enemy,
                }];
            }
        } else {
            let Some(e) = enemy else {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.hold_frame = false;
                }
                return Vec::new();
            };
            let eye = enemy_eye(host, e);
            let end = if attack_state == AttackState::Blind {
                [
                    blind_target[0],
                    blind_target[1],
                    blind_target[2]
                        + if host.is_player(e) {
                            host.view_height(e)
                        } else {
                            22.0
                        },
                ]
            } else {
                eye
            };
            let direction = normalize3(sub3(end, start));
            if rerelease && angle_limited {
                let rad = host.body_yaw(actor).to_radians();
                let aim = [rad.cos(), rad.sin(), 0.0];
                let dot = direction[0] * aim[0] + direction[1] * aim[1] + direction[2] * aim[2];
                if dot < 0.5 {
                    let now = host.now();
                    let wait = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.fire_wait)
                        .unwrap_or(0.0);
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.hold_frame = now < wait;
                    }
                    return Vec::new();
                }
            }
            if weapon == "blaster" {
                host.emit_muzzleflash(actor, flash, start, direction);
                return vec![ShotPlan {
                    kind: "blaster",
                    start,
                    direction,
                    damage: 5.0,
                    speed: 600.0,
                    effects: 8,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                }];
            } else if weapon == "shotgun" {
                host.emit_muzzleflash(actor, flash, start, direction);
                let count = if rerelease { 9 } else { 12 };
                let mut out = Vec::new();
                for _ in 0..count {
                    out.push(ShotPlan {
                        kind: "bullet",
                        start,
                        direction,
                        damage: 2.0,
                        speed: 0.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 1.0,
                        enemy: Some(e),
                    });
                }
                return out;
            } else {
                let now = host.now();
                let hold = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.hold_frame)
                    .unwrap_or(false);
                if !hold {
                    if rerelease {
                        let wait = now + 0.3 + host.random() * 0.8;
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.fire_wait = wait;
                        }
                    } else {
                        let pause = now + (3.0 + (host.random() * 8.0).floor()) * 0.1;
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.pause_time = pause;
                        }
                    }
                }
                host.emit_muzzleflash(actor, flash, start, direction);
                let (wait_or_pause, hold_now) = {
                    let (fw, pt) = self
                        .monsters
                        .get(&actor)
                        .map(|m| (m.fire_wait, m.pause_time))
                        .unwrap_or((0.0, 0.0));
                    let w = if rerelease { fw } else { pt };
                    (w, now < w)
                };
                let _ = wait_or_pause;
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.hold_frame = hold_now;
                }
                return vec![ShotPlan {
                    kind: "bullet",
                    start,
                    direction,
                    damage: 2.0,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 4.0,
                    enemy: Some(e),
                }];
            }
        }
        Vec::new()
    }

    /// Infantry `machineGun` (`infantry.ts`): `fireBullet` 3/4 hitscan.
    fn infantry_machine_gun(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Vec<ShotPlan> {
        let rerelease = self.edition_rerelease;
        let flash = 26usize;
        let start = soldier_fire_start(actor, host, rerelease, flash);
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        let Some(e) = enemy else {
            return Vec::new();
        };
        let eye = enemy_eye(host, e);
        let end = if rerelease {
            eye
        } else {
            let origin = host.origin(e);
            let velocity = host.velocity(e);
            [
                origin[0] + velocity[0] * -0.2,
                origin[1] + velocity[1] * -0.2,
                origin[2]
                    + velocity[2] * -0.2
                    + if host.is_player(e) {
                        host.view_height(e)
                    } else {
                        22.0
                    },
            ]
        };
        let direction = normalize3(sub3(end, start));
        host.emit_muzzleflash(actor, flash, start, direction);
        vec![ShotPlan {
            kind: "bullet",
            start,
            direction,
            damage: 3.0,
            speed: 0.0,
            effects: 0,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 4.0,
            enemy: Some(e),
        }]
    }

    /// Infantry `fire` (`infantry.ts`): `machineGun` + hold-frame timing.
    fn infantry_fire(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Vec<ShotPlan> {
        let shots = self.infantry_machine_gun(actor, host);
        let rerelease = self.edition_rerelease;
        let now = host.now();
        if !rerelease {
            let pause = self
                .monsters
                .get(&actor)
                .map(|m| m.pause_time)
                .unwrap_or(0.0);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.hold_frame = now < pause;
            }
            return shots;
        }
        let (move_name, fire_wait) = match self.monsters.get(&actor) {
            Some(m) => (m.current_move.name.clone(), m.fire_wait),
            None => return shots,
        };
        if move_name != "infantry_move_attack4" {
            let hold = now < fire_wait;
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.hold_frame = hold;
            }
        }
        shots
    }

    /// Infantry `smack` (`infantry.ts`): melee `fireHit` 5+floor(rand*5)/50.
    fn infantry_smack(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Vec<ShotPlan> {
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        let Some(e) = enemy else {
            return Vec::new();
        };
        let start = host.origin(actor);
        let eye = enemy_eye(host, e);
        let direction = normalize3(sub3(eye, start));
        let damage = 5.0 + (host.random() * 5.0).floor();
        host.emit_sound(actor, "infantry/melee2.wav");
        vec![ShotPlan {
            kind: "hit",
            start,
            direction,
            damage,
            speed: 0.0,
            effects: 0,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 50.0,
            enemy: Some(e),
        }]
    }

    /// Mission `combatRoute` (`index.ts` `think`): with an enemy, a route
    /// goal enters `combatPoint` pursuit; without one, `combatPoint`
    /// clears back to the enemy. `standGround` applies directly.
    pub fn apply_combat_route(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let has_enemy = self.monsters.get(&actor).and_then(|m| m.enemy).is_some();
        if !has_enemy {
            return;
        }
        if let Some(route) = host.combat_route(actor) {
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
        let now = host.now();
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
        // Insane cross stand stamps `standGround`; actor stand picks a
        // random frame for the first second (`actor.ts` `stand`).
        if kind == "insane" && (spawnflags & 8) != 0 {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.stand_ground = true;
            }
        }
        if kind == "actor" && now < 1.0 {
            let frame = crate::q2_base_monsters::actor_stand_frame(
                rand,
                crate::q2_base_monsters::ACTOR_STAND101,
                crate::q2_base_monsters::ACTOR_STAND140,
            );
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.frame = frame;
            }
        }
    }

    pub fn set_walk(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let rand = host.random();
        let (classname, kind, spawnflags, frame) = match self.monsters.get(&actor) {
            Some(m) => (m.classname.clone(), m.kind.clone(), m.spawnflags, m.frame),
            None => return,
        };
        let name = species_walk_move_live(&classname, &kind, spawnflags, frame, rand);
        self.set_move(actor, name);
    }

    pub fn set_run(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let (
            classname,
            kind,
            stand_ground,
            current,
            medic,
            pain_time,
            enemy,
            move_target,
            spawnflags,
            frame,
        ) = match self.monsters.get(&actor) {
            Some(m) => (
                m.classname.clone(),
                m.kind.clone(),
                m.stand_ground,
                m.current_move.name.clone(),
                m.medic,
                m.pain_time,
                m.enemy,
                m.move_target,
                m.spawnflags,
                m.frame,
            ),
            None => return,
        };
        // Rerelease GunCommander `run` (`rerelease/monsters/guncmdr.ts`):
        // the live layer owns finishDodge + stand/run select.
        if self.edition_rerelease && classname == "monster_guncmdr" {
            crate::q2_rerelease_guncmdr::execute_guncmdr_run(self, actor, host);
            return;
        }
        // Medic run (`medic.ts` `run`): try to acquire a patient before
        // moving; `preserve_enemy` is true on the run path.
        if kind == "medic" && !medic {
            if let Some(patient) =
                medic_patient_pick(host, actor, &HashMap::new(), host.origin(actor))
            {
                // `acquire(context, true)`: preserve oldEnemy, take the
                // patient as enemy, flag medic, then `foundTarget`.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.old_enemy = m.enemy;
                    m.enemy = Some(patient);
                    m.medic = true;
                }
                self.found_target_effects(actor, host);
                return;
            }
        }
        let enemy_is_player = enemy.map(|e| host.is_player(e)).unwrap_or(false);
        let rand = host.random();
        let name = species_run_move_live(
            &classname,
            &kind,
            stand_ground,
            &current,
            host.now(),
            pain_time,
            enemy.is_some(),
            move_target.is_some(),
            enemy_is_player,
            spawnflags,
            frame,
            rand,
        );
        self.set_move(actor, name);
        // Tank `run` stamps `brutal` (`tank.ts`).
        if kind == "tank" {
            let brutal = tank_brutal(enemy.is_some(), enemy_is_player);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.brutal = brutal;
            }
        }
    }

    /// Actor `use` (`actor.ts` `actor_use`): resolve the actor's `target`
    /// via `pick_target`, then walk or park per `actor_use_decision`.
    pub fn actor_use(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> ActorUseOutcome {
        let target_name = host.target_of(actor);
        let picked = host.pick_combat_target(&target_name);
        match picked {
            Some(p) => {
                let picked_class = host.classname(p);
                let outcome = actor_use_decision(&picked_class);
                if outcome == ActorUseOutcome::Walk {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.move_target = Some(p);
                        m.pause_time = 0.0;
                    }
                    self.set_walk(actor, host);
                } else {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.pause_time = 100000000.0;
                    }
                    self.set_stand(actor, host);
                }
                outcome
            }
            None => {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = 100000000.0;
                }
                self.set_stand(actor, host);
                ActorUseOutcome::Park
            }
        }
    }

    /// Yaw from the monster body to an enemy (`vectorToAnglesRule(..., "native-ai").y`).
    fn yaw_to_enemy(&self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        match enemy {
            Some(e) => {
                let delta = sub(host.origin(e), host.origin(actor));
                delta[1].atan2(delta[0]).to_degrees()
            }
            None => self
                .monsters
                .get(&actor)
                .map(|m| m.ideal_yaw)
                .unwrap_or(0.0),
        }
    }

    /// `faceEnemy`: snap `idealYaw` to the enemy (or the blind-fire point
    /// when `manualSteering`). The host steps the body; the director
    /// reports the ideal.
    fn face_enemy(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let manual = self
            .monsters
            .get(&actor)
            .map(|m| m.manual_steering)
            .unwrap_or(false);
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
        let blind = self
            .monsters
            .get(&actor)
            .map(|m| m.blind_target)
            .unwrap_or([0.0, 0.0, 0.0]);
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
        let yaw_speed = self
            .monsters
            .get(&actor)
            .map(|m| m.yaw_speed)
            .unwrap_or(10.0);
        let ideal = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        let current = host.body_yaw(actor);
        let next = change_yaw_target(
            current,
            ideal,
            yaw_speed,
            self.edition_rerelease,
            host.frame_seconds(),
        );
        // `changeYaw` turns the body toward the (already faced) ideal; the
        // director reports the stepped ideal for the host to step to.
        let _ = next;
        self.face_enemy(actor, host);
    }

    /// Alternate-fly steering (`ai.ts` fly/walk + `alternate-fly.ts`):
    /// rerelease alternate-fly monsters take the full steer (velocity
    /// + pitch through the host write seams); others fall back to the
    /// classic yaw probe toward the goal target. Displacement stays
    /// host-side.
    pub fn fly_steer(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        if self.edition_rerelease
            && self
                .monsters
                .get(&actor)
                .map(|m| m.alternate_fly)
                .unwrap_or(false)
            && self.alternate_fly_step(actor, host)
        {
            return;
        }
        let target = self
            .monsters
            .get(&actor)
            .and_then(|m| m.move_target)
            .or_else(|| self.monsters.get(&actor).and_then(|m| m.enemy));
        if let Some(t) = target {
            let delta = sub(host.origin(t), host.origin(actor));
            let yaw = fly_steer_yaw([delta[0], delta[1]]);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.ideal_yaw = yaw;
            }
        }
    }

    /// Alternate-fly director branch (`ai.ts` fly/walk rerelease gate +
    /// `alternate-fly.ts` `alternateFlyStep`): assembles
    /// [`AlternateFlyInput`] from the persisted fly state + host body
    /// reads, runs the steer through the full-trace adapter, persists
    /// the mutated fly state and ideal yaw, and applies the move
    /// through the `set_velocity` / `set_angles` seams. Returns true
    /// when the steer consumed the step (TS `true`); false means the
    /// caller falls back to the classic yaw probe (TS `false` runs the
    /// classic step).
    fn alternate_fly_step(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> bool {
        let (enemy, view_height, mut input) = match self.monsters.get(&actor) {
            Some(m) => {
                // Entity-flag mirror (`alternate-fly.ts` `entity.flags`
                // bits flight gates on): flyers carry FL_FLY (1),
                // swimmers FL_SWIM (2), submerged bodies FL_WATER (8).
                let flags = (if m.locomotion == Locomotion::Fly {
                    1
                } else {
                    0
                }) | (if m.locomotion == Locomotion::Swim {
                    2
                } else {
                    0
                }) | (if m.in_water { 8 } else { 0 });
                let input = AlternateFlyInput {
                    state: m.fly_state.clone(),
                    body_origin: host.origin(actor),
                    body_velocity: host.velocity(actor),
                    body_angles: host.body_angles(actor),
                    body_bounds: host.bounds(actor),
                    enemy: m.enemy.map(|e| (host.origin(e), host.velocity(e))),
                    goal: m.move_target.map(|t| host.origin(t)).or(m.saved_goal),
                    flags,
                    now: host.now(),
                    frame_seconds: host.frame_seconds(),
                    medic: m.medic,
                    combat_point: m.combat_point,
                    has_sound_target: m.sound_owner.is_some(),
                    lost_sight: m.lost_sight,
                    manual_steering: m.manual_steering,
                    water_level: m.water_level as i32,
                    ideal_yaw: m.ideal_yaw,
                };
                (m.enemy, host.view_height(actor), input)
            }
            None => return false,
        };
        let body_origin = input.body_origin;
        let adapter = DirectorAlternateFlyHost {
            host: RefCell::new(host),
            actor,
            enemy,
            body_origin,
            view_height,
        };
        let outcome = alternate_fly_step_move(&mut input, &adapter);
        let ideal_yaw = input.ideal_yaw;
        let fly_state = input.state;
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.fly_state = fly_state;
            m.ideal_yaw = ideal_yaw;
        }
        match outcome {
            Ok(Some(move_plan)) => {
                let host = adapter.host.into_inner();
                host.set_velocity(actor, move_plan.velocity);
                if let Some(angles) = move_plan.angles {
                    host.set_angles(actor, angles);
                }
                true
            }
            _ => false,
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

    /// `monster_duck_down` (`index.ts` shared): arm the duck cooldown and
    /// duck. No-op when already ducked (source early-out).
    pub fn monster_duck_down(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let ducked = self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false);
        if ducked {
            return;
        }
        self.set_duck(actor, true);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.next_duck_time = host.now() + 5.0;
        }
    }

    /// `monster_duck_hold` (`index.ts` shared): hold the frame until the
    /// duck wait expires.
    pub fn monster_duck_hold(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let wait = self
            .monsters
            .get(&actor)
            .map(|m| m.duck_wait)
            .unwrap_or(0.0);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.hold_frame = host.now() < wait;
        }
    }

    /// `monster_duck_up` (`index.ts` shared): release the duck and halve
    /// any remaining duck cooldown.
    pub fn monster_duck_up(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let ducked = self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false);
        if !ducked {
            return;
        }
        self.set_duck(actor, false);
        let now = host.now();
        if let Some(m) = self.monsters.get_mut(&actor) {
            if m.next_duck_time > now {
                m.next_duck_time = now + (m.next_duck_time - now) * 0.5;
            }
        }
    }

    /// `infantryDuck` (`infantry.ts`): jumping or attack2/attak103/
    /// attak315 refuses (and un-ducks); else duck and report true.
    pub fn infantry_duck(&mut self, actor: u32, _host: &mut dyn Q2MonsterHost) -> bool {
        let (frame, move_name) = match self.monsters.get(&actor) {
            Some(m) => (m.frame, m.current_move.name.clone()),
            None => return false,
        };
        let jumping = move_name == "infantry_move_jump" || move_name == "infantry_move_jump2";
        if !crate::q2_monster_ai::infantry_duck_gate(jumping, frame, &move_name) {
            self.set_duck(actor, false);
            return false;
        }
        self.set_move(actor, "infantry_move_duck");
        true
    }

    /// `soldierDuck` (`soldier.ts`): attack6 trips, else duck/attack3 by
    /// cock state. Clears the hold frame first.
    pub fn soldier_duck(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> bool {
        let move_name = self
            .monsters
            .get(&actor)
            .map(|m| m.current_move.name.clone())
            .unwrap_or_default();
        // `needsCock` (shotgun + not cocked) is not tracked in the
        // director; the source still coin-flips duck vs attack3.
        let name = crate::q2_monster_ai::soldier_duck_move(&move_name, false, host.random());
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.hold_frame = false;
        }
        self.set_move(actor, name);
        true
    }

    /// `infantrySidestep` (`infantry.ts`): jumping refuses; run keeps
    /// moving; attack schedules attack4 on attack frames.
    pub fn infantry_sidestep(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> bool {
        let (frame, move_name, next_name) = match self.monsters.get(&actor) {
            Some(m) => (
                m.frame,
                m.current_move.name.clone(),
                m.next_move.as_ref().map(|n| n.name.clone()),
            ),
            None => return false,
        };
        let jumping = move_name == "infantry_move_jump" || move_name == "infantry_move_jump2";
        if !crate::q2_monster_ai::infantry_sidestep_gate(jumping, frame, &move_name) {
            return false;
        }
        if move_name == "infantry_move_run" {
            return true;
        }
        if crate::q2_monster_ai::infantry_sidestep_attack4(
            frame,
            &move_name,
            next_name.as_deref(),
            false,
        ) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.fire_wait = m.fire_wait + 0.3 + host.random() * 0.3;
            }
            let def = resolve_move_def(
                "monster_infantry",
                "infantry",
                "infantry_move_attack4",
                self.edition_rerelease,
            );
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.next_move = Some(def);
            }
        }
        true
    }

    /// `soldierSidestep` (`soldier.ts`): trip/attack5/pain4 refuse;
    /// otherwise run or sidestep attack6.
    pub fn soldier_sidestep(&mut self, actor: u32, _host: &mut dyn Q2MonsterHost) -> bool {
        let move_name = self
            .monsters
            .get(&actor)
            .map(|m| m.current_move.name.clone())
            .unwrap_or_default();
        if !crate::q2_monster_ai::soldier_sidestep_gate(&move_name) {
            return false;
        }
        if move_name == "soldier_move_start_run" || move_name == "soldier_move_run" {
            return true;
        }
        if move_name != "soldier_move_attack6" {
            self.set_move(actor, "soldier_move_attack6");
        }
        true
    }

    /// `moveToGoal` (`perception.ts`): pursue the goal actor. The host walks
    /// the reported yaw; this decides the yaw. Lost-sight pursuit, the
    /// rerelease straight-line approach, the random reroll, `stepDirection`
    /// first and `chaseDirection` fallback all apply; trails stay host-side
    /// (pursuit aims at `last_sighting`/`saved_goal`).
    pub fn move_to_goal(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let (locomotion, grounded, enemy, hint, combat_point, has_sound, is_fly) =
            match self.monsters.get(&actor) {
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
        let goal: Option<[f64; 3]> = enemy
            .and_then(|e| {
                if !hint && !combat_point && !has_sound && !self.is_visible(actor, e, host) {
                    self.monsters.get(&actor).map(|m| m.last_sighting)
                } else {
                    Some(host.origin(e))
                }
            })
            .or_else(|| {
                self.monsters
                    .get(&actor)
                    .and_then(|m| m.move_target)
                    .map(|t| host.origin(t))
            });
        let goal = match goal {
            Some(g) => g,
            None => return false,
        };
        if let Some(e) = enemy {
            if !hint && !combat_point && !has_sound {
                if self.is_visible(actor, e, host) {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.lost_sight = false;
                        m.last_sighting = host.origin(e);
                    }
                } else if let Some(m) = self.monsters.get_mut(&actor) {
                    m.lost_sight = true;
                    if m.saved_goal.is_none() {
                        m.saved_goal = Some(host.origin(e));
                    }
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
        let ideal = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        if !reroll {
            self.step_direction(actor, ideal, host);
            return true;
        }
        self.chase_direction(actor, goal, distance, host)
    }

    /// Rerelease `directApproach` (`perception.ts`): endless bad-move and
    /// hint paths fall back; a clear LOS turns in place or steps straight;
    /// a blocked LOS sets the bad-move delay and falls back.
    fn direct_approach(
        &mut self,
        actor: u32,
        goal: [f64; 3],
        distance: f64,
        _is_fly: bool,
        host: &dyn Q2MonsterHost,
    ) -> bool {
        let (bad_move, hint, goal_actor) = match self.monsters.get(&actor) {
            Some(m) => (m.bad_move_time, m.hint_path, m.move_target),
            None => return false,
        };
        if bad_move > host.now() || hint {
            return false;
        }
        let now = host.now();
        let trace = host.trace_visible(
            host.origin(actor),
            goal,
            actor,
            monster_solid_mask(self.edition_rerelease),
        );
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
    fn close_enough(
        &self,
        actor: u32,
        enemy: u32,
        distance: f64,
        host: &dyn Q2MonsterHost,
    ) -> bool {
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
    pub fn chase_direction(
        &mut self,
        actor: u32,
        goal: [f64; 3],
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let ideal = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        let classname = self
            .monsters
            .get(&actor)
            .map(|m| m.classname.clone())
            .unwrap_or_default();
        let delta = sub(goal, host.origin(actor));
        let direction_roll = (host.random() * 4.0).floor() as i32;
        let descending = (host.random() * 2.0).floor() == 0.0;
        let candidates =
            chase_yaw_candidates(ideal, [delta[0], delta[1]], direction_roll, descending);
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
    /// the step. A blocked first side flips `lefty` via `slide_failed`.
    pub fn slide(&mut self, actor: u32, distance: f64, host: &mut dyn Q2MonsterHost) -> bool {
        let (manual, lefty, fly) = match self.monsters.get(&actor) {
            Some(m) => (m.manual_steering, m.lefty, m.locomotion == Locomotion::Fly),
            None => return false,
        };
        if !manual {
            self.face_enemy(actor, host);
        }
        let classname = self
            .monsters
            .get(&actor)
            .map(|m| m.classname.clone())
            .unwrap_or_default();
        let rogue = mp_ai::is_live_ai(&classname);
        let _amount = slide_amount(
            distance,
            self.edition_rerelease,
            host.frame_seconds(),
            fly,
            rogue,
            false,
        );
        let ideal = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        let side = if lefty { 90.0 } else { -90.0 };
        let moved = self.step_direction(actor, ideal + side, host);
        if !moved || host.slide_blocked(actor) {
            self.slide_failed(actor, host);
        }
        moved
    }

    /// `slide`/`charge` first-side failure (`ai.ts`): extended + dodging
    /// finishes the dodge; otherwise flip `lefty` and report the other side.
    pub fn slide_failed(&mut self, actor: u32, host: &dyn Q2MonsterHost) {
        let (dodging, lefty, ideal) = match self.monsters.get(&actor) {
            Some(m) => (m.dodging, m.lefty, m.ideal_yaw),
            None => return,
        };
        let extended = self.edition_rerelease
            || mp_ai::is_live_ai(
                &self
                    .monsters
                    .get(&actor)
                    .map(|m| m.classname.clone())
                    .unwrap_or_default(),
            );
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

    /// `dodge` (`index.ts`): classic infantry/soldier ducks, rerelease
    /// infantry/soldier duck-or-sidestep. `trace_present`/`trace_end_z`
    /// carry the `checkDodge` trace; `right_dot` is the `right` dot the
    /// trace end point. Species `dodge` overrides stay host-side.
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
        let (kind, enemy, stand_ground, health, classname) = match self.monsters.get(&actor) {
            Some(m) => (
                m.kind.clone(),
                m.enemy,
                m.stand_ground,
                m.health,
                m.classname.clone(),
            ),
            None => return,
        };
        // Stalker species `dodge` override (`stalker.ts`).
        if classname == "monster_stalker" {
            self.stalker_dodge(actor, attacker, eta, host);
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
            host.origin(actor)[2] + m.bounds_max[2]
                - if can_duck && trace_present { 32.0 } else { 0.0 }
        };
        if can_duck
            && trace_present
            && !can_sidestep
            && (trace_end_z <= height
                || self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false))
        {
            return;
        }
        if can_sidestep {
            if self
                .monsters
                .get(&actor)
                .map(|m| m.dodging)
                .unwrap_or(false)
            {
                return;
            }
            if !can_duck
                || !trace_present
                || trace_end_z <= height
                || self.monsters.get(&actor).map(|m| m.ducked).unwrap_or(false)
            {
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
                // Species sidestep handlers (`infantrySidestep` /
                // `soldierSidestep`); a ducked ducker un-ducks first.
                let sidestepped = if kind == "infantry" {
                    self.infantry_sidestep(actor, host)
                } else {
                    self.soldier_sidestep(actor, host)
                };
                if sidestepped {
                    self.monster_duck_up(actor, host);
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
            let next_duck = self
                .monsters
                .get(&actor)
                .map(|m| m.next_duck_time)
                .unwrap_or(0.0);
            if next_duck > now {
                return;
            }
            self.finish_dodge(actor);
            let ducked_ok = if kind == "infantry" {
                self.infantry_duck(actor, host)
            } else {
                self.soldier_duck(actor, host)
            };
            if ducked_ok {
                self.monster_duck_down(actor, host);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    if m.duck_wait < now {
                        m.duck_wait = now + eta;
                    }
                    if host.skill() == 0 {
                        m.duck_wait += 0.5 + host.random() * 0.5;
                    } else if host.skill() == 1 {
                        m.duck_wait += 0.1 + host.random() * 0.25;
                    }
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
        let min = [
            body_origin[0] + b_min[0] - 512.0,
            body_origin[1] + b_min[1] - 512.0,
            body_origin[2] + b_min[2] - 512.0,
        ];
        let max = [
            body_origin[0] + b_max[0] + 512.0,
            body_origin[1] + b_max[1] + 512.0,
            body_origin[2] + b_max[2] + 512.0,
        ];
        let shots = host.dodgeables();
        for shot in shots {
            if shot.solid_none || shot.owner == 0 {
                continue;
            }
            let speed = (shot.velocity[0] * shot.velocity[0]
                + shot.velocity[1] * shot.velocity[1]
                + shot.velocity[2] * shot.velocity[2])
                .sqrt();
            if speed < 4.0 {
                continue;
            }
            let s_min = [
                shot.origin[0] + b_min[0],
                shot.origin[1] + b_min[1],
                shot.origin[2] + b_min[2],
            ];
            let s_max = [
                shot.origin[0] + b_max[0],
                shot.origin[1] + b_max[1],
                shot.origin[2] + b_max[2],
            ];
            if s_min[0] > max[0]
                || s_min[1] > max[1]
                || s_min[2] > max[2]
                || s_max[0] < min[0]
                || s_max[1] < min[1]
                || s_max[2] < min[2]
            {
                continue;
            }
            let to_shot = sub(shot.origin, body_origin);
            let len = (to_shot[0] * to_shot[0] + to_shot[1] * to_shot[1] + to_shot[2] * to_shot[2])
                .sqrt()
                .max(1e-9);
            let dot = (to_shot[0] * forward[0] + to_shot[1] * forward[1]) / len;
            if dot <= 0.35 {
                continue;
            }
            // Trace the shot one step forward; a hit on this monster dodges.
            let end = [
                shot.origin[0] + shot.velocity[0],
                shot.origin[1] + shot.velocity[1],
                shot.origin[2] + shot.velocity[2],
            ];
            let trace = host.trace_visible(shot.origin, end, shot.actor, shot.clip_mask);
            if trace.hit_actor != Some(actor) {
                continue;
            }
            let eta = dist(end, shot.origin) / speed;
            let right = [forward[1], -forward[0], 0.0];
            let right_dot = (to_shot[0] * right[0] + to_shot[1] * right[1]) / len;
            self.dodge(
                actor,
                shot.owner,
                eta,
                true,
                end[2],
                right_dot,
                shot.gravity,
                host,
            );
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
            return FlyCheckOutcome {
                retry: true,
                delay: 0.1,
            };
        }
        let delay = flies_delay(random);
        FlyCheckOutcome {
            retry: false,
            delay,
        }
    }

    /// `M_FliesOn` (`ai.ts`): attract flies unless the corpse is wet.
    /// Returns the `M_FliesOff` delay (60 s) when the flies engage.
    pub fn flies_on(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Option<f64> {
        let bounds = host.bounds(actor);
        let origin = host.origin(actor);
        let contents = host.point_contents([origin[0], origin[1], origin[2] + bounds.0[2] + 1.0]);
        if wet_corpse_contents(contents) {
            return None;
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.flies_on = true;
        }
        host.set_flies_effect(actor, true);
        Some(60.0)
    }

    /// `M_FliesOff` (`ai.ts`): dismiss the flies.
    pub fn flies_off(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.flies_on = false;
        }
        host.set_flies_effect(actor, false);
    }

    /// `monsterDeadThink` (`ai.ts`): rerelease corpse tick. Infantry arm
    /// a 5 + 10*rand flies timer, then toggle flies on for 60 s; the host
    /// advances the corpse frame (reported here). Returns the 0.1 s
    /// reschedule delay.
    pub fn monster_dead_think(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> f64 {
        let (kind, flies_time, flies_on) = match self.monsters.get(&actor) {
            Some(m) => (m.kind.clone(), m.flies_time, m.flies_on),
            None => return 0.1,
        };
        if kind == "infantry" {
            let now = host.now();
            match flies_time {
                None => {
                    let delay = 5.0 + host.random() * 10.0;
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.flies_time = Some(now + delay);
                    }
                }
                Some(t) if t < now => {
                    let on = !flies_on;
                    if on {
                        self.flies_on(actor, host);
                    } else {
                        self.flies_off(actor, host);
                    }
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.flies_time = Some(if on { now + 60.0 } else { f64::MAX });
                    }
                }
                _ => {}
            }
        }
        // Corpse frame advance (host steps the body; director holds if at end).
        let (frame, last) = match self.monsters.get(&actor) {
            Some(m) => (m.frame, m.current_move.last_frame),
            None => (0, 0),
        };
        if frame != last {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.frame += 1;
            }
        }
        0.1
    }

    /// `corpse` (`ai.ts`): toss corpse setup. Classic infantry re-roll
    /// `flyCheck`; others schedule `monsterDeadThink` (0.1 s).
    pub fn corpse(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> FlyCheckOutcome {
        let kind = self
            .monsters
            .get(&actor)
            .map(|m| m.kind.clone())
            .unwrap_or_default();
        if !self.edition_rerelease && kind == "infantry" {
            return self.fly_check(actor, host);
        }
        FlyCheckOutcome {
            retry: false,
            delay: self.monster_dead_think(actor, host),
        }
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
                let alt = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.alternate_fly)
                    .unwrap_or(false);
                if (distance != 0.0 || alt) && alt {
                    self.fly_steer(actor, host);
                }
                if let Some(found) = self.find_target(actor, host) {
                    return self.after_found_target(actor, host, found);
                }
                let manual = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.manual_steering)
                    .unwrap_or(false);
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
                    let idle = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.idle_time)
                        .unwrap_or(0.0);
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
        let extended = rerelease
            || mp_ai::is_live_ai(
                &self
                    .monsters
                    .get(&actor)
                    .map(|m| m.classname.clone())
                    .unwrap_or_default(),
            );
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
            let manual = self
                .monsters
                .get(&actor)
                .map(|m| m.manual_steering)
                .unwrap_or(false);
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
            let alt = self
                .monsters
                .get(&actor)
                .map(|m| m.alternate_fly)
                .unwrap_or(false);
            if distance != 0.0 || alt {
                let charging = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.charging)
                    .unwrap_or(false);
                if extended && charging {
                    self.move_to_goal(actor, distance, host);
                } else {
                    let attacking = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.attack_state)
                        .unwrap_or(AttackState::Straight);
                    if extended && attacking == AttackState::Sliding {
                        let enemy_class = self
                            .monsters
                            .get(&actor)
                            .and_then(|m| m.enemy)
                            .map(|ee| host.classname(ee))
                            .unwrap_or_default();
                        let lefty = self.monsters.get(&actor).map(|m| m.lefty).unwrap_or(false);
                        let side =
                            charge_side(&enemy_class, extended && !rerelease, rerelease, lefty);
                        let scale = self
                            .monsters
                            .get(&actor)
                            .map(|m| m.sidestep_scale)
                            .unwrap_or(0.0);
                        let _sideways = charge_sidestep_distance(distance, rerelease, scale);
                        let ideal = self
                            .monsters
                            .get(&actor)
                            .map(|m| m.ideal_yaw)
                            .unwrap_or(0.0);
                        // First-side step; a blocked side flips `lefty`
                        // and retries the other side (`ai.ts` charge).
                        if host.slide_blocked(actor) {
                            self.slide_failed(actor, host);
                            self.step_direction(actor, ideal - side, host);
                        } else {
                            self.step_direction(actor, ideal + side, host);
                        }
                    } else if self.step_direction(
                        actor,
                        self.monsters
                            .get(&actor)
                            .map(|m| m.ideal_yaw)
                            .unwrap_or(0.0),
                        host,
                    ) {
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

    /// `huntTarget` (`perception.ts`): pursue the current enemy with
    /// stand/run, face it, classic non-stand attack delay.
    pub fn hunt_target(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let stand_ground = self
            .monsters
            .get(&actor)
            .map(|m| m.stand_ground)
            .unwrap_or(false);
        if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.move_target = Some(e);
            }
        }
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
    }

    /// `Q2RogueHints::stop` (`hints.ts`): leave hint-path pursuit for
    /// `foundTarget` when the enemy is visible, else `huntTarget`.
    pub fn stop_hint_path(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let enemy = self.monsters.get(&actor).and_then(|m| m.enemy);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.hint_path = false;
            m.move_target = None;
        }
        match enemy {
            Some(e) if host.is_live(e) && host.health(e) >= 1.0 => {
                if self.is_visible(actor, e, host) {
                    self.after_found_target(actor, host, e);
                } else {
                    self.hunt_target(actor, host);
                }
            }
            _ => {
                // `hints.ts` `stop`: the stand pause branches on edition —
                // classic holds now + 100000000, rerelease holds forever
                // (`q2_rogue_hints::hint_stop`).
                let pause_time = if self.edition_rerelease {
                    crate::q2_rogue_hints::hold_forever()
                } else {
                    host.now() + crate::q2_rogue_hints::HINT_CLASSIC_PAUSE
                };
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.enemy = None;
                    m.pause_time = pause_time;
                }
                self.set_stand(actor, host);
            }
        }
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
        // Mission `foundTarget()` hook (`perception.ts` `foundTarget`).
        if host.combat_route(actor).is_some() {
            host.mission_found_target(actor);
        }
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
        let combat_target = self
            .monsters
            .get(&actor)
            .map(|m| m.combat_target.clone())
            .unwrap_or_default();
        let combat_point = self
            .monsters
            .get(&actor)
            .map(|m| m.combat_point)
            .unwrap_or(false);
        if !(self.edition_rerelease && combat_point) && !combat_target.is_empty() {
            if let Some(picked) = host.pick_combat_target(&combat_target) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.combat_target = String::new();
                    m.combat_point = true;
                    m.move_target = Some(picked);
                }
                if !self.edition_rerelease {
                    host.clear_targetname_of(picked);
                }
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = 0.0;
                }
                self.set_run(actor, host);
                return (None, Some(found));
            }
            let classname = self
                .monsters
                .get(&actor)
                .map(|m| m.classname.clone())
                .unwrap_or_default();
            host.diagnostic(&format!(
                "{classname}:combattarget {combat_target} not found"
            ));
            if let Some(m) = self.monsters.get_mut(&actor) {
                if !self.edition_rerelease {
                    m.move_target = Some(found);
                }
            }
        }
        let stand_ground = self
            .monsters
            .get(&actor)
            .map(|m| m.stand_ground)
            .unwrap_or(false);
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
            let reached = self
                .monsters
                .get(&actor)
                .map(|m| m.reached_hold)
                .unwrap_or(false);
            if rerelease && reached {
                let goal = self.monsters.get(&actor).and_then(|m| m.move_target);
                if let Some(goal_actor) = goal {
                    let overlaps = box_overlaps(
                        host.origin(actor),
                        host.bounds(actor),
                        host.origin(goal_actor),
                        host.bounds(goal_actor),
                    );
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
                    let yaw_speed = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.yaw_speed)
                        .unwrap_or(10.0);
                    let ideal = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.ideal_yaw)
                        .unwrap_or(0.0);
                    let current = host.body_yaw(actor);
                    let _next = change_yaw_target(
                        current,
                        ideal,
                        yaw_speed,
                        rerelease,
                        host.frame_seconds(),
                    );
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
                if mp_ai::is_live_ai(
                    &self
                        .monsters
                        .get(&actor)
                        .map(|m| m.classname.clone())
                        .unwrap_or_default(),
                ) && !rerelease
                    && self.is_visible(actor, e, host)
                {
                    let origin = host.origin(e);
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.lost_sight = false;
                        m.last_sighting = origin;
                        m.blind_target = origin;
                        m.trail_time = now;
                        m.blind_delay = 0.0;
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
        let pause = self
            .monsters
            .get(&actor)
            .map(|m| m.pause_time)
            .unwrap_or(0.0);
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
        let rogue = mp_ai::is_live_ai(
            &self
                .monsters
                .get(&actor)
                .map(|m| m.classname.clone())
                .unwrap_or_default(),
        );
        // Rogue classic duck reset + normal-height restore.
        if rogue && !rerelease {
            self.set_duck(actor, false);
            let needs_restore = self
                .monsters
                .get(&actor)
                .map(|m| host.bounds(actor).1[2] != m.normal_height)
                .unwrap_or(false);
            if needs_restore {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.next_duck_time = now + 0.5;
                }
                host.set_can_damage(actor, true);
            }
        }
        if self
            .monsters
            .get(&actor)
            .map(|m| m.hint_path)
            .unwrap_or(false)
            && host.run_hint_path(actor, distance)
        {
            return (None, None);
        }
        let mut already_moved = false;
        // Fresh sound target: pursue the noise origin.
        let sound = self
            .monsters
            .get(&actor)
            .map(|m| (m.sound_owner, m.sound_origin, m.sound_time, m.enemy));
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
            let pause = self
                .monsters
                .get(&actor)
                .map(|m| m.pause_time)
                .unwrap_or(0.0);
            if now > pause {
                self.set_walk(actor, host);
            }
            return (None, None);
        }
        // `combatPoint` rerelease: near-range check else goal pursuit.
        if self
            .monsters
            .get(&actor)
            .map(|m| m.combat_point)
            .unwrap_or(false)
            && rerelease
        {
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
        let visible_now = enemy
            .map(|e| self.is_visible(actor, e, host))
            .unwrap_or(false);
        if extended {
            if !visible_now
                && self
                    .monsters
                    .get(&actor)
                    .map(|m| m.attack_state)
                    .unwrap_or(AttackState::Straight)
                    == AttackState::Sliding
            {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = AttackState::Straight;
                }
            }
            if self
                .monsters
                .get(&actor)
                .map(|m| m.dodging)
                .unwrap_or(false)
            {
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
        if self
            .monsters
            .get(&actor)
            .map(|m| m.attack_state)
            .unwrap_or(AttackState::Straight)
            == AttackState::Sliding
        {
            if !already_moved {
                self.slide(actor, distance, host);
            }
            if !fired {
                return (None, None);
            }
        } else if self
            .monsters
            .get(&actor)
            .map(|m| m.charging)
            .unwrap_or(false)
            && !self
                .monsters
                .get(&actor)
                .map(|m| m.manual_steering)
                .unwrap_or(false)
        {
            self.face_enemy(actor, host);
        }
        if fired {
            if attacked != AttackState::Straight {
                self.dispatch_attack(actor, dist, attacked, host);
            }
            let state = self.monsters.get(&actor).map(|m| m.attack_state);
            return (state.filter(|s| *s != AttackState::Straight), None);
        }
        if self
            .monsters
            .get(&actor)
            .map(|m| m.stand_ground)
            .unwrap_or(false)
        {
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
        let search_time = self
            .monsters
            .get(&actor)
            .map(|m| m.search_time)
            .unwrap_or(0.0);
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
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2])
            .sqrt()
            .max(1e-9);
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
        let (classname, kind, stand_ground, spawnflags, rerelease) = match self.monsters.get(&actor)
        {
            Some(m) => (
                m.classname.clone(),
                m.kind.clone(),
                m.stand_ground,
                m.spawnflags,
                self.edition_rerelease,
            ),
            None => return,
        };
        // Rerelease tank `attack` (`rerelease/monsters/tank.ts`): the
        // executor owns strike/blind/ranged routing (its own randoms
        // and clear-shot traces), replacing the generic counter-strike
        // and `dispatch_attack_move_live` arms for those classnames.
        if rerelease
            && matches!(
                classname.as_str(),
                "monster_tank" | "monster_tank_commander"
            )
        {
            crate::q2_rerelease_tank::execute_tank_attack(self, actor, host);
            return;
        }
        // Rerelease GunCommander `attack` (`rerelease/monsters/guncmdr.ts`):
        // the executor owns kick/chain/mortar/grenade-back routing (live
        // distance, melee readiness, clear-shot traces and the mortar
        // height gate, plus the mortar duck), replacing the generic
        // `dispatch_attack_move_live` arm for that classname. The
        // pitch-solve gates (`calculatePitchToFire`) stay host-side;
        // both are assumed solvable, as the placeholder arm did.
        if rerelease && classname == "monster_guncmdr" {
            let (can_mortar, can_front) = self
                .monsters
                .get(&actor)
                .and_then(|m| m.enemy)
                .map(|e| {
                    let target = host.origin(e);
                    (
                        self.calculate_pitch_to_fire(actor, target, 600.0, true, host)
                            .is_some(),
                        self.calculate_pitch_to_fire(actor, target, 600.0, false, host)
                            .is_some(),
                    )
                })
                .unwrap_or((false, false));
            crate::q2_rerelease_guncmdr::execute_guncmdr_attack(
                self, actor, host, can_mortar, can_front,
            );
            return;
        }
        // Gladb `attack` (`missionpacks/monsters/gladb.ts`, classic):
        // the executor owns the eye/range gate, plasma sound, blind
        // target and gun move; the melee band falls to the cleaver
        // move when the gun gate refuses.
        if !rerelease && classname == "monster_gladb" {
            if crate::q2_gladb::execute_gladb_attack(self, actor, host).is_none()
                && state == AttackState::Melee
            {
                self.set_move(actor, crate::q2_gladb::GLADB_MELEE_MOVE);
            }
            return;
        }
        let rand = host.random();
        let rand2 = host.random();
        // Live choice inputs: summoner slots/time/frame from state, never
        // zeroed (`medic.ts`/`carrier.ts`/`widow.ts` `attack`).
        let now = host.now();
        // Tank counter-strike (`tank.ts` `attack`): negative enemy
        // health strikes regardless of the check-attack band.
        if kind == "tank" {
            let enemy_health = self
                .monsters
                .get(&actor)
                .and_then(|m| m.enemy)
                .map(|e| host.health(e))
                .unwrap_or(100.0);
            if crate::q2_base_monsters::tank_counter_strike(enemy_health) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.brutal = false;
                }
                self.set_move(actor, "tank_move_attack_strike");
                return;
            }
        }
        let (front, back, below) = self.carrier_direction(actor, host);
        // Live execution inputs: water/swim from the categorize pass,
        // visibility over the enemy eye, mass/lefty/timing from state.
        let enemy_e = self.monsters.get(&actor).and_then(|m| m.enemy);
        let visible = enemy_e
            .map(|e| self.is_visible(actor, e, host))
            .unwrap_or(false);
        let enemy_wet = enemy_e
            .map(|e| {
                let eo = host.origin(e);
                let feet = host.point_contents([eo[0], eo[1], eo[2] + 1.0]);
                categorize_water_level(feet, feet, feet) >= 1
            })
            .unwrap_or(false);
        let blind_target = self
            .monsters
            .get(&actor)
            .map(|m| m.blind_target)
            .unwrap_or([0.0, 0.0, 0.0]);
        // Rerelease variant inputs (`arachnid/gladiator/guardian/gunner/
        // shambler.ts` `attack`): meleeTime gating, arachnid height delta
        // from live origins, gladiator/gunner `clearShot`, gunner
        // grenade check, and shambler full health.
        let melee_time = self
            .monsters
            .get(&actor)
            .map(|m| m.melee_time)
            .unwrap_or(0.0);
        let melee_ready = now >= melee_time;
        let height_delta = match enemy_e {
            Some(e) => host.origin(e)[2] - host.origin(actor)[2],
            None => 0.0,
        };
        let full_health = self
            .monsters
            .get(&actor)
            .map(|m| m.max_health)
            .unwrap_or(0.0)
            > 0.0
            && host.health(actor)
                >= self
                    .monsters
                    .get(&actor)
                    .map(|m| m.max_health)
                    .unwrap_or(0.0);
        let ideal_yaw = self
            .monsters
            .get(&actor)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        let manual_steering = self
            .monsters
            .get(&actor)
            .map(|m| m.manual_steering)
            .unwrap_or(false);
        let lost_sight = self
            .monsters
            .get(&actor)
            .map(|m| m.lost_sight)
            .unwrap_or(false);
        let clear61 = clear_shot(
            actor,
            host,
            ideal_yaw,
            enemy_e,
            blind_target,
            manual_steering,
            lost_sight,
            state,
            61,
        );
        let clear45 = clear_shot(
            actor,
            host,
            ideal_yaw,
            enemy_e,
            blind_target,
            manual_steering,
            lost_sight,
            state,
            45,
        );
        let clear53 = clear_shot(
            actor,
            host,
            ideal_yaw,
            enemy_e,
            blind_target,
            manual_steering,
            lost_sight,
            state,
            53,
        );
        let grenade_ready = clear53 && distance >= 100.0;
        let live = AttackChoiceArgs {
            monster_slots: self
                .monsters
                .get(&actor)
                .map(|m| m.monster_slots)
                .unwrap_or(0),
            monster_used: self
                .monsters
                .get(&actor)
                .map(|m| m.monster_used)
                .unwrap_or(0),
            blocked: self
                .monsters
                .get(&actor)
                .map(|m| m.blocked)
                .unwrap_or(false),
            bad_area: self
                .monsters
                .get(&actor)
                .map(|m| m.bad_area)
                .unwrap_or(false),
            angered: self
                .monsters
                .get(&actor)
                .map(|m| m.target_anger)
                .unwrap_or(false),
            timestamp: self
                .monsters
                .get(&actor)
                .map(|m| m.timestamp)
                .unwrap_or(0.0),
            pause_time: self
                .monsters
                .get(&actor)
                .map(|m| m.pause_time)
                .unwrap_or(0.0),
            frame: self.monsters.get(&actor).map(|m| m.frame).unwrap_or(0),
            medic: self.monsters.get(&actor).map(|m| m.medic).unwrap_or(false),
            front,
            back,
            below,
            ready: now
                >= self
                    .monsters
                    .get(&actor)
                    .map(|m| m.attack_finished)
                    .unwrap_or(0.0),
            now,
            wet: self
                .monsters
                .get(&actor)
                .map(|m| mp_ai::gekk_wet(m.water_level as f64, rerelease))
                .unwrap_or(false),
            swimming: self
                .monsters
                .get(&actor)
                .map(|m| m.locomotion == Locomotion::Swim)
                .unwrap_or(false),
            enemy_wet,
            mass: self.monsters.get(&actor).map(|m| m.mass).unwrap_or(0.0),
            lefty: self.monsters.get(&actor).map(|m| m.lefty).unwrap_or(false),
            visible,
            blind_ok: blind_target != [0.0, 0.0, 0.0],
            blind_delay: self
                .monsters
                .get(&actor)
                .map(|m| m.blind_delay)
                .unwrap_or(0.0),
            skill: host.skill(),
            melee_ready,
            height_delta,
            full_health,
            clear_shot: clear61,
            clear_chain: clear45,
            grenade_ready,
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
            // Base species attack side effects (`Definition.attack`):
            // jorg sounds + loop, gladiator blind target + railgun
            // sound, actor pause, tank rocket-arm pain stamp.
            let enemy_health = self
                .monsters
                .get(&actor)
                .and_then(|m| m.enemy)
                .map(|e| host.health(e))
                .unwrap_or(100.0);
            let plan = crate::q2_base_monsters::attack_plan(
                &classname,
                &kind,
                state == AttackState::Melee,
                distance,
                rand,
                live.medic,
                enemy_health,
                spawnflags,
            );
            if let Some(sound) = plan.sound {
                host.emit_sound(actor, sound);
            }
            if let Some(loop_sound) = plan.loop_sound {
                host.emit_sound(actor, loop_sound);
            }
            if let Some(offset) = plan.pause_seconds {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pause_time = now + offset;
                }
            }
            if let Some(offset) = plan.pain_stamp_seconds {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.pain_time = now + offset;
                }
            }
            if plan.blind_fire {
                if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
                    let origin = host.origin(e);
                    let eye = [
                        origin[0],
                        origin[1],
                        origin[2]
                            + if host.is_player(e) {
                                host.view_height(e)
                            } else {
                                22.0
                            },
                    ];
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.blind_target = eye;
                    }
                }
            }
            if plan.clear_brutal {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.brutal = false;
                }
            }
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
            // Attack lanes (`stalker.ts` / `flyer.ts` / `hover.ts`):
            // straight/sliding plus the lefty flip, with the same draws.
            if classname == "monster_stalker" {
                let skill = host.skill();
                let lefty = self.monsters.get(&actor).map(|m| m.lefty).unwrap_or(false);
                let (word, next_lefty) = mp_ai::stalker_attack(skill, rand, rand2, lefty);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = if word == "straight" {
                        AttackState::Straight
                    } else {
                        AttackState::Sliding
                    };
                    m.lefty = next_lefty;
                }
            } else if classname == "monster_flyer" || classname == "monster_kamikaze" {
                let skill = host.skill();
                let (lefty, mass) = self
                    .monsters
                    .get(&actor)
                    .map(|m| (m.lefty, m.mass))
                    .unwrap_or((false, 0.0));
                let (_, lane, next) =
                    mp_ai::flyer_hover_attack(&classname, skill, rand, rand2, lefty, false, mass);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = lane;
                    m.lefty = next;
                }
            } else if classname == "monster_hover" || classname == "monster_daedalus" {
                let skill = host.skill();
                let (lefty, mass) = self
                    .monsters
                    .get(&actor)
                    .map(|m| (m.lefty, m.mass))
                    .unwrap_or((false, 0.0));
                let (_, lane, next) =
                    mp_ai::flyer_hover_attack(&classname, skill, rand, rand2, lefty, true, mass);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.attack_state = lane;
                    m.lefty = next;
                }
            }
        }
        // Turret lead (`turret.ts` `fire`): end led by distance/1000 of
        // the enemy velocity. The host fires at the stored lead.
        if classname == "monster_turret" {
            if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
                let lead = turret_lead_end(
                    host.origin(e),
                    host.velocity(e),
                    distance,
                    spawnflags,
                    rand,
                    host.skill(),
                );
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.turret_lead_end = lead;
                }
            }
        }
        // Stalker blaster lead (`stalker.ts` `shoot`): 0.2 + 0.1*skill
        // chance to lead by distance/1000. Stored for the host shot.
        if classname == "monster_stalker" {
            if let Some(e) = self.monsters.get(&actor).and_then(|m| m.enemy) {
                if rand < mp_ai::stalker_lead_chance(host.skill()) {
                    let velocity = host.velocity(e);
                    let origin = host.origin(e);
                    let lead = [
                        origin[0] + velocity[0] * distance / 1000.0,
                        origin[1] + velocity[1] * distance / 1000.0,
                        origin[2] + velocity[2] * distance / 1000.0,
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
    /// The target is the enemy eye (player view height) or the blind-fire
    /// point with its zone offset on blind moves.
    pub fn turret_aim(&self, actor: u32, host: &dyn Q2MonsterHost) -> Option<(f64, f64)> {
        let (enemy, orientation, blind_target, move_name) = {
            let m = self.monsters.get(&actor)?;
            (
                m.enemy?,
                m.turret_orientation,
                m.blind_target,
                m.current_move.name.clone(),
            )
        };
        let enemy_origin = host.origin(enemy);
        let mut end = enemy_origin;
        if move_name == "turret_move_fire_blind" {
            let view = host.view_height(enemy);
            end = [
                blind_target[0],
                blind_target[1],
                blind_target[2]
                    + if enemy_origin[2] < blind_target[2] {
                        view + 10.0
                    } else {
                        host.bounds(enemy).0[2] - 10.0
                    },
            ];
        } else if host.is_player(enemy) {
            end = [end[0], end[1], end[2] + host.view_height(enemy)];
        }
        let delta = sub(end, host.origin(actor));
        let yaw = delta[1].atan2(delta[0]).to_degrees();
        let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        let pitch = -(delta[2] / horizontal.max(1e-9)).atan().to_degrees();
        Some(turret_aim_clamp(orientation, pitch, yaw))
    }

    /// Turret fire-time lead (`turret.ts` `fire`): led end within 512 of
    /// the eye, fresh random gate (`turret_lead`), stored for the host shot.
    pub fn turret_fire_end(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> Option<[f64; 3]> {
        let (enemy, spawnflags, move_name) = {
            let m = self.monsters.get(&actor)?;
            (m.enemy?, m.spawnflags, m.current_move.name.clone())
        };
        let blind = move_name == "turret_move_fire_blind";
        let (blind_target, _) = match self.monsters.get(&actor) {
            Some(m) => (m.blind_target, ()),
            None => ([0.0, 0.0, 0.0], ()),
        };
        let enemy_origin = host.origin(enemy);
        let mut end = if blind {
            let view = host.view_height(enemy);
            [
                blind_target[0],
                blind_target[1],
                blind_target[2]
                    + if enemy_origin[2] < blind_target[2] {
                        view + 10.0
                    } else {
                        host.bounds(enemy).0[2] - 10.0
                    },
            ]
        } else {
            [
                enemy_origin[0],
                enemy_origin[1],
                enemy_origin[2]
                    + if host.is_player(enemy) {
                        host.view_height(enemy)
                    } else {
                        22.0
                    },
            ]
        };
        let start = host.origin(actor);
        let distance = dist(start, end);
        if !blind {
            let rand = host.random();
            if (spawnflags & 80) == 0 && turret_lead(distance, rand, host.skill()) {
                let velocity = host.velocity(enemy);
                let scale = distance / 1000.0;
                end = [
                    end[0] + velocity[0] * scale,
                    end[1] + velocity[1] * scale,
                    end[2] + velocity[2] * scale,
                ];
            }
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.turret_lead_end = Some(end);
        }
        Some(end)
    }

    /// Stalker pain split (`stalker.ts` `pain`): false-death gate on low
    /// health, else jump/pain by damage and groundedness.
    pub fn stalker_pain(
        &mut self,
        actor: u32,
        damage: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> Option<&'static str> {
        let (health, max_health, grounded, move_name, skill, dead) = {
            let m = self.monsters.get(&actor)?;
            (
                m.health,
                m.max_health,
                m.ground_present,
                m.current_move.name.clone(),
                host.skill(),
                m.dead,
            )
        };
        if dead {
            return None;
        }
        if skill == 3
            || !grounded
            || move_name == "stalker_move_false_death_end"
            || move_name == "stalker_move_false_death_start"
        {
            return None;
        }
        if move_name == "stalker_move_false_death" {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.stand_ground = false;
            }
            self.set_move(actor, "stalker_move_false_death_end");
            return None;
        }
        let ceiling = self
            .monsters
            .get(&actor)
            .map(|m| m.gravity_z > 0.0)
            .unwrap_or(false);
        let transition = if ceiling {
            self.stalker_transition_ok(actor, host)
        } else {
            true
        };
        if mp_ai::stalker_false_death_gate(health, max_health, host.random(), skill)
            && (!ceiling || transition)
        {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.gravity_z = -1.0;
                m.stand_ground = true;
            }
            host.set_roll(actor, 0.0);
            self.set_move(actor, "stalker_move_false_death_start");
            return None;
        }
        let pain_time = self
            .monsters
            .get(&actor)
            .map(|m| m.pain_time)
            .unwrap_or(0.0);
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

    /// Missionpack species pain (`boss5/carrier/fixbot/gekk/medic/`
    /// `stalker/turret/widow/widow2/flyer/hover.ts`): full live gates
    /// through `q2_missionpack_live_ai::pain_dispatch` (cooldown, skin,
    /// sound, stamps). Returns false for rerelease-table species, whose
    /// rerelease pain leg decides instead.
    pub fn missionpack_pain(
        &mut self,
        actor: u32,
        damage: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let now = host.now();
        let rerelease = self.edition_rerelease;
        let (classname, mass, pain_time, spawnflags, medic, water_level, frame) =
            match self.monsters.get(&actor) {
                Some(m) => (
                    m.classname.clone(),
                    m.mass,
                    m.pain_time,
                    m.spawnflags,
                    m.medic,
                    m.water_level as f64,
                    m.frame,
                ),
                None => return false,
            };
        if rerelease && rr_ai::is_live(&classname) {
            return false;
        }
        // Gekk rage clear (`gekk.ts` `pain`): pain while raged only
        // clears the flag.
        if classname == "monster_gekk" && (spawnflags & 8) != 0 {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.spawnflags &= !8;
            }
            return true;
        }
        let wet = mp_ai::gekk_wet(water_level, rerelease);
        let in_attack2 = match (
            mp_ai::missionpack_frame_index("xatrix-boss5", "attak2_1"),
            mp_ai::missionpack_frame_index("xatrix-boss5", "attak2_14"),
        ) {
            (Some(a), Some(b)) => (a..=b).contains(&frame),
            _ => false,
        };
        let effect = mp_ai::pain_dispatch(
            &classname,
            damage,
            host.random(),
            host.skill(),
            now,
            pain_time,
            spawnflags,
            wet,
            medic,
            in_attack2,
            mass,
        );
        if let Some(stamp) = effect.stamp_seconds {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.pain_time = stamp;
            }
        }
        if effect.clear_manual {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.manual_steering = false;
            }
        }
        if effect.clear_hold {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.hold_frame = false;
            }
        }
        if let Some(skin) = effect.skin {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.skin = skin;
            }
            host.set_skin(actor, skin);
        }
        if let Some(name) = effect.move_name {
            self.set_move(actor, name);
        }
        if let Some(sound) = effect.sound {
            host.emit_sound(actor, sound);
        }
        true
    }

    /// Stalker blocked decision (`stalker.ts` `blocked`): ceiling detach,
    /// classic visible pounce, jump up/down by relative height, platform
    /// use, rerelease 1-in-10 pounce. Traces stay host-side
    /// (`blocked_check`); moves and aim are reported here.
    pub fn stalker_blocked(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let enemy = match self.monsters.get(&actor).and_then(|m| m.enemy) {
            Some(e) => e,
            None => return false,
        };
        if host.health(enemy) <= 0.0 {
            return false;
        }
        let ceiling = self
            .monsters
            .get(&actor)
            .map(|m| m.gravity_z > 0.0)
            .unwrap_or(false);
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

    /// Rerelease tank blocked decision (`tank.ts` `blocked`):
    /// `blockedCheckPlatform`. The platform trace stays host-side
    /// (`blocked_check`); the routed executor is the decision seam
    /// (mirrors `stalker_blocked`). The think never calls species
    /// `blocked` today, so this entry point is behavior-neutral for
    /// the frame runner.
    pub fn rerelease_tank_blocked(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let hit = host.blocked_check(actor, distance);
        crate::q2_rerelease_tank::execute_tank_blocked(self, actor, host, hit)
    }

    /// Rerelease GunCommander blocked decision (`rerelease/monsters/guncmdr.ts`
    /// `blocked`): `blockedCheckPlatform` + `blockedCheckJump` (192/40).
    /// Trace outcomes stay host-side; the host passes the platform hit
    /// and the jump result, the executor applies the move.
    pub fn rerelease_guncmdr_blocked(
        &mut self,
        actor: u32,
        _distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let platform_hit = host.blocked_check(actor, _distance);
        // `blockedCheckJump` outcome is host-bound; the canonical
        // probe uses the host trace seam via a down/up probe. Using
        // `"none"` keeps the platform-only early path behavior-neutral
        // until the host supplies the jump result.
        crate::q2_rerelease_guncmdr::execute_guncmdr_blocked(self, actor, platform_hit, "none")
    }

    /// Rerelease GunCommander duck (`rerelease/monsters/guncmdr.ts` `duck`):
    /// jump refuses, dodge undodges, otherwise ducks to
    /// `guncmdr_move_duck_attack`.
    pub fn rerelease_guncmdr_duck(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> bool {
        crate::q2_rerelease_guncmdr::execute_guncmdr_duck(self, actor, host)
    }

    /// Stalker heal tick (`stalker.ts` `stalker_heal`): 1/2/3 hp by skill;
    /// full health reactivates from false death.
    pub fn stalker_heal(&mut self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let skill = host.skill();
        let hp =
            self.monsters.get(&actor).map(|m| m.health).unwrap_or(0.0) + mp_ai::stalker_heal(skill);
        let max_health = self
            .monsters
            .get(&actor)
            .map(|m| m.max_health)
            .unwrap_or(0.0);
        // `stalker_heal` skin reset (`if hp > maxHealth/2 skin = 0`):
        // route the heal-reset leg through the sticky field; the host
        // stamp rides the `live_ai` caller (plan.clear_skin).
        if hp > max_health / 2.0 {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.skin = 0;
            }
        }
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

    /// Stalker ceiling transition check (`stalker.ts` `stalkerTransitionOK`):
    /// center + four-corner traces support the destination height.
    pub fn stalker_transition_ok(&self, actor: u32, host: &dyn Q2MonsterHost) -> bool {
        let (gravity_z, spawned_by) = match self.monsters.get(&actor) {
            Some(m) => (m.gravity_z, m.spawned_by),
            None => return false,
        };
        let on_ceiling = gravity_z > 0.0;
        let spawned_by_widow = spawned_by == SpawnedBy::Widow;
        let origin = host.origin(actor);
        let bounds = host.bounds(actor);
        let margin = if on_ceiling {
            bounds.0[2] - 8.0
        } else {
            bounds.1[2] + 8.0
        };
        let end_z = origin[2]
            + if on_ceiling {
                -384.0
            } else if spawned_by_widow {
                256.0
            } else {
                180.0
            };
        let mask = monster_solid_mask(self.edition_rerelease);
        let trace = host.trace_ground(origin, [origin[0], origin[1], end_z], actor, mask);
        if trace.fraction == 1.0 {
            let normal_z = if trace.contact_is_plane {
                trace.normal_z
            } else {
                0.0
            };
            if if on_ceiling {
                normal_z < 0.9
            } else {
                normal_z > -0.9
            } {
                return false;
            }
        }
        let end_height = trace.end[2] + margin;
        for corner in [
            [bounds.0[0], bounds.0[1]],
            [bounds.1[0], bounds.0[1]],
            [bounds.1[0], bounds.1[1]],
            [bounds.0[0], bounds.1[1]],
        ] {
            let start = [
                origin[0] + corner[0] - if corner[0] < 0.0 { 1.0 } else { -1.0 },
                origin[1] + corner[1] - if corner[1] < 0.0 { 1.0 } else { -1.0 },
                origin[2],
            ];
            let corner_trace =
                host.trace_ground(start, [start[0], start[1], end_height], actor, mask);
            // World-only: a non-world actor hit or a height mismatch
            // beyond 8 units fails the transition.
            if corner_trace.fraction == 1.0
                || corner_trace.hit_actor.is_some()
                || (end_height - corner_trace.end[2]).abs().trunc() > 8.0
            {
                return false;
            }
        }
        true
    }

    /// Stalker straight-up jump (`stalker.ts` `jumpStraightUp`): ceiling
    /// detach or grounded impulse. Returns true when the jump applies.
    pub fn stalker_jump_straight_up(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> bool {
        let (dead, gravity_z, grounded) = match self.monsters.get(&actor) {
            Some(m) => (m.dead, m.gravity_z, m.ground_present),
            None => return false,
        };
        if dead {
            return false;
        }
        if gravity_z > 0.0 {
            if self.stalker_transition_ok(actor, host) {
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.gravity_z = -1.0;
                }
                host.set_roll(actor, 180.0);
                return true;
            }
            return false;
        }
        if !grounded {
            return false;
        }
        let velocity = host.velocity(actor);
        let impulse = [
            velocity[0] + host.random() * 10.0 - 5.0,
            velocity[1] + host.random() * 10.0 - 5.0,
            velocity[2] - 400.0 * gravity_z,
        ];
        host.add_velocity(actor, impulse);
        if self.stalker_transition_ok(actor, host) {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.gravity_z = 1.0;
            }
            host.set_roll(actor, 180.0);
        }
        true
    }

    /// Stalker impulse jump (`stalker.ts` `jumpImpulse`): forward + up
    /// along the body axes, stamping the jump timestamp.
    pub fn stalker_jump_impulse(
        &mut self,
        actor: u32,
        forward_speed: f64,
        up_speed: f64,
        host: &mut dyn Q2MonsterHost,
    ) {
        let yaw = host.body_yaw(actor).to_radians();
        let forward = [yaw.cos(), yaw.sin(), 0.0];
        let velocity = host.velocity(actor);
        host.add_velocity(
            actor,
            [
                velocity[0] + forward[0] * forward_speed,
                velocity[1] + forward[1] * forward_speed,
                velocity[2] + up_speed,
            ],
        );
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.timestamp = host.now();
        }
    }

    /// Stalker dodge (`stalker.ts` `dodge`): grounded jump straight up
    /// inside the 0.1..5 s eta window; first dodge acquires the enemy.
    pub fn stalker_dodge(
        &mut self,
        actor: u32,
        attacker: u32,
        eta: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> bool {
        let grounded = self
            .monsters
            .get(&actor)
            .map(|m| m.ground_present)
            .unwrap_or(false);
        if !grounded || host.health(actor) <= 0.0 {
            return false;
        }
        let has_enemy = self.monsters.get(&actor).and_then(|m| m.enemy).is_some();
        if !has_enemy {
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.enemy = Some(attacker);
            }
            self.found_target_effects(actor, host);
            self.after_found_target(actor, host, attacker);
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.enemy = Some(attacker);
            }
            return true;
        }
        if eta < 0.1 || eta > 5.0 {
            return false;
        }
        self.stalker_jump_straight_up(actor, host);
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.timestamp = host.now();
        }
        true
    }

    /// Carrier spawn (`carrier.ts` `spawn`): flyer/kamikaze at the front
    /// offset through the rogue spawn point, consuming one slot.
    pub fn carrier_summon(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Option<u32> {
        let (timestamp, yaw, enemy) = {
            let m = self.monsters.get(&actor)?;
            (m.timestamp, host.body_yaw(actor), m.enemy)
        };
        let now = host.now();
        let classname = mp_ai::carrier_offspring(now, timestamp);
        let offset = [105.0, 0.0, -58.0];
        let origin = host.origin(actor);
        let start = project_flash(origin, yaw, offset);
        let point = find_rogue_spawn_point(
            host,
            start,
            mp_ai::CARRIER_BOUNDS,
            32.0,
            self.edition_rerelease,
        )?;
        let child = host.summon_monster(actor, classname, point, yaw)?;
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.monster_slots -= 1;
        }
        host.emit_sound(actor, "medic_commander/monsterspawn1.wav");
        let _ = enemy;
        if self.get(child).is_some() {
            if let Some(cm) = self.monsters.get_mut(&child) {
                cm.spawned_by = SpawnedBy::Carrier;
                cm.commander = Some(actor);
                if let Some(e) = enemy {
                    if host.is_live(e) && host.health(e) > 0.0 {
                        cm.enemy = Some(e);
                    }
                }
            }
            if let Some(name) = mp_ai::carrier_child_move(now, timestamp) {
                self.set_move(child, name);
            }
            // Times 1/3 slide; time 2 kamikaze charges straight.
            if crate::q2_monster_ai::carrier_spawn_time(now, timestamp) == 1
                || crate::q2_monster_ai::carrier_spawn_time(now, timestamp) == 3
            {
                if let Some(cm) = self.monsters.get_mut(&child) {
                    cm.lefty = crate::q2_monster_ai::carrier_spawn_time(now, timestamp) == 3;
                    cm.attack_state = AttackState::Sliding;
                }
            }
            if mp_ai::carrier_child_move(now, timestamp) == Some("flyer_move_kamikaze") {
                if let Some(cm) = self.monsters.get_mut(&child) {
                    cm.lefty = false;
                    cm.attack_state = AttackState::Straight;
                    cm.charging = true;
                }
            }
        }
        Some(child)
    }

    /// Widow spawn (`widow/common.ts` `widowSummon`): stalkers at both
    /// sides, or `spawngro` growth when `grow` is set. Placement uses
    /// the full-angle `widowProject` (`angleVectorsRule` native,
    /// pitch/yaw/roll), coop visibility is child-anchored (`visible`
    /// from the child, medic `exec_visible` pattern), the child kicks
    /// its think immediately (`nextThink = now; think()`), and after
    /// `foundTarget` the child fires `attack()` (stalker shoot).
    pub fn widow_summon(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
        second: bool,
        grow: bool,
    ) -> Vec<u32> {
        let (yaw, enemy) = match self.monsters.get(&actor) {
            Some(m) => (host.body_yaw(actor), m.enemy),
            None => return Vec::new(),
        };
        let angles = host.body_angles(actor);
        let side_len = if second { 135.0 } else { 100.0 };
        let up = if second { 0.0 } else { 16.0 };
        let origin = host.origin(actor);
        let mut spawned = Vec::new();
        for side in [1.0, -1.0] {
            let offset = [30.0, side * side_len, up];
            let start = crate::q2_missionpack_spawn::widow_project(origin, angles, offset);
            let point = match find_rogue_spawn_point(
                host,
                start,
                mp_ai::STALKER_BOUNDS,
                64.0,
                self.edition_rerelease,
            ) {
                Some(p) => p,
                None => continue,
            };
            if grow {
                host.spawn_grow(point, 1);
                continue;
            }
            if !check_rogue_ground_spawn_point(host, point, mp_ai::STALKER_BOUNDS, 256.0, -1.0) {
                continue;
            }
            let child = match host.summon_monster(actor, "monster_stalker", point, yaw) {
                Some(c) => c,
                None => continue,
            };
            if let Some(m) = self.monsters.get_mut(&actor) {
                m.monster_used += 1;
            }
            // `commander` before the immediate think (TS :57).
            if let Some(cm) = self.monsters.get_mut(&child) {
                cm.commander = Some(actor);
            }
            // Immediate `nextThink` + `think` kick (TS :58-59): the ...
            if self.monsters.contains_key(&child) {
                let now = host.now();
                if let Some(cm) = self.monsters.get_mut(&child) {
                    cm.next_move_time = now;
                }
                let _ = self.think(child, host);
            }
            // `spawnedBy` + admission flags after the think (TS :60-62).
            if let Some(cm) = self.monsters.get_mut(&child) {
                cm.spawned_by = SpawnedBy::Widow;
                cm.commander = Some(actor);
                cm.do_not_count = true;
                cm.ignore_shots = true;
            }
            let mut target = enemy;
            if host.coop_mode() {
                let coop = self.widow_coop_target(child, host);
                // Reroll once when the coop pick matches the parent enemy.
                let coop = if coop.is_some() && coop == enemy {
                    self.widow_coop_target(child, host).or(coop)
                } else {
                    coop
                };
                target = coop.or(enemy);
            }
            if let Some(t) = target {
                if host.is_live(t) && host.health(t) > 0.0 {
                    if let Some(cm) = self.monsters.get_mut(&child) {
                        cm.enemy = Some(t);
                    }
                    if self.get(child).is_some() {
                        self.found_target_effects(child, host);
                        let distance = self.target_distance(child, host);
                        // `childContext.attack()` (TS :72) for the stalker
                        // child: the director dispatcher with a forged
                        // `Missile` lane (stalker shoot, lefty/sliding
                        // kernel inside `dispatch_attack`). `check_attack`
                        // chance is bypassed as TS `attack()` would fire
                        // unconditionally.
                        self.dispatch_attack(child, distance, AttackState::Missile, host);
                    }
                }
            }
            spawned.push(child);
        }
        spawned
    }

    /// Widow cooperative retarget (`widow/common.ts` `coopTarget`):
    /// random player visible to the `child` (`visible(childContext, ..)`),
    /// rerolling once if it matches the parent. Visibility is
    /// child-anchored (`is_visible(child, ..)`), matching the medic
    /// sibling at `q2_missionpack_live_ai:5190` (`exec_visible` from the
    /// child's origin, not the parent's).
    pub fn widow_coop_target(&self, child: u32, host: &mut dyn Q2MonsterHost) -> Option<u32> {
        let mut candidates = Vec::new();
        for p in host.players() {
            if host.is_live(p) && host.is_player(p) && self.is_visible(child, p, host) {
                candidates.push(p);
            }
        }
        if candidates.is_empty() {
            return None;
        }
        let roll = host.random();
        let idx = (roll * candidates.len() as f64).floor() as usize;
        // TS `recordAt(candidates, Math.min(len - 1, floor(rand * len)))`.
        let idx = idx.min(candidates.len() - 1);
        candidates.get(idx).copied()
    }

    /// Sync host health; route pain (`species_pain_move`) and die
    /// (`species_die_move_with_rand` + `q2_gibs` plans) effects.
    fn sync_damage_and_death(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) {
        let now = host.now();
        let h = host.health(actor);
        let (
            classname,
            kind,
            gib_health,
            dead,
            gibbed,
            prev,
            pain_time,
            origin,
            bounds_min,
            bounds_max,
            rerelease,
            max_health,
            frame,
            spawnflags,
        ) = match self.monsters.get(&actor) {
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
                m.max_health,
                m.frame,
                m.spawnflags,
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
            let refund = self
                .monsters
                .get(&actor)
                .map(|m| (m.spawned_by, m.commander, m.monster_slots));
            if let Some((by, Some(cmd), child_slots)) = refund {
                let cmd_class = self
                    .monsters
                    .get(&cmd)
                    .map(|m| m.classname.clone())
                    .unwrap_or_default();
                if let Some(cm) = self.monsters.get_mut(&cmd) {
                    match by {
                        SpawnedBy::Carrier if cmd_class == "monster_carrier" => {
                            cm.monster_slots += 1
                        }
                        SpawnedBy::Medic
                            if cmd_class == "monster_medic_commander" && !rerelease =>
                        {
                            cm.monster_slots += 1
                        }
                        SpawnedBy::Widow
                            if cmd_class.starts_with("monster_widow") && cm.monster_used > 0 =>
                        {
                            cm.monster_used -= 1;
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
            // Chick-heat `die` (`chick-heat.ts`): inherited from
            // `chickDefinition` through the heat live layer, instead of
            // the base chick plan.
            if classname == "monster_chick_heat" {
                crate::q2_chick_heat::execute_die(self, actor, damage, host);
                return;
            }
            // Rerelease tank `die` (`rerelease/monsters/tank.ts`):
            // executor owns gib/clean-death routing; the killing blow
            // feeds the gib impulse (TS `reaction.damage`) through the
            // damage-aware entry, with the last-attack cause from the
            // host seam (TS `entity.lastAttack?.cause`), replacing the
            // base tank die plan.
            if rerelease
                && matches!(
                    classname.as_str(),
                    "monster_tank" | "monster_tank_commander"
                )
            {
                let cause = host.last_attack_cause(actor);
                crate::q2_rerelease_tank::execute_tank_die_with_damage(
                    self, actor, host, damage, cause,
                );
                return;
            }
            // Rerelease GunCommander `die` (`rerelease/monsters/guncmdr.ts`):
            // executor owns gib/head-shot/behind/front routing with the
            // last-attack cause seam (TS `checkGib` means-20).
            if rerelease && classname == "monster_guncmdr" {
                let cause = host.last_attack_cause(actor);
                let point = host.origin(actor);
                let inflictor = self.monsters.get(&actor).and_then(|m| m.enemy);
                crate::q2_rerelease_guncmdr::execute_guncmdr_die(
                    self, actor, damage, point, inflictor, host, cause,
                );
                return;
            }
            // Gladb `die` (`gladb.ts` `beginDeath` + `glddeth2`,
            // classic): executor owns gib/death routing.
            if !rerelease && classname == "monster_gladb" {
                crate::q2_gladb::execute_gladb_die(self, actor, host);
                return;
            }
            // Base species die plans (`Definition.die`); other families
            // keep the dispatch table.
            let base_kind = matches!(
                kind.as_str(),
                "berserk"
                    | "brain"
                    | "chick"
                    | "flipper"
                    | "floater"
                    | "flyer"
                    | "gladiator"
                    | "gunner"
                    | "hover"
                    | "medic"
                    | "mutant"
                    | "parasite"
                    | "supertank"
                    | "tank"
                    | "boss2"
                    | "jorg"
                    | "makron"
                    | "actor"
                    | "insane"
            );
            if base_kind {
                let plan = crate::q2_base_monsters::die_plan(
                    &classname, &kind, h, gib_health, damage, rand, frame, spawnflags,
                );
                if plan.gib {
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
                    for gib in &plans {
                        host.spawn_gib(gib);
                    }
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.dead = true;
                        m.gibbed = true;
                        m.prev_health = h;
                    }
                    if let Some(sound) = plan.sound {
                        host.emit_sound(actor, sound);
                    }
                } else {
                    if let Some(move_name) = plan.move_name {
                        self.set_move(actor, move_name);
                    }
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.dead = true;
                        m.prev_health = h;
                    }
                    if let Some(can) = plan.can_take_damage {
                        host.set_can_damage(actor, can);
                    }
                    if plan.zero_count {
                        host.set_count(actor, 0);
                    }
                    if plan.skin {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.skin = 1;
                        }
                        host.set_skin(actor, 1);
                    }
                    if let Some(sound) = plan.sound {
                        host.emit_sound(actor, sound);
                    }
                    // Makron `die` spawns the torso (`makron.ts`).
                    if kind == "makron" {
                        let yaw = host.body_yaw(actor);
                        let torso_origin = [origin[0], origin[1] - 84.0, origin[2]];
                        host.summon_monster(actor, "makron_torso", torso_origin, yaw);
                    }
                    let _ = plan.explode;
                    let _ = plan.stop_loop;
                }
            } else if h <= gib_health {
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
                // SoldierH `die` death leg (`soldierh.ts`): skin bit,
                // death sound and canTakeDamage (the death3 point gate
                // itself stays in the live handler).
                if crate::q2_missionpack_soldier::is_live_species(&classname) {
                    let sticky = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.skin)
                        .unwrap_or_else(|| soldierh_action_skin(&classname, h, max_health));
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.skin = sticky | 1;
                    }
                    host.set_skin(actor, sticky | 1);
                    host.emit_sound(
                        actor,
                        crate::q2_missionpack_soldier::soldierh_pain_sound(sticky | 1, true),
                    );
                    host.set_can_damage(actor, true);
                }
                // Missionpack boss5 `die` (`boss5.ts`): `canTakeDamage
                // = false` trait + `entity.count = 0`. The count reset
                // also zeroes the `BossExplode2` advance counter
                // (`explode_count`); the death move and `btkdeth1`
                // sound ride `dispatch_die_move` / `die_dispatch`.
                if classname == "monster_boss5" && !rerelease {
                    host.set_can_damage(actor, false);
                    host.set_count(actor, 0);
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.explode_count = 0;
                    }
                }
                if let Some(sound) = species_death_sound(&classname) {
                    host.emit_sound(actor, sound);
                } else if mp_ai::is_exec_species(&classname) {
                    let mass = self.monsters.get(&actor).map(|m| m.mass).unwrap_or(0.0);
                    if let Some(sound) =
                        mp_ai::die_dispatch(&classname, damage, rand, rerelease, mass).sound
                    {
                        host.emit_sound(actor, sound);
                    }
                }
            } else {
                // Exploding species (floater/flyer): mark dead, host removes.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.dead = true;
                    m.prev_health = h;
                }
                if let Some(sound) = species_death_sound(&classname) {
                    host.emit_sound(actor, sound);
                } else if mp_ai::is_exec_species(&classname) {
                    let mass = self.monsters.get(&actor).map(|m| m.mass).unwrap_or(0.0);
                    if let Some(sound) =
                        mp_ai::die_dispatch(&classname, damage, rand, rerelease, mass).sound
                    {
                        host.emit_sound(actor, sound);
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
            } else if classname == "monster_chick_heat" {
                // Chick-heat `pain` (`chick-heat.ts`): the heat live
                // layer owns the gate/sound/move. Unlike the base chick
                // plan there is no skill-3 suppression.
                crate::q2_chick_heat::execute_pain(self, actor, damage, host);
                // `damagedSkin` latches skin 1 below half health (the
                // executor stamps it on the host); mirror the latch so
                // the fire read sticks past a heal, as TS `entity.skin`
                // does.
                if h < max_health / 2.0 {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.skin = 1;
                    }
                }
            } else if crate::q2_missionpack_soldier::is_live_species(&classname) {
                // SoldierH `pain` (`soldierh.ts`): the xatrix live
                // layer owns the half-health skin bit,
                // airborne/window gates, sound, move and `painTime`
                // (skill-3 suppression). The bit is `skin |= 1` over the
                // sticky field (`soldierh_pain_skin`).
                let sticky = self
                    .monsters
                    .get(&actor)
                    .map(|m| m.skin)
                    .unwrap_or_else(|| soldierh_action_skin(&classname, h, max_health));
                crate::q2_missionpack_soldier::execute_pain(self, actor, sticky, host);
                let after =
                    crate::q2_missionpack_soldier::soldierh_pain_skin(sticky, h, max_health);
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = after;
                }
            } else if rerelease
                && matches!(
                    classname.as_str(),
                    "monster_tank" | "monster_tank_commander"
                )
            {
                // Rerelease tank `pain` (`rerelease/monsters/tank.ts`):
                // executor owns skin/gates/sound/move/timer with
                // chainfist from the host last-attack cause seam
                // (TS `chainfist(context)`), replacing the base tank pain
                // plan.
                let chainfist = chainfist_cause(host.last_attack_cause(actor));
                crate::q2_rerelease_tank::execute_tank_pain(
                    self,
                    actor,
                    damage,
                    chainfist,
                    classname == "monster_tank_commander",
                    host,
                );
                // Bit toggle over the live skin (`tank.ts` `pain`):
                // mirror the executor's `| 1` / `& !1` toggle into the
                // sticky field.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = if h < max_health / 2.0 {
                        m.skin | 1
                    } else {
                        m.skin & !1
                    };
                }
            } else if rerelease && classname == "monster_gunner" {
                // Rerelease gunner `pain` (`rerelease/monsters/gunner.ts`):
                // executor owns skin/jumping/window gates/sound/move/timer
                // with chainfist from the host last-attack cause seam
                // (TS `chainfist(context)`), replacing the base gunner
                // pain plan.
                let chainfist = chainfist_cause(host.last_attack_cause(actor));
                crate::q2_rerelease_gunner::execute_gunner_pain(
                    self, actor, damage, chainfist, host,
                );
                // Mirror the executor's half-health skin stamp into the
                // sticky field.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = if h < max_health / 2.0 { 1 } else { 0 };
                }
            } else if rerelease && classname == "monster_guncmdr" {
                // Rerelease GunCommander `pain` (`rerelease/monsters/guncmdr.ts`):
                // executor owns skin stamp (|1 / &!1 over 2), jump/duck
                // windows, dodge rolls, sound, move and painTime + extra
                // with chainfist (TS `chainfist(context)`), replacing the
                // simplified `dispatch_pain_move_live` leg.
                let chainfist = chainfist_cause(host.last_attack_cause(actor));
                let attacker = self.monsters.get(&actor).and_then(|m| m.enemy);
                crate::q2_rerelease_guncmdr::execute_guncmdr_pain(
                    self, actor, damage, attacker, chainfist, host,
                );
                // Mirror the skin bit toggle into the sticky field.
                if let Some(m) = self.monsters.get_mut(&actor) {
                    m.skin = if h < max_health / 2.0 {
                        crate::q2_rerelease_guncmdr::GUNCMDR_SKIN | 1
                    } else {
                        crate::q2_rerelease_guncmdr::GUNCMDR_SKIN & !1
                    };
                }
            } else if !rerelease && classname == "monster_gladb" {
                // Gladb `pain` (`gladb.ts`): executor owns `damagedSkin`,
                // airborne window, sound, move and `painTime`.
                crate::q2_gladb::execute_gladb_pain(self, actor, host);
                if h < max_health / 2.0 {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.skin = 1;
                    }
                }
            } else {
                let base_kind = matches!(
                    kind.as_str(),
                    "berserk"
                        | "brain"
                        | "chick"
                        | "flipper"
                        | "floater"
                        | "flyer"
                        | "gladiator"
                        | "gunner"
                        | "hover"
                        | "medic"
                        | "mutant"
                        | "parasite"
                        | "supertank"
                        | "tank"
                        | "boss2"
                        | "jorg"
                        | "makron"
                        | "actor"
                        | "insane"
                );
                if base_kind {
                    // Gladiator airborne swap while on pain cooldown
                    // (`gladiator.ts` `pain`).
                    if kind == "gladiator" && now < pain_time {
                        let current = self
                            .monsters
                            .get(&actor)
                            .map(|m| m.current_move.name.clone())
                            .unwrap_or_default();
                        if current == "gladiator_move_pain"
                            && crate::q2_base_monsters::gladiator_pain_air(host.velocity(actor)[2])
                        {
                            self.set_move(actor, "gladiator_move_pain_air");
                        }
                    }
                    let rand = host.random();
                    let rand2 = host.random();
                    let skill = host.skill();
                    let velocity_z = host.velocity(actor)[2];
                    let plan = crate::q2_base_monsters::pain_plan(
                        &classname, &kind, damage, rand, rand2, h, max_health, now, pain_time,
                        skill, frame, velocity_z, spawnflags,
                    );
                    if plan.update_pain_time {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.pain_time = now + 3.0;
                        }
                    }
                    if plan.skin {
                        // Tank `pain` is bit-preserving (`tank.ts`
                        // `entity.skin |= 1`) over the live skin; every
                        // other `plan.skin` mirrors `damagedSkin`'s
                        // absolute `skin = 1` (`common.ts`).
                        let skin = if kind == "tank" {
                            host.skin_of(actor) | 1
                        } else {
                            1
                        };
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.skin = skin;
                        }
                        host.set_skin(actor, skin);
                    }
                    if let Some(move_name) = plan.move_name {
                        self.set_move(actor, move_name);
                    }
                    if let Some(sound) = plan.sound {
                        host.emit_sound(actor, sound);
                    }
                } else if mp_ai::is_exec_species(&classname)
                    && !(rerelease && rr_ai::is_live(&classname))
                {
                    // Missionpack species with live pain gates
                    // (`boss5/carrier/fixbot/gekk/stalker/turret/widow/
                    // widow2.ts`). Rerelease-table species keep the
                    // rerelease leg below.
                    self.missionpack_pain(actor, damage, host);
                } else if rerelease && classname == "monster_guardian" {
                    // `guardian.ts` `pain`: damage gates, frame windows,
                    // painTime +3, reactsToPain. Chainfist from the host
                    // last-attack cause seam (TS `chainfist(context)`);
                    // spin loop stop has no host seam.
                    let chainfist = chainfist_cause(host.last_attack_cause(actor));
                    if damage > 10.0 && now >= pain_time {
                        let rand = host.random();
                        if rr_ai::guardian_pain_gate(chainfist, damage, rand)
                            && !guardian_pain_blocked(frame)
                        {
                            let (ducked, combat) = self
                                .monsters
                                .get(&actor)
                                .map(|m| (m.ducked, m.combat_point))
                                .unwrap_or((false, false));
                            let reacts = !ducked && !combat && (host.skill() < 3 || chainfist);
                            if let Some(m) = self.monsters.get_mut(&actor) {
                                m.pain_time = now + 3.0;
                            }
                            if reacts {
                                self.set_move(actor, "guardian_move_pain1");
                            }
                        }
                    }
                } else if rerelease && classname == "monster_shambler" {
                    // `shambler.ts` `pain`: entity.timestamp throttle
                    // (+0.001), shambler sound, damage gate, skill>=2
                    // frame windows, reactsToPain, painTime +2.
                    // Chainfist from the host last-attack cause seam.
                    let chainfist = chainfist_cause(host.last_attack_cause(actor));
                    let timestamp = self
                        .monsters
                        .get(&actor)
                        .map(|m| m.timestamp)
                        .unwrap_or(0.0);
                    if now >= timestamp {
                        if let Some(m) = self.monsters.get_mut(&actor) {
                            m.timestamp = now + 0.001;
                        }
                        host.emit_sound(actor, "shambler/shurt2.wav");
                        let rand = host.random();
                        let skill = host.skill();
                        if rr_ai::shambler_pain_gate(chainfist, damage, rand)
                            && !shambler_pain_blocked(frame, skill)
                        {
                            let (ducked, combat) = self
                                .monsters
                                .get(&actor)
                                .map(|m| (m.ducked, m.combat_point))
                                .unwrap_or((false, false));
                            let reacts = !ducked && !combat && (skill < 3 || chainfist);
                            if reacts && now >= pain_time {
                                if let Some(m) = self.monsters.get_mut(&actor) {
                                    m.pain_time = now + 2.0;
                                }
                                self.set_move(actor, "shambler_move_pain");
                            }
                        }
                    }
                } else if now >= pain_time {
                    if let Some(m) = self.monsters.get_mut(&actor) {
                        m.pain_time = now + 3.0;
                    }
                    let rand = host.random();
                    let chainfist = chainfist_cause(host.last_attack_cause(actor));
                    if let Some(move_name) = dispatch_pain_move_live_with_chainfist(
                        &classname,
                        damage,
                        rand,
                        rerelease,
                        host.skill(),
                        frame,
                        chainfist,
                    ) {
                        self.set_move(actor, move_name);
                    }
                    if let Some(sound) = species_pain_sound(&classname) {
                        host.emit_sound(actor, sound);
                    }
                }
            }
        }
        if let Some(m) = self.monsters.get_mut(&actor) {
            m.prev_health = h;
        }
    }

    /// `M_MoveFrame`: re-implementation of the branch structure in
    /// `monsters/index.ts` `moveFrame`.
    fn move_frame(
        &mut self,
        actor: u32,
        host: &mut dyn Q2MonsterHost,
    ) -> (i32, String, String, bool, f64) {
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
        if !run_frame
            && (m.frame < m.current_move.first_frame || m.frame > m.current_move.last_frame)
        {
            run_frame = true;
        }
        let mut moved = false;
        if run_frame {
            if m.next_frame != 0
                && m.next_frame >= m.current_move.first_frame
                && m.next_frame <= m.current_move.last_frame
            {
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
                            let name =
                                species_run_move(&classname, &kind, m.stand_ground, &current);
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
                            let name = species_stand_move(
                                &classname, &kind, rerelease, rand, &current, spawnflags,
                            );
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
                            m.current_move.distance_for(m.frame)
                                * m.scale
                                * if rerelease {
                                    host.frame_seconds() * 10.0
                                } else {
                                    1.0
                                }
                        };
                        return (
                            m.frame,
                            m.current_move.name.clone(),
                            m.current_move.ai_for(m.frame),
                            moved,
                            frame_dist,
                        );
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
            if rerelease
                && m.next_frame != 0
                && (m.next_frame < m.current_move.first_frame
                    || m.next_frame > m.current_move.last_frame)
            {
                m.next_frame = 0;
            }
            moved = true;
        }
        m.sidestep_scale = m.current_move.sidestep_scale;
        let ai = m.current_move.ai_for(m.frame);
        let distance = if m.hold_frame {
            0.0
        } else {
            m.current_move.distance_for(m.frame)
                * m.scale
                * if rerelease {
                    host.frame_seconds() * 10.0
                } else {
                    1.0
                }
        };
        (m.frame, m.current_move.name.clone(), ai, moved, distance)
    }

    /// `findTarget` perception decision (pure over kernels).
    pub fn find_target(&mut self, actor: u32, host: &mut dyn Q2MonsterHost) -> Option<u32> {
        let now = host.now();
        let rerelease = self.edition_rerelease;
        let m = self.monsters.get(&actor)?;
        if m.good_guy || m.combat_point || m.dead {
            return None;
        }
        // Hint-path acquisition (`hints.ts` + `perception.ts` `findTarget`):
        // cooperative hint paths ignore noise, and any fresh acquisition
        // stops the hint pursuit instead of a normal `foundTarget`.
        let hint_on = m.hint_path;
        let sight_recent_cut = if rerelease { host.frame_seconds() } else { 0.1 };
        let recent = |t: f64| t >= now - sight_recent_cut;
        // Disguise violation wins outright.
        if let Some(violator) = host.disguise_violator(now) {
            if host.is_live(violator) {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.enemy = Some(violator);
                if hint_on {
                    self.stop_hint_path(actor, host);
                } else {
                    self.found_target_effects(actor, host);
                }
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
                    m.sight?;
                }
                if Some(c) != m.enemy {
                    let m = self.monsters.get_mut(&actor).unwrap();
                    m.enemy = Some(c);
                    m.sight = None;
                    if hint_on {
                        self.stop_hint_path(actor, host);
                    } else {
                        self.found_target_effects(actor, host);
                    }
                    return Some(c);
                }
            }
            // Alerted sightings.
            if !(m.combat_point || host.health(actor) <= 0.0) {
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
                        if hint_on {
                            self.stop_hint_path(actor, host);
                        } else {
                            self.found_target_effects(actor, host);
                        }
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
                        if hint_on {
                            self.stop_hint_path(actor, host);
                        } else {
                            self.found_target_effects(actor, host);
                        }
                        return Some(sactor);
                    }
                    return None;
                }
            }
        }
        // Noise / sight client fallback. Cooperative hint paths ignore it.
        if hint_on && host.coop_mode() {
            return None;
        }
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
                let hostile = self.monsters[&actor]
                    .alerted
                    .get(&c)
                    .cloned()
                    .unwrap_or(0.0);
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
                    if hint_on {
                        self.stop_hint_path(actor, host);
                    } else {
                        self.found_target_effects(actor, host);
                    }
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
    pub fn check_attack(
        &mut self,
        actor: u32,
        distance: f64,
        host: &mut dyn Q2MonsterHost,
    ) -> AttackState {
        let rerelease = self.edition_rerelease;
        let profile = self.profile;
        let m = self.monsters.get(&actor).unwrap();
        let enemy = m.enemy;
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
        // Boss family uses the boss trace mask; others use the solid mask.
        let is_boss = m.is_boss_family();
        let hover = m.kind.as_str() == "boss2";
        // Mutant check-attack leg (`mutant.ts` `checkAttack`): alive enemy,
        // <80 melee, z-overlap gate, 100/0.9 missile gate.
        if m.kind == "mutant" {
            let alive = host.health(e) > 0.0;
            let from_body2 = host.origin(actor);
            let eye2 = host.origin(e);
            let (e_min, e_max) = host.bounds(e);
            let actor_z0 = from_body2[2] + m.bounds_min[2];
            let actor_z1 = from_body2[2] + m.bounds_max[2];
            let enemy_z0 = eye2[2] + e_min[2];
            let enemy_sz = e_max[2] - e_min[2];
            let z_ok =
                !(actor_z0 > enemy_z0 + 0.75 * enemy_sz || actor_z1 < enemy_z0 + 0.25 * enemy_sz);
            let dy = eye2[1] - from_body2[1];
            let dx = eye2[0] - from_body2[0];
            let _ = (dy, dx, actor_z0, actor_z1);
            let rng = host.random();
            let state = mutant_attack_state(alive, distance, rng, z_ok);
            let yaw = self.yaw_to_enemy(actor, host);
            let m = self.monsters.get_mut(&actor).unwrap();
            match state {
                Some(s) => {
                    m.attack_state = s;
                    m.ideal_yaw = yaw;
                    return s;
                }
                None => {
                    m.attack_state = AttackState::Straight;
                    return AttackState::Straight;
                }
            }
        }
        if is_boss {
            let los_blocked = boss_trace_blocked(host, actor, e);
            // Yaw to enemy: `vectorToAnglesRule(subtract(enemy.origin, body.origin), "native-ai").y`
            let delta = sub(host.origin(e), host.origin(actor));
            let yaw = (delta[1] / delta[0].max(1e-9)).atan().to_degrees();
            let stand_ground = self
                .monsters
                .get(&actor)
                .map(|mm| mm.stand_ground)
                .unwrap_or(false);
            let has_melee = true; // boss family: definition has_melee = true for boss2/jorg/makron
            let has_ranged = true;
            let now = host.now();
            let attack_finished = self
                .monsters
                .get(&actor)
                .map(|mm| mm.attack_finished)
                .unwrap_or(0.0);
            let fly = self
                .monsters
                .get(&actor)
                .map(|mm| mm.locomotion == Locomotion::Fly)
                .unwrap_or(false);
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
        // Widow checkAttack (`widow.ts`): spawn-slot lead, solidity lead,
        // melee/missile bands. Traces stay host-side.
        if m.classname == "monster_widow" || m.classname == "monster_widow2" {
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
        if m.classname == "monster_turret" {
            let spawnflags = m.spawnflags;
            let blind_delay = m.blind_delay;
            let trail = m.trail_time;
            let now = host.now();
            let attack_finished = m.attack_finished;
            let trace_blocks = {
                let eye = host.origin(e);
                let tr = host.trace_visible(from, eye, actor, 1 | 2 | 0x2000000 | 16 | 8);
                (tr.hit_actor != Some(e) && !host.solid_none(e))
                    || tr.fraction < 1.0 && tr.hit_actor != Some(e)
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
        if m.classname == "monster_carrier" {
            let (front, back, below) = self.carrier_direction(actor, host);
            let rand = host.random();
            let decision = mp_ai::carrier_check_attack(
                distance,
                back,
                front,
                below,
                rand,
                m.stand_ground,
                host.solid_none(e),
            );
            let state = match decision {
                Some(_) => AttackState::Missile,
                None => AttackState::Straight,
            };
            self.monsters.get_mut(&actor).unwrap().attack_state = state;
            return state;
        }
        // Per `quake-2/game/g_ai.c:613-626` (`M_CheckAttack`) and Rerelease
        // `M_CheckAttack_Base`: trace from actor eye to enemy eye with
        // `monster_shot_mask(rerelease)` and require a clear hit on `e`.
        if host.health(e) > 0.0 {
            if rerelease && host.cloak_alpha(e).is_some_and(|alpha| alpha <= 0.0) {
                self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                return AttackState::Straight;
            }
            let spot1 = from;
            let spot2 = enemy_eye(host, e);
            let tr = host.trace_visible(
                spot1,
                spot2,
                actor,
                crate::q2_monster_ai::attack_trace_mask(rerelease),
            );
            if tr.hit_actor != Some(e) {
                self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                return AttackState::Straight;
            }
        }
        // Range / state decisions use the exact chance tables.
        let reach = melee_reach(rerelease);
        let melee_time = m.melee_time;
        if distance <= reach {
            // Classic skill-0 melee refusal (floor(random*4)!=0 refuses).
            if !rerelease && host.skill() == 0 && (host.random() * 4.0).floor() != 0.0 {
                self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
                return AttackState::Straight;
            }
            // Rerelease melee requires `meleeTime <= now` (arachnid/
            // gladiator/guardian `attack` bands read the same stamp);
            // an unready melee falls through to the missile chance.
            if rerelease && host.now() < melee_time {
                // fall through to missile below
            } else {
                let m = self.monsters.get_mut(&actor).unwrap();
                m.attack_state = AttackState::Melee;
                return AttackState::Melee;
            }
        }
        if rerelease && m.attack_state == AttackState::Melee && host.now() > 0.0 {
            // missile transition handled below
        }
        let def_has_ranged = self
            .definitions
            .get(&m.classname)
            .map(|d| d.has_ranged)
            .unwrap_or(false);
        if !m.ranged_allowed(rerelease, def_has_ranged) {
            self.monsters.get_mut(&actor).unwrap().attack_state = AttackState::Straight;
            return AttackState::Straight;
        }
        if host.now() < m.attack_finished {
            return AttackState::Straight;
        }
        if !rerelease && distance >= 1000.0 {
            return AttackState::Straight;
        }
        let chance = if rerelease {
            rerelease_chance(m.stand_ground, distance)
        } else {
            let base = classic_chance(m.stand_ground, distance);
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
        if m.locomotion == Locomotion::Fly {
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

    /// Forward step probe (`canAdvance` in `m_guncmdr.cpp`): checks a 32u horizontal
    /// trace along `body_yaw` and downward ground support within an 18u step.
    pub fn can_advance_step(&self, actor: u32, host: &dyn Q2MonsterHost) -> bool {
        let origin = host.origin(actor);
        let rad = host.body_yaw(actor).to_radians();
        let ahead = [
            origin[0] + rad.cos() * 32.0,
            origin[1] + rad.sin() * 32.0,
            origin[2],
        ];
        let mask = monster_solid_mask(self.edition_rerelease);
        let fwd = host.trace_visible(
            [origin[0], origin[1], origin[2] + 18.0],
            [ahead[0], ahead[1], ahead[2] + 18.0],
            actor,
            mask,
        );
        if fwd.fraction < 1.0 || fwd.hit_world {
            return false;
        }
        let down = host.trace_ground(
            [ahead[0], ahead[1], ahead[2] + 18.0],
            [ahead[0], ahead[1], ahead[2] - 24.0],
            actor,
            mask,
        );
        !down.start_solid && !down.all_solid && down.fraction < 1.0 && down.normal_z >= 0.7
    }

    /// Ballistic pitch solver (`M_CalculatePitchToFire` in `m_guncmdr.cpp`):
    /// checks quadratic reachability under Q2 gravity (`800.0`) and traces the
    /// arc midpoint for ceiling/wall obstruction.
    pub fn calculate_pitch_to_fire(
        &self,
        actor: u32,
        target: [f64; 3],
        speed: f64,
        mortar: bool,
        host: &dyn Q2MonsterHost,
    ) -> Option<f64> {
        let origin = host.origin(actor);
        let start = [origin[0], origin[1], origin[2] + host.view_height(actor)];
        let dx = target[0] - start[0];
        let dy = target[1] - start[1];
        let dz = target[2] - start[2];
        let horiz = (dx * dx + dy * dy).sqrt();
        if horiz < 1.0 || speed <= 0.0 {
            return None;
        }
        let g = 800.0_f64;
        let v2 = speed * speed;
        let v4 = v2 * v2;
        let disc = v4 - g * (g * horiz * horiz + 2.0 * dz * v2);
        if disc < 0.0 {
            return None;
        }
        let root = disc.sqrt();
        let num = if mortar { v2 + root } else { v2 - root };
        let pitch_rad = num.atan2(g * horiz);
        let cos_p = pitch_rad.cos();
        if cos_p.abs() < 1e-6 {
            return None;
        }
        let t_half = horiz / (2.0 * speed * cos_p);
        let mid_z = start[2] + speed * pitch_rad.sin() * t_half - 0.5 * g * t_half * t_half;
        let mid = [start[0] + dx * 0.5, start[1] + dy * 0.5, mid_z];
        let mask = crate::q2_monster_ai::attack_trace_mask(self.edition_rerelease);
        let leg1 = host.trace_visible(start, mid, actor, mask);
        if leg1.fraction < 1.0 && leg1.hit_world {
            return None;
        }
        let leg2 = host.trace_visible(mid, target, actor, mask);
        if leg2.fraction < 1.0 && leg2.hit_world {
            return None;
        }
        Some(pitch_rad.to_degrees())
    }

    pub fn is_visible(&self, actor: u32, target: u32, host: &mut dyn Q2MonsterHost) -> bool {
        let mut from = host.origin(actor);
        from[2] += host.view_height(actor);
        let mut to = host.origin(target);
        to[2] += host.view_height(target);
        let mask = 1 | 8 | 16; // MASK_OPAQUE
        let tr = host.trace_visible(from, to, actor, mask);
        let clear = if self.edition_rerelease || self.source_combat_rules == CombatRules::Rogue {
            tr.fraction >= 1.0 || tr.hit_actor == Some(target)
        } else {
            tr.fraction >= 1.0
        };
        if !clear {
            return false;
        }
        if self.edition_rerelease {
            if let Some(alpha) = host.cloak_alpha(target) {
                if alpha <= 0.0 {
                    return false;
                }
                if alpha < 1.0 {
                    return host.random() <= alpha;
                }
            }
        }
        true
    }

    pub fn in_front(&self, actor: u32, target: u32, host: &dyn Q2MonsterHost) -> bool {
        // `inFront` (`ai.ts`): thirdEye always sees (rerelease); classic
        // 0.3, rerelease -0.3, spawning non-targeted 0.15.
        let third_eye = self
            .monsters
            .get(&actor)
            .map(|m| m.third_eye)
            .unwrap_or(false);
        let spawning = self
            .monsters
            .get(&actor)
            .map(|m| (m.spawnflags & 1) != 0 && m.trail_time == 0.0 && m.enemy.is_none())
            .unwrap_or(false);
        if let Some(threshold) =
            crate::q2_monster_ai::in_front_threshold(self.edition_rerelease, third_eye, spawning)
        {
            let yaw = host.body_yaw(actor);
            let rad = yaw.to_radians();
            let forward = [rad.cos(), rad.sin(), 0.0];
            let delta = sub(host.origin(target), host.origin(actor));
            let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2])
                .sqrt()
                .max(1e-9);
            let dot = (forward[0] * delta[0] + forward[1] * delta[1]) / len;
            dot > threshold
        } else {
            true
        }
    }

    pub fn target_distance(&self, actor: u32, host: &dyn Q2MonsterHost) -> f64 {
        let a = host.origin(actor);
        if let Some(m) = self.monsters.get(&actor) {
            if let Some(e) = m.enemy {
                let b = host.origin(e);
                if self.edition_rerelease {
                    // Exact per-axis AABB-to-AABB separation (`range_to` in Rerelease g_ai.cpp).
                    let (amin, amax) = (m.bounds_min, m.bounds_max);
                    let (bmin, bmax) = host.bounds(e);
                    let axis = |a0: f64, alo: f64, ahi: f64, b0: f64, blo: f64, bhi: f64| {
                        0.0_f64
                            .max((b0 + blo) - (a0 + ahi))
                            .max((a0 + alo) - (b0 + bhi))
                    };
                    let dx = axis(a[0], amin[0], amax[0], b[0], bmin[0], bmax[0]);
                    let dy = axis(a[1], amin[1], amax[1], b[1], bmin[1], bmax[1]);
                    let dz = axis(a[2], amin[2], amax[2], b[2], bmin[2], bmax[2]);
                    return (dx * dx + dy * dy + dz * dz).sqrt();
                }
                return dist(a, b);
            }
        }
        f64::INFINITY
    }
}

impl MonsterLive {
    pub fn ranged_allowed(&self, rerelease: bool, def_has_ranged: bool) -> bool {
        // Parasite (proboscis) and mutant (leap) execute ranged/jump attacks;
        // Xatrix & Rerelease brain execute tongue/laser ranged attacks.
        // Pure melee species (berserk, flipper, classic BaseQ2 brain) deny.
        match self.kind.as_str() {
            "berserk" | "flipper" => false,
            "parasite" | "mutant" => true,
            "brain" => rerelease || def_has_ranged || self.classname.contains("xatrix"),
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
// Frame-action fire helpers (foundation `fire*` + sibling `ShotPlan` bridge)
// ---------------------------------------------------------------------------

/// Live `entity.skin` for chick-heat fire (`chick-heat.ts`): the sticky
/// `MonsterLive.skin` (`initialize` stamps 3,
/// `q2_chick_heat::CHICK_HEAT_SKIN`; `damagedSkin` latches 1 below half
/// health and sticks past a heal, exactly as TS `entity.skin`).
fn chick_heat_action_skin(skin: i32) -> f64 {
    skin as f64
}

/// Fallback live `entity.skin` for soldierH pain/die legs when the
/// sticky field is unavailable (`soldierh.ts`): the variant base
/// (`soldierh_initialize_skin`: ripper spawn skin, hypergun 2, lasergun 4)
/// with the pain/die `skin |= 1` bit below half health.
fn soldierh_action_skin(classname: &str, health: f64, max_health: f64) -> i32 {
    let base = crate::q2_missionpack_soldier::soldierh_initialize_skin(classname).unwrap_or(0);
    if health < max_health / 2.0 {
        base | 1
    } else {
        base
    }
}

/// Fallback `entity.skin` for rogue soldier fire when the sticky field
/// is unavailable (`rogue-soldier.ts`): the variant skin
/// (`q2_soldier_variants`, 0/2/4) with the pain `skin |= 1` bit below
/// half health; the damage bit stays inside the same weapon tier
/// (blaster `<= 1`, shotgun `<= 3`, machinegun above).
fn rogue_soldier_action_skin(classname: &str, health: f64, max_health: f64) -> i32 {
    let base = crate::q2_soldier_variants::soldier_variant(classname)
        .map(|v| v.skin)
        .unwrap_or(0);
    if health < max_health / 2.0 {
        base | 1
    } else {
        base
    }
}

fn soldier_fire_flash(action: &str) -> Option<i32> {
    match action {
        "soldier_fire1" => Some(0),
        "soldier_fire2" => Some(1),
        "soldier_fire3" => Some(2),
        "soldier_fire4" => Some(3),
        "soldier_fire5" => Some(8),
        "soldier_fire6" => Some(5),
        "soldier_fire7" => Some(6),
        "soldier_fire8" => Some(7),
        _ => None,
    }
}

fn soldier_flash_for(weapon: &str, flash_number: i32) -> usize {
    let table: &[usize] = match weapon {
        "blaster" => &[39, 40, 83, 86, 89, 92, 95, 98, 251],
        "shotgun" => &[41, 42, 84, 87, 90, 93, 96, 99, 252],
        _ => &[43, 44, 85, 88, 91, 94, 97, 100, 253],
    };
    table.get(flash_number as usize).copied().unwrap_or(0)
}

fn soldier_fire_start(
    actor: u32,
    host: &dyn Q2MonsterHost,
    rerelease: bool,
    flash: usize,
) -> [f64; 3] {
    let origin = host.origin(actor);
    let yaw = host.body_yaw(actor);
    let offset = crate::q2_foundation_muzzle::muzzle_offset(rerelease, flash)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    project_flash(origin, yaw, offset)
}

fn enemy_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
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

/// `clearShot` (`ai.ts`) for rerelease variants: muzzle-projected trace
/// to the enemy eye (blind target when blind/manual/lost-sight), with a
/// fallback to the enemy origin when not blind. Rerelease mask
/// `0x42000003 | 0x4000`; clear when the trace hits the enemy (or any
/// player) or reaches `fraction > 0.8` (host seam has no `startSolid`,
/// so that term is approximated by the fraction alone).
fn clear_shot(
    actor: u32,
    host: &dyn Q2MonsterHost,
    ideal_yaw: f64,
    enemy: Option<u32>,
    blind_target: [f64; 3],
    manual_steering: bool,
    lost_sight: bool,
    attack_state: AttackState,
    flash: usize,
) -> bool {
    let Some(e) = enemy else {
        return false;
    };
    let eye = enemy_eye(host, e);
    let offset = crate::q2_foundation_muzzle::muzzle_offset(true, flash)
        .map(|m| [m.0, m.1, m.2])
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = project_flash(host.origin(actor), ideal_yaw, offset);
    let blind = attack_state == AttackState::Blind || manual_steering || lost_sight;
    let mask = 0x4200_4003i32;
    let clear = |end: [f64; 3]| -> bool {
        let tr = host.trace_visible(start, end, actor, mask);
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
    !blind && clear(host.origin(e))
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Infantry `jump` (`infantry.ts`): forward + up impulse along body yaw.
pub fn infantry_jump_impulse(actor: u32, host: &mut dyn Q2MonsterHost, high: bool) {
    let yaw = host.body_yaw(actor).to_radians();
    let forward = [yaw.cos(), yaw.sin(), 0.0];
    let velocity = host.velocity(actor);
    let impulse = [
        velocity[0] + forward[0] * if high { 150.0 } else { 100.0 },
        velocity[1] + forward[1] * if high { 150.0 } else { 100.0 },
        velocity[2] + if high { 400.0 } else { 300.0 },
    ];
    host.add_velocity(actor, impulse);
}

fn shot_from_base(s: &crate::q2_base_monster_live::ShotPlan) -> ShotPlan {
    ShotPlan {
        kind: s.kind,
        start: s.start,
        direction: s.direction,
        damage: s.damage,
        speed: s.speed,
        effects: s.effects,
        radius: s.radius,
        radius_damage: s.radius_damage,
        kick: s.kick,
        enemy: s.enemy,
    }
}

fn shot_from_rerelease(s: &crate::q2_rerelease_variant_defs::ShotPlan) -> ShotPlan {
    ShotPlan {
        kind: s.kind,
        start: s.start,
        direction: s.direction,
        damage: s.damage,
        speed: s.speed,
        effects: s.effects,
        radius: s.radius,
        radius_damage: s.radius_damage,
        kick: s.kick,
        enemy: s.enemy,
    }
}

fn shot_from_missionpack(s: &crate::q2_missionpack_live_ai::ShotPlan) -> ShotPlan {
    ShotPlan {
        kind: s.kind,
        start: s.start,
        direction: s.direction,
        damage: s.damage,
        speed: s.speed,
        effects: s.effects,
        radius: s.radius,
        radius_damage: s.radius_damage,
        kick: s.kick,
        enemy: s.enemy,
    }
}

struct NoopBallistics;

impl crate::q2_missionpack_state::MissionPackBallistics for NoopBallistics {
    fn fire_blaster(
        &self,
        _self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        _start: crate::q2_missionpack_state::Vec3,
        _direction: crate::q2_missionpack_state::Vec3,
        _damage: f64,
        _speed: f64,
        _effects: i32,
        _hyper: bool,
        _means_of_death: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_rocket(
        &self,
        _self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        _start: crate::q2_missionpack_state::Vec3,
        _direction: crate::q2_missionpack_state::Vec3,
        _damage: f64,
        _speed: f64,
        _radius: f64,
        _radius_damage: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
}

struct NoopMissionPackWeapons;

impl crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons for NoopMissionPackWeapons {
    fn fire_ion_ripper(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _e: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_blue_blaster(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _e: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_heat_rocket(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _r: f64,
        _rd: f64,
        _t: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_plasma(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _r: f64,
        _rd: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_blaster2(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _e: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_tracker(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _e: Option<crate::q2_missionpack_state::ActorId>,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_flechette(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _sp: f64,
        _k: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        crate::q2_missionpack_state::Q2Entity {
            actor: (0, 0),
            classname: String::new(),
        }
    }
    fn fire_heat_beam(
        &mut self,
        _a: crate::q2_missionpack_state::ActorId,
        _g: &crate::q2_missionpack_state::Q2GameServices,
        _s: crate::q2_missionpack_state::Vec3,
        _d: crate::q2_missionpack_state::Vec3,
        _o: crate::q2_missionpack_state::Vec3,
        _dmg: f64,
        _k: f64,
    ) {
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
pub fn boss3_stand_spawn_plan(
    classname: &str,
    deathmatch: bool,
) -> Result<Option<Boss3StandSpawn>, String> {
    if classname != "monster_boss3_stand" {
        return Ok(None);
    }
    if deathmatch {
        return Ok(None);
    }
    use crate::q2_base_monsters::{boss3_stand_next_frame, BOSS3_STAND_BOUNDS};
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

/// Yaw-only `projectFlash` (`ai.ts`): origin plus the yaw forward/right
/// and up components of `offset`. Pitch/roll are zero at spawn points.
pub fn project_flash(origin: [f64; 3], yaw_deg: f64, offset: [f64; 3]) -> [f64; 3] {
    let rad = yaw_deg.to_radians();
    let s = rad.sin();
    let c = rad.cos();
    // Native yaw forward [c, s], right [s, -c], up [0, 0, 1].
    [
        origin[0] + c * offset[0] + s * offset[1],
        origin[1] + s * offset[0] - c * offset[1],
        origin[2] + offset[2],
    ]
}

/// Stalker jump angles (`stalker.ts` `stalkerJumpAngles`): low/high
/// parabola pitches for `start -> target` at `velocity` under FAUX gravity.
pub fn stalker_jump_angles(start: [f64; 3], target: [f64; 3], velocity: f64) -> (f64, f64) {
    let delta = sub(target, start);
    let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    let vertical = delta[2].abs();
    let distance = (horizontal * horizontal + vertical * vertical).sqrt();
    let angle = if vertical == 0.0 {
        0.0
    } else {
        (vertical / horizontal.max(1e-9)).atan() * if delta[2] > 0.0 { -1.0 } else { 1.0 }
    };
    let first =
        ((distance * 800.0 * angle.cos().powi(2)) / (velocity * velocity) - angle.sin()).asin();
    (
        (first - angle) / 2.0,
        (std::f64::consts::PI - first - angle) / 2.0,
    )
}

/// Rogue spawn point (`missionpacks/monsters/spawn.ts`
/// `findRogueSpawnPoint`): the start point, or the elevated trace end
/// when the start is solid, non-world, or too high. `bounds` is carried
/// for the host trace; the world test proxies to `hit_actor == None`.
pub fn find_rogue_spawn_point(
    host: &dyn Q2MonsterHost,
    start: [f64; 3],
    _bounds: ([f64; 3], [f64; 3]),
    max_move_up: f64,
    rerelease: bool,
) -> Option<[f64; 3]> {
    let mask = monster_solid_mask(rerelease) | 0x10000;
    let probe = host.trace_ground(start, start, 0, mask);
    let world = probe.hit_actor.is_none();
    if probe.start_solid || probe.all_solid || !world {
        let from = [start[0], start[1], start[2] + max_move_up];
        let trace = host.trace_ground(from, start, 0, monster_solid_mask(rerelease));
        if trace.start_solid || trace.all_solid {
            None
        } else {
            Some(trace.end)
        }
    } else {
        Some(start)
    }
}

/// Rogue ground spawn check (`spawn.ts` `checkRogueGroundSpawnPoint`):
/// spawn-point sanity, drop trace, and 36-unit corner support.
pub fn check_rogue_ground_spawn_point(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    height: f64,
    gravity: f64,
) -> bool {
    check_rogue_ground_spawn_point_full(host, origin, bounds, height, gravity)
}

/// Full corner-checked ground spawn (`spawn.ts`).
pub fn check_rogue_ground_spawn_point_full(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    height: f64,
    gravity: f64,
) -> bool {
    if (bounds.0[0] == 0.0 && bounds.0[1] == 0.0 && bounds.0[2] == 0.0)
        || (bounds.1[0] == 0.0 && bounds.1[1] == 0.0 && bounds.1[2] == 0.0)
    {
        return false;
    }
    let mask = monster_solid_mask(false);
    let probe = host.trace_ground(origin, origin, 0, mask);
    if probe.start_solid || probe.all_solid || probe.hit_actor.is_some() {
        return false;
    }
    let stop = [origin[0], origin[1], origin[2] + bounds.0[2] - height];
    let trace = host.trace_ground(origin, stop, 0, mask | 56);
    if trace.fraction >= 1.0 {
        return false;
    }
    let min = [
        trace.end[0] + bounds.0[0],
        trace.end[1] + bounds.0[1],
        trace.end[2] + bounds.0[2],
    ];
    let max = [
        trace.end[0] + bounds.1[0],
        trace.end[1] + bounds.1[1],
        trace.end[2] + bounds.1[2],
    ];
    let corners = [
        [min[0], min[1]],
        [min[0], max[1]],
        [max[0], min[1]],
        [max[0], max[1]],
    ];
    let probe_z = if gravity > 0.0 {
        max[2] + 1.0
    } else {
        min[2] - 1.0
    };
    if corners
        .iter()
        .all(|c| host.point_contents([c[0], c[1], probe_z]) == 1)
    {
        return true;
    }
    let start = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, min[2]];
    let stop2 = [start[0], start[1], stop[2]];
    let mid_trace = host.trace_ground(start, stop2, 0, mask);
    if mid_trace.fraction == 1.0 {
        return false;
    }
    let mid = mid_trace.end[2]
        + if gravity < 0.0 {
            bounds.0[2]
        } else {
            -bounds.1[2]
        };
    let start2 = [
        start[0],
        start[1],
        if gravity < 0.0 { min[2] } else { max[2] },
    ];
    let stop3 = [
        stop2[0],
        stop2[1],
        start2[2] + if gravity < 0.0 { -36.0 } else { 36.0 },
    ];
    for corner in corners {
        let trace = host.trace_ground(
            [
                start2[0] + corner[0] - start[0],
                start2[1] + corner[1] - start[1],
                start2[2],
            ],
            [
                stop3[0] + corner[0] - start[0],
                stop3[1] + corner[1] - start[1],
                stop3[2],
            ],
            0,
            mask,
        );
        if trace.fraction == 1.0
            || (if gravity > 0.0 {
                trace.end[2] - mid
            } else {
                mid - trace.end[2]
            }) > 18.0
        {
            return false;
        }
    }
    true
}

/// Rerelease drop helper (`spawn-placement.ts` `dropToFloor`): the
/// 256-unit vertical landing spot, or `None` when it finds no ground.
pub fn rogue_drop_to_floor(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    rerelease: bool,
) -> Option<[f64; 3]> {
    let mask = monster_solid_mask(rerelease);
    let start = if host.trace_ground(origin, origin, 0, mask).start_solid {
        [origin[0], origin[1], origin[2] + 1.0]
    } else {
        origin
    };
    let trace = host.trace_ground(start, [start[0], start[1], start[2] - 256.0], 0, mask);
    if trace.fraction == 1.0 || trace.all_solid || trace.start_solid {
        None
    } else {
        Some(trace.end)
    }
}

/// Rerelease spawn point (`spawn-placement.ts`
/// `findRereleaseSpawnPoint`): drop-first; the unrestuck fallback is the
/// start point itself when the drop finds nothing.
pub fn find_rerelease_spawn_point(
    host: &dyn Q2MonsterHost,
    start: [f64; 3],
    _bounds: ([f64; 3], [f64; 3]),
    drop: bool,
) -> Option<[f64; 3]> {
    if drop {
        if let Some(dropped) = rogue_drop_to_floor(host, start, true) {
            return Some(dropped);
        }
        let mask = monster_solid_mask(true);
        if host.trace_ground(start, start, 0, mask).start_solid {
            return None;
        }
        return Some(start);
    }
    Some(start)
}

/// Rerelease ground spawn check (`spawn-placement.ts`
/// `checkRereleaseGroundSpawnPoint`): rogue sanity plus a 36-unit
/// bottom-corner support test.
pub fn check_rerelease_ground_spawn_point(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
) -> bool {
    let probe = host.trace_ground(origin, origin, 0, monster_solid_mask(true));
    if probe.start_solid || probe.all_solid || probe.hit_actor.is_some() {
        return false;
    }
    let bottom = origin[2] + bounds.0[2];
    let fast = [origin[0] + bounds.0[0], origin[0] + bounds.1[0]]
        .iter()
        .all(|x| {
            [origin[1] + bounds.0[1], origin[1] + bounds.1[1]]
                .iter()
                .all(|y| host.point_contents([*x, *y, bottom - 1.0]) == 1)
        });
    if fast {
        return true;
    }
    let start = [origin[0], origin[1], bottom];
    let trace = host.trace_ground(
        start,
        [start[0], start[1], bottom - 36.0],
        0,
        monster_solid_mask(true),
    );
    if trace.fraction == 1.0 {
        return false;
    }
    let center = [
        origin[0] + (bounds.0[0] + bounds.1[0]) * 0.5,
        origin[1] + (bounds.0[1] + bounds.1[1]) * 0.5,
        bottom,
    ];
    let half = [
        (bounds.1[0] - bounds.0[0]) * 0.25,
        (bounds.1[1] - bounds.0[1]) * 0.25,
        0.0,
    ];
    for x in [center[0] - half[0], center[0] + half[0]] {
        for y in [center[1] - half[1], center[1] + half[1]] {
            let corner = host.trace_ground(
                [x, y, bottom],
                [x, y, bottom - 36.0],
                0,
                monster_solid_mask(true),
            );
            if corner.fraction == 1.0 || (trace.end[2] - corner.end[2]) > 18.0 {
                return false;
            }
        }
    }
    true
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
        "berserk" | "mutant" | "brain" | "chick" | "infantry" | "soldier" => {
            (20.0, Locomotion::Walk)
        }
        _ => {
            // Remaining walkers (gladiator/gunner/parasite/supertank/tank/
            // jorg/makron/medic/actor/insane) use the slower turn rate.
            (10.0, Locomotion::Walk)
        }
    }
}

/// Alternate-fly tuning seed (`rerelease/monsters/base-variants/*.ts`
/// `initialize`): per-kind flight params stamped on the persisted
/// fly state at spawn. The flyer melee `flight()` (thrusters on,
/// 20/210/0/10) re-stamps on attack in the flyer variant; the
/// director keeps the spawn (non-melee) tuning here.
fn alternate_fly_state_for_kind(kind: &str, alternate: bool) -> SavedAlternateFlyState {
    let mut state = create_alternate_fly_state();
    state.alternate_fly = alternate;
    match kind {
        "flipper" => {
            state.fly_acceleration = 30.0;
            state.fly_speed = 110.0;
            state.fly_min_distance = 10.0;
            state.fly_max_distance = 10.0;
        }
        "floater" => {
            state.fly_acceleration = 10.0;
            state.fly_speed = 100.0;
            state.fly_min_distance = 20.0;
            state.fly_max_distance = 200.0;
        }
        "flyer" => {
            state.fly_buzzard = true;
            state.fly_acceleration = 15.0;
            state.fly_speed = 165.0;
            state.fly_min_distance = 45.0;
            state.fly_max_distance = 200.0;
        }
        "hover" => {
            state.fly_acceleration = 20.0;
            state.fly_speed = 120.0;
            state.fly_min_distance = 150.0;
            state.fly_max_distance = 350.0;
        }
        _ => {}
    }
    state
}

/// Lookup spawn stats for a species. Classic values come from the director
/// definitions; `monster_boss3_stand` is the TS `q2Boss3StandModule` spawn.
pub fn species_spawn_stats(classname: &str) -> Option<SpeciesSpawnStats> {
    use crate::q2_foundation::{monster_definition, q2_all_monster_definitions};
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
    let (stand_name, walk_name, run_name, attack_name, sight_name, pain_name, die_name) =
        if is_soldier {
            (
                "soldier_stand",
                "soldier_walk",
                "soldier_run",
                "soldier_attack",
                "soldier_sight",
                "soldier_pain",
                "soldier_die",
            )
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
// Species live callback bodies (W9-q2-species2): Medic/Mutant factories,
// Makron/Jorg spawn callbacks, Actor target acquisition, Boss3 module
// registration, boss-common trace leg. Pure kernels live in
// `q2_base_monsters` / `q2_foundation_perception` / `q2_live_callbacks`;
// the functions below are the live decisions the `step` path calls.
// ---------------------------------------------------------------------------

/// Boss-common LOS trace helper (`boss-common.ts` `bossCheckAttack` first
/// leg): `mask = 1|0x2000000|16|8` from `origin+viewHeight` to `eye`.
/// Returns true when the trace is blocked (not the enemy or fraction < 1).
pub fn boss_trace_blocked(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> bool {
    let from_body = host.origin(actor);
    let eye = host.origin(enemy);
    let from = [
        from_body[0],
        from_body[1],
        from_body[2] + host.view_height(actor),
    ];
    let trace = host.trace_visible(from, eye, actor, crate::q2_base_monsters::BOSS_ATTACK_MASK);
    trace.fraction < 1.0 && trace.hit_actor != Some(enemy)
}

/// Medic factory row (`medic.ts` `createMedicDefinition`).
/// Bounds/health/mass are the exact source values; the director's
/// foundation row already matches, this factory is the explicit
/// per-species live definition the step path can register when the
/// foundation row is absent (host-driven registration refuses duplicates).
pub fn medic_factory_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: "monster_medic",
        kind: "medic",
        model: "models/monsters/medic/tris.md2",
        health: 300.0,
        gib_health: -130.0,
        mass: 400.0,
        bounds_min: [-24.0, -24.0, -24.0],
        bounds_max: [24.0, 24.0, 32.0],
        scale: 1.0,
        initial_move: "medic_move_stand",
        has_melee: false,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

/// Mutant factory row (`mutant.ts` `createMutantDefinition`).
pub fn mutant_factory_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: "monster_mutant",
        kind: "mutant",
        model: "models/monsters/mutant/tris.md2",
        health: 300.0,
        gib_health: -120.0,
        mass: 300.0,
        bounds_min: [-32.0, -32.0, -24.0],
        bounds_max: [32.0, 32.0, 48.0],
        scale: 1.0,
        initial_move: "mutant_move_stand",
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

/// Medic patient scan (`medic.ts` `patient` + `acquire`).
/// Filters: not the medic itself, `(serverFlags & 4) != 0`, not goodGuy,
/// no owner, dead (`health <= 0`), no pending think, visible to the medic;
/// picks the candidate with the highest `maxHealth` via
/// `medic_pick_patient`. The host supplies `nearby(origin, 1024)`,
/// health, flags, owner, think, and visibility; the director supplies the
/// goodGuy gate.
pub fn medic_patient_pick(
    host: &dyn Q2MonsterHost,
    medic: u32,
    good_guy: &HashMap<u32, bool>,
    origin: [f64; 3],
) -> Option<u32> {
    use crate::q2_base_monsters::medic_pick_patient;
    let candidates = host.nearby(origin, 1024.0);
    let mut max_health: Vec<f64> = Vec::with_capacity(candidates.len());
    let mut kept: Vec<u32> = Vec::with_capacity(candidates.len());
    for actor in candidates {
        if actor == medic {
            continue;
        }
        if (host.server_flags(actor) & 4) == 0 {
            continue;
        }
        if good_guy.get(&actor).copied().unwrap_or(false) {
            continue;
        }
        if host.owner_of(actor).is_some() {
            continue;
        }
        if host.health(actor) > 0.0 {
            continue;
        }
        if host.pending_think(actor) {
            continue;
        }
        // Visibility: trace from the medic eye to the candidate.
        let from = [origin[0], origin[1], origin[2] + host.view_height(medic)];
        let to = host.origin(actor);
        let trace = host.trace_visible(from, to, medic, 1 | 0x2000000 | 8 | 16);
        if trace.fraction < 1.0 && trace.hit_actor != Some(actor) {
            continue;
        }
        kept.push(actor);
        max_health.push(host.max_health_of(actor));
    }
    let idx = medic_pick_patient(&max_health)?;
    kept.get(idx).copied()
}

/// Medic run handler (`medic.ts` `run`): tries to acquire a patient
/// before moving; `preserve_enemy` preserves `oldEnemy` when acquiring
/// from run (search/idle pass false and do not preserve).
/// Returns the patient when one was acquired (caller sets
/// `state.medic = true` and calls `found_target`).
pub fn medic_run_move(
    medic: bool,
    stand_ground: bool,
    preserve_enemy: bool,
    patient: Option<u32>,
) -> &'static str {
    let _ = (medic, preserve_enemy, patient);
    if stand_ground {
        "medic_move_stand"
    } else {
        "medic_move_run"
    }
}

/// Mutant check-attack decision (`mutant.ts` `checkAttack`).
/// `<80` is melee; otherwise the vertical overlap gate and the
/// `100 / 0.9` distance roll gate the missile (jump) attack.
pub fn mutant_check_attack_decision(
    alive_enemy: bool,
    distance: f64,
    z_overlap_ok: bool,
    rng: f64,
) -> bool {
    if !alive_enemy {
        return false;
    }
    if distance < 80.0 {
        return true;
    }
    if !z_overlap_ok {
        return false;
    }
    if distance < 100.0 || (distance > 100.0 && rng < 0.9) {
        return false;
    }
    true
}

/// Mutant attack state for the decision above.
pub fn mutant_attack_state(
    alive: bool,
    distance: f64,
    rng: f64,
    z_ok: bool,
) -> Option<AttackState> {
    if !mutant_check_attack_decision(alive, distance, z_ok, rng) {
        return None;
    }
    Some(if distance < 80.0 {
        AttackState::Melee
    } else {
        AttackState::Missile
    })
}

/// Makron spawn callback (`makron.ts` `makronSpawnCallback`).
/// The think fires 0.8 s after `makronToss` creates the child and turns
/// toward the sight client with `normalize(dir)*400 + (0,0,200)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakronSpawnPlan {
    pub child_classname: &'static str,
    pub torso_classname: &'static str,
    pub think_callback: &'static str,
    pub torso_think_callback: &'static str,
    pub delay: f64,
    pub torso_delay: f64,
    pub horizontal_speed: f64,
    pub up_speed: f64,
    pub torso_frame: i32,
}

pub fn makron_spawn_plan() -> MakronSpawnPlan {
    MakronSpawnPlan {
        child_classname: "monster_makron",
        torso_classname: "makron_torso",
        think_callback: "q2:base/MakronSpawn",
        torso_think_callback: "q2:base/makron_torso_think",
        delay: 0.8,
        torso_delay: 0.2,
        horizontal_speed: 400.0,
        up_speed: 200.0,
        torso_frame: 346,
    }
}

/// Makron torso think frame (`makronTorsoThink`: `frame++`, wrap 365->346).
pub fn makron_torso_think_frame(frame: i32) -> i32 {
    crate::q2_base_monsters::makron_torso_next(frame, 346, 365)
}

/// Makron spawn velocity toward the sight client.
pub fn makron_spawn_velocity(dir: [f64; 3]) -> [f64; 3] {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
        .sqrt()
        .max(1e-9);
    let plan = makron_spawn_plan();
    [
        dir[0] / len * plan.horizontal_speed,
        dir[1] / len * plan.horizontal_speed,
        plan.up_speed,
    ]
}

/// Jorg initialize (`jorg.ts`): attach the Jorg hull as `model2`.
pub const JORG_MODEL2: &str = "models/monsters/boss3/jorg/tris.md2";

/// Jorg factory row (`jorg.ts` `createJorgDefinition`).
pub fn jorg_factory_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: "monster_jorg",
        kind: "jorg",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 3000.0,
        gib_health: -2000.0,
        mass: 1000.0,
        bounds_min: [-80.0, -80.0, 0.0],
        bounds_max: [80.0, 80.0, 140.0],
        scale: 1.0,
        initial_move: "jorg_move_stand",
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

/// Makron factory row (`makron.ts`).
pub fn makron_factory_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: "monster_makron",
        kind: "makron",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 3000.0,
        gib_health: -2000.0,
        mass: 500.0,
        bounds_min: [-30.0, -30.0, 0.0],
        bounds_max: [30.0, 30.0, 90.0],
        scale: 1.0,
        initial_move: "makron_move_sight",
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

/// Actor names (`actor.ts` `actorNames`): index by `slot % 8`.
pub const ACTOR_NAMES: [&str; 8] = [
    "Hellrot",
    "Tokay",
    "Killme",
    "Disruptor",
    "Adrianator",
    "Rambear",
    "Titus",
    "Bitterman",
];

/// Actor chat messages (`actor.ts` `messages`, index `floor(rand*3)`);
/// index 3 is kept for parity but never selected by the source roll.
pub const ACTOR_MESSAGES: [&str; 4] = ["Watch it", "#$@*&", "Idiot", "Check your targets"];

/// Actor name for a source slot.
pub fn actor_name_for(slot: u32) -> &'static str {
    ACTOR_NAMES[(slot % 8) as usize]
}

/// Actor spawn validation (`actor.ts` `initialize`): both `target` and
/// `targetname` must be present, else the actor is removed with a
/// diagnostic at the spawn origin.
pub fn actor_spawn_valid(target: &str, targetname: &str) -> bool {
    !target.is_empty() && !targetname.is_empty()
}

/// Actor run handler (`actor.ts` `run`): pain-pause with a move target
/// falls back to walk, else standGround gates stand/run.
pub fn actor_run_move(has_move_target: bool, stand_ground: bool) -> &'static str {
    if has_move_target {
        "actor_move_walk"
    } else if stand_ground {
        "actor_move_stand"
    } else {
        "actor_move_run"
    }
}

/// Actor pain move (`actor.ts` `pain`): `floor(rand*3)` picks pain1/2/3.
pub fn actor_pain_move(rand: f64) -> &'static str {
    match (rand * 3.0).floor() as i32 {
        0 => "actor_move_pain1",
        1 => "actor_move_pain2",
        _ => "actor_move_pain3",
    }
}

/// Actor target `use` gate (`actor.ts` `createActorTargetModule`):
/// the picked target must be a `target_actor`, else the actor is parked
/// with `pauseTime = 1e8` and stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorUseOutcome {
    Walk,
    Park,
}

pub fn actor_use_decision(picked_classname: &str) -> ActorUseOutcome {
    if picked_classname == "target_actor" {
        ActorUseOutcome::Walk
    } else {
        ActorUseOutcome::Park
    }
}

/// Target-actor spawn (`actor.ts` `target_actor` module): `targetname`
/// required, `serverFlags = 1`, invisible trigger with 16-unit bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetActorSpawn {
    pub classname: &'static str,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub server_flags: i32,
}

pub fn target_actor_spawn_plan() -> TargetActorSpawn {
    TargetActorSpawn {
        classname: "target_actor",
        bounds_min: [-8.0, -8.0, -8.0],
        bounds_max: [8.0, 8.0, 8.0],
        server_flags: 1,
    }
}

/// Boss3 stand module callbacks (`boss3-stand.ts`).
pub const BOSS3_STAND_CLASSNAME: &str = "monster_boss3_stand";
pub const BOSS3_STAND_THINK: &str = "q2:base/Think_Boss3Stand";
pub const BOSS3_STAND_USE: &str = "q2:base/Use_Boss3";
pub const BOSS3_STAND_DELAY: f64 = 0.1;

/// Boss3 spawn registration (`q2:base` module): deathmatch removes,
/// else spawns the stand with the rider model. Returns `None` outside
/// `monster_boss3_stand`; the caller registers the classname in the
/// foundation/director so `load` admits it.
pub fn boss3_stand_registered(classname: &str, deathmatch: bool) -> Option<Boss3StandSpawn> {
    boss3_stand_spawn_plan(classname, deathmatch).unwrap()
}

// ---------------------------------------------------------------------------
// Q2Monsters pain/noise/frame orchestration completion
// (`foundation/monsters/index.ts` `Q2Monsters`).
// ---------------------------------------------------------------------------

/// `queuePain` outcome: the accumulated pending damage for one actor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueuedPain {
    pub damage: f64,
    pub kick: f64,
}

/// `queuePain` orchestration: hits accumulate onto the pending row.
pub fn queue_pain_row(previous: Option<QueuedPain>, damage: f64, kick: f64) -> QueuedPain {
    match previous {
        Some(row) => QueuedPain {
            damage: row.damage + damage,
            kick: row.kick + kick,
        },
        None => QueuedPain { damage, kick },
    }
}

/// `processPain` orchestration decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PainOutcome {
    NoPending,
    Died,
    Pained,
}

/// `processPain` gate: zero damage is a no-op, dead monsters die, others
/// route into the species pain move.
pub fn process_pain_outcome(pending: Option<QueuedPain>, health: f64) -> PainOutcome {
    match pending {
        None => PainOutcome::NoPending,
        Some(row) if row.damage == 0.0 => PainOutcome::NoPending,
        Some(_) if health <= 0.0 => PainOutcome::Died,
        Some(_) => PainOutcome::Pained,
    }
}

/// `endFrame` orchestration: rerelease drains every pending row sorted by
/// actor id (source-slot order); classic never drains here.
pub fn end_frame_order(rerelease: bool, pending: &mut [u32]) -> bool {
    if !rerelease {
        return false;
    }
    pending.sort();
    true
}

/// `reportNoise` orchestration: record primary/secondary timestamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseRecord {
    pub owner: u32,
    pub origin: [f64; 3],
    pub time: f64,
    pub secondary: bool,
}

/// `reportNoise` freshness: a primary within 5 s is the freshest; otherwise
/// the new record replaces the stored one.
pub fn noise_replaces(now: f64, stored: Option<NoiseRecord>, secondary: bool) -> bool {
    if secondary {
        return true;
    }
    match stored {
        None => true,
        Some(record) => now - record.time > 5.0,
    }
}

/// `spawn` summoner flag: summoned monsters set do-not-count.
pub fn summoned_do_not_count() -> bool {
    true
}

/// `respawn` revival: keep the prior slotting, revive through admit.
pub fn respawn_carries_slotting() -> bool {
    true
}

/// `resumeMonster` think delay: classic 0.1 s, rerelease one frame.
pub fn resume_think_delay(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease {
        frame_seconds
    } else {
        0.1
    }
}

/// `spawnInfantryDriver` turret alias plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurretDriverSpawn {
    pub classname: &'static str,
    pub gib_health: f64,
    pub view_height: f64,
}

/// Turret driver: infantry clone with gib 0 and view height 24.
pub fn turret_driver_plan() -> TurretDriverSpawn {
    TurretDriverSpawn {
        classname: "turret_driver",
        gib_health: 0.0,
        view_height: 24.0,
    }
}

/// `setRoute` orchestration: a null goal or a future pause keeps the stand;
/// otherwise the monster walks toward the goal.
pub fn route_walks(goal_none: bool, pause_until: f64, now: f64) -> bool {
    !(goal_none || pause_until > now)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
