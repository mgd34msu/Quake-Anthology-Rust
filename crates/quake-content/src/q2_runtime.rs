// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 live foundation runtime. In-crate equivalent of
//! `src/content/q2/foundation/runtime.ts` (`Q2Foundation`),
//! `src/content/q2/foundation/host.ts` (`Q2FoundationHost`, `Q2Entity`),
//! `src/content/q2/foundation/entity-services.ts` (`Q2EntityServices`)
//! spawn lifecycle, `src/content/q2/base/entities/index.ts`
//! (`Q2BaseEntityModule`), `src/content/q2/base/monsters/index.ts`
//! (`q2ClassicBaseMonsterDefinitions`) and
//! `src/content/q2/base/player/index.ts` + `character.ts` + `types.ts`
//! (`Q2Players`, `Q2CharacterActor`, `Q2PlayerState`).
//!
//! `quake-content` does not depend on `quake-world` / `quake-guest`
//! (the dependency would cycle through `quake-persistence`), so the
//! TS `Q2FoundationHost` authorities — session actor registry
//! (`host.actors`), shared body table (`host.bodies`), callback table
//! (`host.callbacks`), combat authority (`host.combat`), movement
//! (`host.setMotion` / `host.weaponBehavior`) — are executed through
//! the defaulted authority seams on [`Q2Host`] in this module. A
//! session host implements those seams over the shared tables;
//! [`MockQ2Host`] implements them in memory; hosts that implement
//! only the original core methods keep the in-crate fallbacks
//! documented per seam (entity fields as body/health truth).

use std::collections::{HashMap, HashSet};

use quake_contracts::gameplay::{AttackProvenance, AttackProvenanceCause, SourceDamageModifier};
use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, OwnedActor};
use quake_contracts::time::SourceTime;
use quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate;

use crate::q2_callbacks::{CallbackFamily, Q2CallbackLive, Q2CallbackWorld, Q2ThinkOutcome};
use crate::q2_character::{eye_height, gib_velocity, respawn_ready, GIB_HEALTH, RESPAWN_DELAY};
use crate::q2_ctf_runtime::{
    default_rules as ctf_default_rules, Q2Ctf, CTF_DIE, CTF_THINK, CTF_TOUCH,
};
use crate::q2_deathball::{
    DeathballCheckpoint, DeathballLive, DeathballState, BALL_CLASSNAME, BALL_START_CLASSNAME,
    DEATHBALL_DIE, DEATHBALL_PAIN, DEATHBALL_THINK, DEATHBALL_TOUCH,
};
use crate::q2_entities::{
    entity_kind, inhibit_q2_spawn, integer_field, number_field, parse_q2_entities, team_name,
    vector_field, Q2EntityKind, Q2SpawnFields, TEAM_MEMBER_FLAG,
};
use crate::q2_entity_services::{
    allocated_slot, areaportal_skip, can_damage_destination, can_damage_needs_corners,
    masked_spawnflags, noise_index, pick_target_index, radius_eligible, radius_flags,
    radius_points, reusable_slot, schedule_time, team_member_eligible, train_repair_applies,
    use_targets_delayed, CAN_DAMAGE_CORNERS, MASK_SOLID,
};
use crate::q2_foundation::{
    monster_definition as find_monster_definition, q2_all_monster_definitions, Q2MonsterDefinition,
    Q2_BASE_ENTITY_CLASSNAMES,
};
use crate::q2_foundation::{
    AngularMotionLive, AngularMotionWorld, ANGULAR_THINK_BEGIN, ANGULAR_THINK_DONE,
    ANGULAR_THINK_FINAL,
};
use crate::q2_lmctf_flags::FLAG_CAPACITY;
use crate::q2_lmctf_runtime::Q2Lmctf;
use crate::q2_lmctf_types::create_lmctf_rules;
use crate::q2_match_selection::DeathballSettings;
use crate::q2_monster_moves::{
    move_by_name, CLASSIC_INFANTRY_MOVES, CLASSIC_SOLDIER_MOVES, RERELEASE_INFANTRY_MOVES,
    RERELEASE_SOLDIER_MOVES,
};
use crate::q2_motion::{
    LinearMotionLive, LinearMotionWorld, LINEAR_THINK_ACCELERATE, LINEAR_THINK_BEGIN,
    LINEAR_THINK_CURVE, LINEAR_THINK_DONE, LINEAR_THINK_FINAL,
};
use crate::q2_movers::{deathmatch_speed, door_speed, plat_speed, MoverAction, Q2MoverModule};
use crate::q2_mp_ctf::{LiveMpHost, Q2MpHost, CTF_FLAGS, LMCTF_RUNES};
use crate::q2_player_rules::{Q2PlayerRules, Q2PlayerState};

/// Q2 edition selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2Edition {
    Classic,
    Rerelease,
}

/// Game mode selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2GameMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Game options for a foundation instance.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2GameOptions {
    pub edition: Q2Edition,
    pub mode: Q2GameMode,
    pub skill: i32,
    pub map_name: String,
    pub max_clients: i32,
    pub provider: String,
    pub deathmatch_flags: i32,
}

impl Q2GameOptions {
    pub fn classic_coop(skill: i32) -> Self {
        Self {
            edition: Q2Edition::Classic,
            mode: Q2GameMode::Coop,
            skill,
            map_name: "q2dm1".to_string(),
            max_clients: 8,
            provider: "q2".to_string(),
            deathmatch_flags: 0,
        }
    }

    pub fn rerelease(&self) -> bool {
        self.edition == Q2Edition::Rerelease
    }

    pub fn deathmatch(&self) -> bool {
        self.mode == Q2GameMode::Deathmatch
    }

    pub fn coop(&self) -> bool {
        self.mode == Q2GameMode::Coop
    }
}

/// Mission counters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Q2Counters {
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub total_goals: i32,
    pub found_goals: i32,
    pub total_monsters: i32,
    pub killed_monsters: i32,
    pub server_flags: i32,
}

/// Spawn report for `load` (TS `Q2SpawnReport`): `authored` counts
/// every parsed field block (including keep-filtered ordinals),
/// `replaced` counts admission-replaced actors (also in
/// `replaced_actors`, not in `entities`), `removed_by_source` lists
/// ordinals whose spawn left no live actor, and `unsupported` counts
/// the cumulative unsupported set (TS `[...this.unsupported]`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpawnReport {
    pub authored: usize,
    pub inhibited: usize,
    pub spawned: usize,
    pub replaced: usize,
    pub unsupported: usize,
    pub entities: Vec<ActorId>,
    pub monsters: Vec<ActorId>,
    pub inhibited_ordinals: Vec<usize>,
    pub unsupported_classnames: Vec<String>,
    /// Admission-replaced actors (TS `replaced: OwnedActor[]` ids).
    pub replaced_actors: Vec<ActorId>,
    /// Ordinals removed by their spawn source (TS `removedBySource`).
    pub removed_by_source: Vec<usize>,
}

/// Shared-body snapshot (`contracts/world.ts` `BodyState`, carried in
/// this module's `[f64; 3]` shape like `LinearMotionWorld`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BodyState {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub ground: Option<ActorId>,
}

/// Partial body write (TS `move(entity, changes: Partial<BodyState>)`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2BodyChanges {
    pub origin: Option<[f64; 3]>,
    pub angles: Option<[f64; 3]>,
    pub velocity: Option<[f64; 3]>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub ground: Option<Option<ActorId>>,
}

/// Full motion record (`host.ts` `Q2Motion`, `host.setMotion` input).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Motion {
    pub actor: OwnedActor,
    pub kind: String,
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub gravity: f64,
    pub gravity_vector: [f64; 3],
    pub clip_mask: i32,
    pub owner: Option<ActorId>,
}

/// Combat-authority state (`GameplayAuthority.create`/`read` shape as
/// used by `runtime.ts` load and `entity-services.ts` radiusDamage).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CombatState {
    pub health: f64,
    pub armor_regular: String,
    pub armor_powered: String,
    pub mass: f64,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub team: Option<String>,
}

/// One damage submission (`contracts/gameplay.ts` `DamageRequest` in
/// this module's `[f64; 3]` shape; `attack` is the contracts type).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DamageRequest {
    pub attack: AttackProvenance,
    pub target: ActorId,
    pub amount: f64,
    pub knockback: f64,
    pub direction: [f64; 3],
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub delivery: String,
}

/// Weapon-target observation (`host.ts` `Q2WeaponTarget`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponTarget {
    pub solid: String,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub bfg_explobox: bool,
}

/// Monster-target observation (`monsters/target.ts`
/// `MonsterTargetObservation` as produced by `monsterTarget`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterTarget {
    pub view_height: f64,
    pub notarget: bool,
    pub invisible: bool,
    pub light_level: f64,
    pub hostile_until: Option<f64>,
}

/// Trace request (`host.ts` `Q2TraceRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TraceRequest {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub ignore: Option<ActorId>,
    pub mask: i32,
    pub exclude: Vec<ActorId>,
}

/// Landmark carry (`host.ts` `Q2LandmarkCarry`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LandmarkCarry {
    pub player: ActorId,
    pub name: String,
    pub relative_origin: [f64; 3],
    pub relative_velocity: [f64; 3],
    pub relative_view_angles: [f64; 3],
}

/// Presentation event (`host.ts` `Q2PresentationEvent`). Hosts that
/// only implement `emit_event` receive [`Self::describe`].
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PresentationEvent {
    Model {
        actor: ActorId,
        path: String,
        attached_models: Vec<String>,
        frame: i32,
        old_frame: i32,
        scale: f64,
        alpha: f64,
        skin: i32,
        effects: i32,
        render_flags: i32,
    },
    Visibility {
        actor: ActorId,
        visible: bool,
    },
    Sound {
        actor: Option<ActorId>,
        origin: [f64; 3],
        path: String,
        channel: i32,
        volume: f64,
        attenuation: f64,
        reliable: bool,
        loop_kind: String,
        local: bool,
    },
    Centerprint {
        actor: ActorId,
        text: String,
    },
    Print {
        actor: Option<ActorId>,
        level: String,
        text: String,
    },
    Help {
        slot: i32,
        text: String,
    },
    Lightstyle {
        style: i32,
        pattern: String,
    },
    Music {
        track: String,
    },
    Effect {
        effect: String,
        origin: [f64; 3],
        direction: [f64; 3],
        count: i32,
        color: i32,
    },
    DamageIndicator {
        actor: ActorId,
        origin: [f64; 3],
        amount: f64,
    },
    Pickup {
        player: ActorId,
        item: String,
        icon: String,
        name: String,
    },
    Poi {
        origin: [f64; 3],
        message: String,
    },
    DynamicLight {
        actor: ActorId,
        origin: [f64; 3],
        color: [f64; 3],
        visible: bool,
        radius: f64,
        intensity: f64,
    },
    Beam {
        actor: ActorId,
        start: [f64; 3],
        end: [f64; 3],
        width: f64,
        color: i32,
        visible: bool,
    },
    MonsterBeam {
        effect: String,
        actor: ActorId,
        start: [f64; 3],
        end: [f64; 3],
    },
    MonsterMuzzleflash {
        actor: ActorId,
        flash: i32,
        origin: [f64; 3],
        direction: [f64; 3],
    },
    EntityEvent {
        actor: ActorId,
        event: i32,
    },
}

impl Q2PresentationEvent {
    /// Stable one-line form for the string event sink.
    pub fn describe(&self) -> String {
        match self {
            Q2PresentationEvent::Model { actor, path, attached_models, frame, old_frame, scale, alpha, skin, effects, render_flags } => format!(
                "model {} {} [{},{},{}] frame={} old={} scale={} alpha={} skin={} effects={} render={}",
                actor.slot(), path,
                attached_models.first().map(|value| value.as_str()).unwrap_or(""),
                attached_models.get(1).map(|value| value.as_str()).unwrap_or(""),
                attached_models.get(2).map(|value| value.as_str()).unwrap_or(""),
                frame, old_frame, scale, alpha, skin, effects, render_flags
            ),
            Q2PresentationEvent::Visibility { actor, visible } => {
                format!("visibility {} {}", actor.slot(), visible)
            }
            Q2PresentationEvent::Sound { actor, origin, path, channel, volume, attenuation, .. } => format!(
                "sound {} {} origin={},{},{} channel={} volume={} attenuation={}",
                actor.as_ref().map(|id| id.slot() as i64).unwrap_or(-1),
                path, origin[0], origin[1], origin[2], channel, volume, attenuation
            ),
            Q2PresentationEvent::Centerprint { actor, text } => {
                format!("centerprint {} {}", actor.slot(), text)
            }
            Q2PresentationEvent::Print { actor, level, text } => format!(
                "print {} {} {}",
                actor.as_ref().map(|id| id.slot() as i64).unwrap_or(-1), level, text
            ),
            Q2PresentationEvent::Help { slot, text } => format!("help {} {}", slot, text),
            Q2PresentationEvent::Lightstyle { style, pattern } => {
                format!("lightstyle {} {}", style, pattern)
            }
            Q2PresentationEvent::Music { track } => format!("music {}", track),
            Q2PresentationEvent::Effect { effect, origin, count, color, .. } => format!(
                "effect {} origin={},{},{} count={} color={}",
                effect, origin[0], origin[1], origin[2], count, color
            ),
            Q2PresentationEvent::DamageIndicator { actor, amount, .. } => {
                format!("damage-indicator {} {}", actor.slot(), amount)
            }
            Q2PresentationEvent::Pickup { player, item, .. } => {
                format!("pickup {} {}", player.slot(), item)
            }
            Q2PresentationEvent::Poi { message, .. } => format!("poi {}", message),
            Q2PresentationEvent::DynamicLight { actor, radius, intensity, .. } => format!(
                "dynamic-light {} radius={} intensity={}",
                actor.slot(), radius, intensity
            ),
            Q2PresentationEvent::Beam { actor, width, color, visible, .. } => format!(
                "beam {} width={} color={} visible={}",
                actor.slot(), width, color, visible
            ),
            Q2PresentationEvent::MonsterBeam { effect, actor, .. } => {
                format!("monster-beam {} {}", effect, actor.slot())
            }
            Q2PresentationEvent::MonsterMuzzleflash { actor, flash, .. } => {
                format!("monster-muzzleflash {} {}", actor.slot(), flash)
            }
            Q2PresentationEvent::EntityEvent { actor, event } => {
                format!("entity-event {} {}", actor.slot(), event)
            }
        }
    }
}

/// Scene flare derived from an entity (`Q2Entity.flare` in `host.ts`;
/// `contracts/flare.ts` `SceneFlare` in this module's value shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Flare {
    pub image: String,
    pub fade_start: i32,
    pub fade_end: i32,
    pub scale: f64,
    pub lock_angle: bool,
    pub color: [f64; 3],
    pub rim_color: Option<[f64; 3]>,
}

/// Foreign authored target (`AuthoredTarget` structural subset the
/// `useTargets`/`targetActors` scans read for actors owned by other
/// providers).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AuthoredTarget {
    pub actor: OwnedActor,
    pub classname: String,
    pub targetname: String,
    pub delay: f64,
    pub message: String,
    pub target: String,
    pub killtarget: String,
}

/// Host seam. The shared session owns the frame clock, scheduling,
/// actor registry, body table, callback table, combat authority and
/// movement providers (TS `Q2FoundationHost`); the core methods below
/// are required and every authority seam after them is defaulted to
/// the honest in-crate fallback so existing hosts keep compiling.
pub trait Q2Host {
    fn now(&self) -> f64;
    fn random(&mut self) -> f64;
    fn schedule(&mut self, actor: &ActorId, due: Option<f64>);
    fn set_solid(&mut self, actor: &ActorId, solid: &str);
    fn set_motion(&mut self, actor: &ActorId, kind: &str);
    fn diagnostic(&mut self, message: String);
    // --- In-memory world seams (`MockQ2Host` implements them; other hosts
    // keep the honest fallbacks below) ---
    /// Advance the frame clock (`step_time`).
    fn set_now(&mut self, _time: f64) {}
    /// Trace fraction + hit `(slot, generation)` (TS `host.trace`; the id
    /// is surfaced as slot/generation since only `IdentityOwner` mints
    /// `ActorId` — callers compare against the target's slot/generation).
    fn trace_fraction(
        &self,
        _start: [f64; 3],
        _end: [f64; 3],
        _ignore: Option<&ActorId>,
        _mask: i32,
    ) -> (f64, Option<(u32, u32)>) {
        (1.0, None)
    }
    /// Presentation event sink (TS `host.emit`).
    fn emit_event(&mut self, _event: String) {}
    /// Body link sink (TS `host.bodies.link`).
    fn link_body(&mut self, _actor: &ActorId) {}
    /// Damage observation sink (TS `host.combat.apply` leg).
    fn note_damage(
        &mut self,
        _target: &ActorId,
        _inflictor: &ActorId,
        _attacker: Option<&ActorId>,
        _amount: f64,
        _means: i32,
    ) {
    }
    // --- Remaining pure methods (`foundation/host.ts` `Q2FoundationHost`
    // pure reads) kept as defaulted seams so existing hosts keep compiling.
    // Host-bound scene writes (`emit`, `transition`, combat) stay host-owned;
    // the defaults below are the honest fallbacks documented per method.
    fn frame_seconds(&self) -> f64 {
        crate::q2_foundation::Q2_FRAME_SECONDS
    }
    fn gravity(&self) -> f64 {
        crate::q2_foundation::Q2_GRAVITY
    }
    fn touch_triggers(&mut self, _actor: &ActorId) {}
    fn point_contents(&self, _point: [f64; 3]) -> i32 {
        0
    }
    fn in_pvs(&self, _a: [f64; 3], _b: [f64; 3]) -> bool {
        true
    }
    fn in_phs(&self, _a: [f64; 3], _b: [f64; 3]) -> bool {
        true
    }
    fn areas_connected(&self, _a: [f64; 3], _b: [f64; 3]) -> bool {
        true
    }
    fn nearby(&self, _origin: [f64; 3], _radius: f64) -> Vec<ActorId> {
        Vec::new()
    }
    fn players(&self) -> Vec<ActorId> {
        Vec::new()
    }
    fn world_actor(&self) -> Option<ActorId> {
        None
    }
    fn is_player(&self, _actor: &ActorId) -> bool {
        false
    }
    fn is_monster(&self, _actor: &ActorId) -> bool {
        false
    }
    fn inline_model_bounds(&self, _model: i32) -> Option<([f64; 3], [f64; 3])> {
        None
    }
    fn set_area_portal(&mut self, _portal: i32, _open: bool) {}
    fn player_view_state(&self, _player: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        None
    }
    fn key_consumed(&mut self, _player: &ActorId) {}
    fn prepare_level_change(&mut self, _map: &str, _server_flags: i32) {}
    fn transition(&mut self, _intent: &str) {}
    // --- Authority wiring seams (`host.ts` `Q2FoundationHost`:
    // `actors` registry, `bodies` table, `callbacks` table, `combat`
    // authority, movement/weapon-behavior ports). Defaults keep the
    // in-crate entity fields as the body/health truth; `MockQ2Host`
    // and session hosts override them with the shared tables. ---
    /// Registry allocation record (TS
    /// `host.actors.allocateAtSource(provider, slot, definition)`;
    /// the `OwnedActor` itself is minted by the foundation's
    /// `IdentityOwner` in-crate).
    fn register_actor(
        &mut self,
        _actor: &OwnedActor,
        _provider: &str,
        _source_slot: i32,
        _definition: &str,
    ) {
    }
    /// Registry release (TS `host.actors.release`).
    fn release_actor(&mut self, _actor: &OwnedActor) {}
    /// Registry liveness (TS `host.actors.isLive`). The default is
    /// permissive: the foundation's entity map is the in-crate truth.
    fn actor_live(&self, _actor: &ActorId) -> bool {
        true
    }
    /// Authored source slot (TS `host.actors.sourceOf()?.slot`).
    fn registry_source_slot(&self, _actor: &ActorId) -> Option<i32> {
        None
    }
    /// Resolve a saved actor (TS `host.actors.referenceSaved`).
    fn reference_saved(&self, _slot: i32, _generation: i32) -> Option<ActorId> {
        None
    }
    /// Entity registration hook (TS `host.registerEntity?.(entity, this)`).
    fn register_entity(&mut self, _actor: &ActorId) {}
    /// Callback binding record (TS `host.callbacks.bind` in
    /// `bindCallbacks`); dispatch itself runs through the in-crate
    /// `Q2CallbackLive` registry for local actors.
    fn bind_callbacks(&mut self, _actor: &OwnedActor) {}
    /// Foreign use routing (TS `host.callbacks.use` for an authored
    /// target owned by another provider). Returns true when routed.
    fn host_use(
        &mut self,
        _target: &OwnedActor,
        _other: Option<&ActorId>,
        _activator: Option<&ActorId>,
    ) -> bool {
        false
    }
    /// Body creation (TS `host.bodies.create` in `allocateActor`).
    fn create_body(&mut self, _actor: &OwnedActor, _state: &Q2BodyState) {}
    /// Body read (TS `host.bodies.read`); `None` keeps entity fields.
    fn read_body(&self, _actor: &ActorId) -> Option<Q2BodyState> {
        None
    }
    /// Body write (TS `host.bodies.write` in `move`).
    fn write_body(&mut self, _actor: &OwnedActor, _state: &Q2BodyState) {}
    /// Body unlink (TS `host.bodies.unlink` in `remove`).
    fn unlink_body(&mut self, _actor: &OwnedActor) {}
    /// Body attachment anchor (TS `host.bodies.attachment`).
    fn body_attachment(&self, _actor: &ActorId) -> Option<ActorId> {
        None
    }
    /// Solid write with inline-model index (TS
    /// `host.setSolid(actor, solid, model)`).
    fn set_solid_model(&mut self, actor: &ActorId, solid: &str, _model: Option<i32>) {
        self.set_solid(actor, solid);
    }
    /// Full motion write (TS `host.setMotion(Q2Motion)`).
    fn set_motion_full(&mut self, motion: &Q2Motion) {
        self.set_motion(motion.actor.id(), &motion.kind);
    }
    /// Combat state creation (TS `host.combat.create` in `load`).
    fn combat_create(&mut self, _actor: &OwnedActor, _state: &Q2CombatState) {}
    /// Combat state read (TS `host.combat.read` in `radiusDamage`);
    /// `None` keeps the in-crate health fields as the gate.
    fn combat_read(&self, _actor: &ActorId) -> Option<Q2CombatState> {
        None
    }
    /// Combat application (TS `host.combat.apply`): `Some(survived)`
    /// when the host authority committed the request (TS
    /// `DamageOutcome::Committed`), `None` when it holds no state
    /// for the target and the in-crate health leg applies instead.
    fn combat_apply(&mut self, _request: &Q2DamageRequest) -> Option<bool> {
        None
    }
    /// Typed trace (TS `host.trace(Q2TraceRequest)`); the default
    /// forwards start/end/ignore/mask to `trace_fraction`.
    fn trace(&self, request: &Q2TraceRequest) -> (f64, Option<(u32, u32)>) {
        self.trace_fraction(
            request.start,
            request.end,
            request.ignore.as_ref(),
            request.mask,
        )
    }
    /// Typed presentation emit (TS `host.emit(Q2PresentationEvent)`).
    fn emit_presentation(&mut self, event: &Q2PresentationEvent) {
        self.emit_event(event.describe());
    }
    /// Weapon-behavior projectile step (TS
    /// `host.weaponBehavior?.step(actor, body, seconds)`).
    fn weapon_step(
        &mut self,
        _actor: &OwnedActor,
        _body: &Q2BodyState,
        _seconds: f64,
    ) -> Option<WeaponTrajectoryUpdate> {
        None
    }
    /// Host weapon-target override (TS `host.weaponTarget?.(actor)`).
    fn weapon_target_override(&self, _actor: &ActorId) -> Option<Q2WeaponTarget> {
        None
    }
    /// Host monster-target override (TS `host.monsterTarget?.(actor)`).
    fn monster_target_override(&self, _actor: &ActorId) -> Option<Q2MonsterTarget> {
        None
    }
    /// Rerelease random stream (TS `host.rereleaseRandom`); classic
    /// hosts omit it and the foundation uses `random`.
    fn rerelease_random(&mut self) -> Option<f64> {
        None
    }
    /// Level-change preparation with landmark carry (TS
    /// `host.prepareLevelChange(map, landmark, serverFlags)`).
    fn prepare_level_change_carry(
        &mut self,
        map: &str,
        _landmark: Option<&Q2LandmarkCarry>,
        server_flags: i32,
    ) {
        self.prepare_level_change(map, server_flags);
    }
}

/// Monster admission hook (`runtime.ts` `monsterAdmission`).
/// `resolve` maps an authored classname+fields to the definition a
/// primary host would substitute; `spawn` admits the replacement body.
/// Hosts that own monster authorities implement both; the in-crate
/// `Q2Foundation` uses the definition table when this is `None`.
pub trait MonsterAdmission {
    fn resolve(&self, classname: &str, fields: &Q2SpawnFields) -> Option<Q2MonsterDefinition>;
    fn spawn(&self, actor: &ActorId, fields: &Q2SpawnFields, definition: &Q2MonsterDefinition);
}

/// Keep-set filter for `load` (`runtime.ts` `load(source, keep)`):
/// worldspawn (ordinal 0) always spawns; other ordinals spawn only when
/// `keep` is `None` or contains the ordinal.
pub fn keep_spawn(keep: Option<&std::collections::HashSet<usize>>, ordinal: usize) -> bool {
    match keep {
        None => true,
        Some(set) => ordinal == 0 || set.contains(&ordinal),
    }
}

/// Trace behavior the in-memory world answers (`MockQ1Host` injects a
/// trace closure; here the mode is data so the host stays `Debug`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MockQ2Trace {
    /// Unblocked world (`fraction == 1.0`).
    Open,
    /// Blocked world (`fraction == 0.0`, no hit).
    Blocked,
    /// Blocked world hitting one actor (primary-leg `canDamage` hit).
    HitsActor(u32, u32),
}

/// Deterministic in-memory world host for in-crate tests, the Q2 analogue
/// of `MockQ1Host`: it owns the sinks the foundation emits into (scheduled
/// thinks, solids, motions, link counts, presentation events, damage log)
/// instead of delegating to an engine, and answers trace queries from
/// [`MockQ2Trace`]. Entity state itself lives in `Q2Foundation::entities`
/// exactly like `Q1EntityServices` owns `Q1Actor`s.
#[derive(Debug)]
pub struct MockQ2Host {
    pub now: f64,
    pub seed: u64,
    pub scheduled: HashMap<(u32, u32), f64>,
    pub solids: HashMap<(u32, u32), String>,
    pub motions: HashMap<(u32, u32), String>,
    pub diagnostics: Vec<String>,
    pub random_next: f64,
    pub emitted: Vec<String>,
    pub damages: Vec<(u32, u32, Option<u32>, f64, i32)>,
    pub links: HashMap<(u32, u32), u32>,
    pub trace_mode: MockQ2Trace,
    /// Registry records `(provider, source_slot, definition)` by actor
    /// (TS `host.actors.allocateAtSource`).
    pub registry: HashMap<(u32, u32), (String, i32, String)>,
    /// Live registry actors in registration order (TS `isLive`).
    pub live_actors: Vec<ActorId>,
    /// Released actors (TS `host.actors.release`).
    pub released: Vec<ActorId>,
    /// Shared bodies (TS `host.bodies`).
    pub bodies: HashMap<(u32, u32), Q2BodyState>,
    /// Body attachment anchors (TS `host.bodies.attachment`).
    pub attachments: HashMap<(u32, u32), ActorId>,
    /// Combat states (TS `host.combat`).
    pub combat: HashMap<(u32, u32), Q2CombatState>,
    /// Committed combat requests `(target_slot, amount, delivery)`.
    pub combat_requests: Vec<(u32, f64, String)>,
    /// Callback-bound actors (TS `host.callbacks.bind`).
    pub bound: Vec<ActorId>,
    /// Entities passed to `registerEntity`.
    pub registered_entities: Vec<ActorId>,
    /// Typed presentation events (TS `host.emit`).
    pub presentation: Vec<Q2PresentationEvent>,
    /// Full motion records (TS `host.setMotion`).
    pub motions_full: HashMap<(u32, u32), Q2Motion>,
    /// Inline-model indices seen by `setSolid`.
    pub solid_models: HashMap<(u32, u32), Option<i32>>,
    /// Foreign uses routed through `host.callbacks.use`.
    pub host_uses: Vec<(u32, Option<u32>, Option<u32>)>,
    /// Injected weapon-behavior update (`host.weaponBehavior.step`).
    pub weapon_update: Option<WeaponTrajectoryUpdate>,
}

impl MockQ2Host {
    pub fn new(now: f64, seed: u64) -> Self {
        Self {
            now,
            seed,
            scheduled: HashMap::new(),
            solids: HashMap::new(),
            motions: HashMap::new(),
            diagnostics: Vec::new(),
            random_next: 0.5,
            emitted: Vec::new(),
            damages: Vec::new(),
            links: HashMap::new(),
            trace_mode: MockQ2Trace::Open,
            registry: HashMap::new(),
            live_actors: Vec::new(),
            released: Vec::new(),
            bodies: HashMap::new(),
            attachments: HashMap::new(),
            combat: HashMap::new(),
            combat_requests: Vec::new(),
            bound: Vec::new(),
            registered_entities: Vec::new(),
            presentation: Vec::new(),
            motions_full: HashMap::new(),
            solid_models: HashMap::new(),
            host_uses: Vec::new(),
            weapon_update: None,
        }
    }

    fn key(actor: &ActorId) -> (u32, u32) {
        (actor.slot(), actor.generation())
    }

    /// Shared body recorded for one actor.
    pub fn body_state(&self, actor: &ActorId) -> Option<Q2BodyState> {
        self.bodies.get(&Self::key(actor)).cloned()
    }

    /// Combat state recorded for one actor.
    pub fn combat_state(&self, actor: &ActorId) -> Option<Q2CombatState> {
        self.combat.get(&Self::key(actor)).cloned()
    }

    /// Typed presentation events recorded so far.
    pub fn presentation(&self) -> Vec<Q2PresentationEvent> {
        self.presentation.clone()
    }

    /// Set the trace behavior (`MockQ1Host::with_trace` analogue).
    pub fn set_trace_mode(&mut self, mode: MockQ2Trace) {
        self.trace_mode = mode;
    }

    /// Presentation events recorded so far.
    pub fn emitted(&self) -> Vec<String> {
        self.emitted.clone()
    }

    /// Damage observations `(target_slot, inflictor_slot, attacker_slot,
    /// amount, means)`.
    pub fn damages(&self) -> Vec<(u32, u32, Option<u32>, f64, i32)> {
        self.damages.clone()
    }

    /// Link count for one actor (`BodyTable.linkCount` analogue).
    pub fn link_count(&self, actor: &ActorId) -> u32 {
        self.links
            .get(&(actor.slot(), actor.generation()))
            .copied()
            .unwrap_or(0)
    }
}

impl Q2Host for MockQ2Host {
    fn now(&self) -> f64 {
        self.now
    }

    fn random(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.seed >> 33) as f64) / ((1u64 << 31) as f64)
    }

    fn schedule(&mut self, actor: &ActorId, due: Option<f64>) {
        let key = (actor.slot(), actor.generation());
        match due {
            Some(t) => {
                self.scheduled.insert(key, t);
            }
            None => {
                self.scheduled.remove(&key);
            }
        }
    }

    fn set_solid(&mut self, actor: &ActorId, solid: &str) {
        self.solids
            .insert((actor.slot(), actor.generation()), solid.to_string());
    }

    fn set_motion(&mut self, actor: &ActorId, kind: &str) {
        self.motions
            .insert((actor.slot(), actor.generation()), kind.to_string());
    }

    fn diagnostic(&mut self, message: String) {
        self.diagnostics.push(message);
    }

    fn set_now(&mut self, time: f64) {
        self.now = time;
    }

    fn trace_fraction(
        &self,
        _start: [f64; 3],
        _end: [f64; 3],
        _ignore: Option<&ActorId>,
        _mask: i32,
    ) -> (f64, Option<(u32, u32)>) {
        match self.trace_mode {
            MockQ2Trace::Open => (1.0, None),
            MockQ2Trace::Blocked => (0.0, None),
            MockQ2Trace::HitsActor(slot, generation) => (0.0, Some((slot, generation))),
        }
    }

    fn emit_event(&mut self, event: String) {
        self.emitted.push(event);
    }

    fn link_body(&mut self, actor: &ActorId) {
        *self
            .links
            .entry((actor.slot(), actor.generation()))
            .or_insert(0) += 1;
    }

    fn note_damage(
        &mut self,
        target: &ActorId,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        amount: f64,
        means: i32,
    ) {
        self.damages.push((
            target.slot(),
            inflictor.slot(),
            attacker.map(|id| id.slot()),
            amount,
            means,
        ));
    }

    fn register_actor(
        &mut self,
        actor: &OwnedActor,
        provider: &str,
        source_slot: i32,
        definition: &str,
    ) {
        let id = actor.id().clone();
        self.registry.insert(
            Self::key(&id),
            (provider.to_string(), source_slot, definition.to_string()),
        );
        if !self.live_actors.iter().any(|live| live.equals(&id)) {
            self.live_actors.push(id);
        }
    }

    fn release_actor(&mut self, actor: &OwnedActor) {
        let id = actor.id().clone();
        self.live_actors.retain(|live| !live.equals(&id));
        self.bodies.remove(&Self::key(&id));
        self.released.push(id);
    }

    fn actor_live(&self, actor: &ActorId) -> bool {
        self.live_actors.iter().any(|live| live.equals(actor))
    }

    fn registry_source_slot(&self, actor: &ActorId) -> Option<i32> {
        self.registry.get(&Self::key(actor)).map(|entry| entry.1)
    }

    fn reference_saved(&self, slot: i32, generation: i32) -> Option<ActorId> {
        if slot < 0 || generation < 0 {
            return None;
        }
        self.live_actors
            .iter()
            .find(|id| id.slot() == slot as u32 && id.generation() == generation as u32)
            .cloned()
    }

    fn register_entity(&mut self, actor: &ActorId) {
        self.registered_entities.push(actor.clone());
    }

    fn bind_callbacks(&mut self, actor: &OwnedActor) {
        self.bound.push(actor.id().clone());
    }

    fn host_use(
        &mut self,
        target: &OwnedActor,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
    ) -> bool {
        self.host_uses.push((
            target.id().slot(),
            other.map(|id| id.slot()),
            activator.map(|id| id.slot()),
        ));
        true
    }

    fn create_body(&mut self, actor: &OwnedActor, state: &Q2BodyState) {
        self.bodies.insert(Self::key(actor.id()), state.clone());
    }

    fn read_body(&self, actor: &ActorId) -> Option<Q2BodyState> {
        self.bodies.get(&Self::key(actor)).cloned()
    }

    fn write_body(&mut self, actor: &OwnedActor, state: &Q2BodyState) {
        self.bodies.insert(Self::key(actor.id()), state.clone());
    }

    fn unlink_body(&mut self, actor: &OwnedActor) {
        self.links.remove(&Self::key(actor.id()));
    }

    fn body_attachment(&self, actor: &ActorId) -> Option<ActorId> {
        self.attachments.get(&Self::key(actor)).cloned()
    }

    fn set_solid_model(&mut self, actor: &ActorId, solid: &str, model: Option<i32>) {
        self.solid_models.insert(Self::key(actor), model);
        self.set_solid(actor, solid);
    }

    fn set_motion_full(&mut self, motion: &Q2Motion) {
        self.motions_full
            .insert(Self::key(motion.actor.id()), motion.clone());
        self.set_motion(motion.actor.id(), &motion.kind);
    }

    fn combat_create(&mut self, actor: &OwnedActor, state: &Q2CombatState) {
        self.combat.insert(Self::key(actor.id()), state.clone());
    }

    fn combat_read(&self, actor: &ActorId) -> Option<Q2CombatState> {
        self.combat.get(&Self::key(actor)).cloned()
    }

    fn combat_apply(&mut self, request: &Q2DamageRequest) -> Option<bool> {
        let state = self.combat.get_mut(&Self::key(&request.target))?;
        self.combat_requests.push((
            request.target.slot(),
            request.amount,
            request.delivery.clone(),
        ));
        if !state.can_take_damage || state.invulnerable {
            return Some(true);
        }
        state.health -= request.amount;
        Some(state.health > 0.0)
    }

    fn emit_presentation(&mut self, event: &Q2PresentationEvent) {
        self.presentation.push(event.clone());
        self.emitted.push(event.describe());
    }

    fn weapon_step(
        &mut self,
        _actor: &OwnedActor,
        _body: &Q2BodyState,
        _seconds: f64,
    ) -> Option<WeaponTrajectoryUpdate> {
        self.weapon_update.clone()
    }

    fn nearby(&self, origin: [f64; 3], radius: f64) -> Vec<ActorId> {
        let mut found: Vec<ActorId> = self
            .live_actors
            .iter()
            .filter(|id| match self.bodies.get(&Self::key(id)) {
                Some(body) => {
                    let dx = body.origin[0] - origin[0];
                    let dy = body.origin[1] - origin[1];
                    let dz = body.origin[2] - origin[2];
                    (dx * dx + dy * dy + dz * dz).sqrt() <= radius
                }
                None => false,
            })
            .cloned()
            .collect();
        found.sort_by_key(|id| {
            self.registry
                .get(&Self::key(id))
                .map(|entry| entry.1)
                .unwrap_or(id.slot() as i32)
        });
        found
    }
}

/// Player runtime wrapping the `Q2PlayerState` / `Q2PlayerRules` kernels.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerRuntime {
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
}

/// Live entity continuation (TS `Q2Entity` in `host.ts`; provider-owned
/// fields only — shared body/health truth is read through the host
/// body/combat seams when the host provides those tables, with the
/// in-crate `origin`/`health` fields as the fallback store).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Entity {
    pub actor: OwnedActor,
    pub source_slot: u32,
    pub classname: String,
    pub spawn: Q2SpawnFields,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    /// `combattarget` spawn field.
    pub combat_target: String,
    /// `deathtarget` spawn field.
    pub death_target: String,
    /// `healthtarget` spawn field.
    pub health_target: String,
    /// `itemtarget` spawn field.
    pub item_target: String,
    pub message: String,
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub damage: i32,
    /// `damageRadius` (explosion radius for damageable props).
    pub damage_radius: f64,
    /// `radiusDamage` (explosion amount for damageable props).
    pub radius_damage_amount: f64,
    pub health: f64,
    pub max_health: f64,
    pub flags: i32,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub server_flags: i32,
    pub light_level: f64,
    pub power_cubes: i32,
    pub timestamp: f64,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub view_height: f64,
    pub solid: String,
    pub motion: String,
    pub accel: f64,
    pub decel: f64,
    pub count: i32,
    pub noise: String,
    /// Looping/ambient sound path (`sound` field).
    pub sound: String,
    pub map: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub style: i32,
    pub transition_started: bool,
    pub item_dropped: bool,
    pub clip_mask: i32,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    /// Last attack that damaged this entity (`lastAttack`).
    pub last_attack: Option<crate::q2_checkpoint::LiveAttack>,
    pub gravity: f64,
    pub gravity_vector: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub movedir: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub think: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub use_: Option<String>,
    pub blocked: Option<String>,
    pub prethink: Option<String>,
    pub postthink: Option<String>,
    pub owner: Option<ActorId>,
    pub beam: Option<ActorId>,
    pub beam2: Option<ActorId>,
    pub proboscus: Option<ActorId>,
    pub next_think: Option<f64>,
    pub enemy: Option<ActorId>,
    pub goal: Option<ActorId>,
    pub team_master: Option<ActorId>,
    pub team_chain: Option<ActorId>,
    pub chain: Option<ActorId>,
    pub activator: Option<ActorId>,
    pub visible: bool,
    pub dead: bool,
    pub gibbed: bool,
    pub monster_kind: Option<String>,
    pub current_move: String,
    pub move_first: i32,
    pub move_last: i32,
    pub move_index: i32,
    pub pain_time: f64,
    pub plat_phase: String,
    pub plat_top: [f64; 3],
    pub plat_bottom: [f64; 3],
    pub gib_origin: [f64; 3],
    pub player: Option<Q2PlayerRuntime>,
}

impl Q2Entity {
    fn blank(actor: OwnedActor, source_slot: u32, spawn: Q2SpawnFields) -> Self {
        let classname = spawn.classname.clone();
        let origin = vector_field(&spawn, "origin");
        let angles = if spawn.get("angles").is_some() {
            vector_field(&spawn, "angles")
        } else {
            [0.0, number_field(&spawn, "angle", 0.0), 0.0]
        };
        // TS `Q2Entity` constructor reads the targeting/model fields
        // from the spawn values; the rest take the class defaults.
        let target = spawn.get("target").unwrap_or("").to_string();
        let targetname = spawn.get("targetname").unwrap_or("").to_string();
        let killtarget = spawn.get("killtarget").unwrap_or("").to_string();
        let combat_target = spawn.get("combattarget").unwrap_or("").to_string();
        let death_target = spawn.get("deathtarget").unwrap_or("").to_string();
        let health_target = spawn.get("healthtarget").unwrap_or("").to_string();
        let item_target = spawn.get("itemtarget").unwrap_or("").to_string();
        let message = spawn.get("message").unwrap_or("").to_string();
        let model = spawn.get("model").unwrap_or("").to_string();
        Self {
            actor,
            source_slot,
            classname,
            spawn,
            target,
            targetname,
            killtarget,
            combat_target,
            death_target,
            health_target,
            item_target,
            message,
            model,
            model2: String::new(),
            model3: String::new(),
            model4: String::new(),
            spawnflags: 0,
            delay: 0.0,
            wait: 0.0,
            speed: 0.0,
            damage: 0,
            damage_radius: 0.0,
            radius_damage_amount: 0.0,
            health: 0.0,
            max_health: 0.0,
            flags: 0,
            frame: 0,
            old_frame: -1,
            scale: 1.0,
            alpha: 1.0,
            skin: 0,
            effects: 0,
            render_flags: 0,
            server_flags: 0,
            light_level: 128.0,
            power_cubes: 0,
            timestamp: 0.0,
            origin,
            angles,
            velocity: [0.0, 0.0, 0.0],
            view_height: 0.0,
            solid: "none".to_string(),
            motion: "stationary".to_string(),
            accel: 0.0,
            decel: 0.0,
            count: 0,
            noise: String::new(),
            sound: String::new(),
            map: String::new(),
            volume: 0.0,
            attenuation: 0.0,
            random: 0.0,
            style: 0,
            transition_started: false,
            item_dropped: false,
            clip_mask: 0x6000003,
            projectile: false,
            dodgeable: false,
            laser_immune: false,
            damageable_target: false,
            last_attack: None,
            gravity: 1.0,
            gravity_vector: [0.0, 0.0, -1.0],
            angular_velocity: [0.0, 0.0, 0.0],
            movedir: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            think: None,
            touch: None,
            pain: None,
            die: None,
            use_: None,
            blocked: None,
            prethink: None,
            postthink: None,
            owner: None,
            beam: None,
            beam2: None,
            proboscus: None,
            next_think: None,
            enemy: None,
            goal: None,
            team_master: None,
            team_chain: None,
            chain: None,
            activator: None,
            visible: true,
            dead: false,
            gibbed: false,
            monster_kind: None,
            current_move: String::new(),
            move_first: 0,
            move_last: 0,
            move_index: 0,
            pain_time: 0.0,
            plat_phase: "top".to_string(),
            plat_top: origin,
            plat_bottom: origin,
            gib_origin: [0.0, 0.0, 0.0],
            player: None,
        }
    }

    /// Scene flare (TS `get flare()` in `host.ts`): `None` unless the
    /// flare render flag (`0x200000`) is set.
    pub fn flare(&self) -> Option<Q2Flare> {
        if self.render_flags & 0x200000 == 0 {
            return None;
        }
        let shell = self.render_flags & 0x1c00;
        let skin = self.skin as u32;
        Some(Q2Flare {
            image: if self.render_flags & 256 != 0 {
                let authored = self.spawn.get("image").unwrap_or("");
                if authored.is_empty() {
                    "misc/flare.tga".to_string()
                } else {
                    authored.to_string()
                }
            } else {
                "misc/flare.tga".to_string()
            },
            fade_start: number_field(&self.spawn, "fade_start_dist", 96.0) as i32,
            fade_end: number_field(&self.spawn, "fade_end_dist", 384.0) as i32,
            scale: if self.scale == 0.0 { 1.0 } else { self.scale },
            lock_angle: self.render_flags & 1 != 0,
            color: if self.skin == 0 {
                [255.0, 255.0, 255.0]
            } else {
                [
                    (skin >> 24) as f64,
                    ((skin >> 16) & 255) as f64,
                    ((skin >> 8) & 255) as f64,
                ]
            },
            rim_color: if shell == 0 {
                None
            } else {
                Some([
                    if shell & 0x400 != 0 { 255.0 } else { 0.0 },
                    if shell & 0x800 != 0 { 255.0 } else { 0.0 },
                    if shell & 0x1000 != 0 { 255.0 } else { 0.0 },
                ])
            },
        })
    }
}

/// Foundation runtime: `Q2Foundation` / `Q2EntityServices` in-crate core.
pub struct Q2Foundation<H: Q2Host> {
    host: H,
    options: Q2GameOptions,
    identity: IdentityOwner,
    entities: HashMap<ActorId, Q2Entity>,
    source_slots: HashMap<ActorId, u32>,
    freed_slots: HashMap<i32, f64>,
    next_source_slot: i32,
    generations: HashMap<u32, u32>,
    monster_defs: HashMap<String, Q2MonsterDefinition>,
    registered: HashSet<String>,
    unsupported: HashSet<String>,
    counters: Q2Counters,
    sequence: i32,
    monster_admission: Option<Box<dyn MonsterAdmission>>,
    /// Live callback registry (`Q2EntityServices.sourceCallbacks`).
    callbacks: Q2CallbackLive,
    /// Live linear motion steppers (`Q2LinearMotion`).
    linear: LinearMotionLive,
    /// Live angular motion steppers (`Q2AngularMotion`).
    angular: AngularMotionLive,
    /// Live mover module (`Q2MoverModule`).
    movers: Q2MoverModule,
    /// Deathball match state (`Q2DeathBall` team scores; the ball and
    /// start entities are resolved live by classname at dispatch).
    deathball: DeathballState,
    /// Live CTF orchestrator (`Q2Ctf` in `multiplayer/ctf/index.ts`):
    /// each callback dispatch wraps it in a per-call `LiveMpHost`.
    ctf_live: Option<Q2Ctf>,
    /// Live LMCTF orchestrator (`Q2Lmctf` in
    /// `multiplayer/lmctf/runtime.ts`).
    lmctf_live: Option<Q2Lmctf>,
    /// Live deathball (`DeathballLive` in
    /// `missionpacks/modes/deathball.ts`): the ball, starts and scores
    /// are synced from the live table at dispatch (see
    /// `deathball_live_take` / `deathball_live_put`).
    deathball_live: Option<DeathballLive>,
    /// Foundation-held `LiveMpHost` inventory (`host.inventory` entries
    /// keyed by actor + item; TS `SharedInventoryTable` analogue). The
    /// per-call host is rebuilt per dispatch, so this store is preloaded
    /// before and harvested after every Live dispatch (`mp_with_host`).
    mp_inventory: HashMap<(ActorId, String), (i32, i32)>,
    /// Foundation-held regular armor `(kind, points)` per actor
    /// (`combat.read.armor.regular` analogue).
    mp_armor: HashMap<ActorId, (String, i32)>,
    /// Foundation-held powered armor `(kind, cells)` per actor
    /// (`combat.read.armor.powered` analogue).
    mp_powered: HashMap<ActorId, (String, i32)>,
    /// Foundation-held combat traits `(team, canTakeDamage, invulnerable)`
    /// per actor (`combat.setTraits` analogue).
    mp_traits: HashMap<ActorId, (Option<String>, bool, bool)>,
    /// Foundation-held deathmatch-flag override (`setDeathmatchFlags`).
    mp_deathmatch_flags: Option<i32>,
    /// `currentActor` invoke scoping (`entity-services.ts` `invoke`).
    current_actor: Option<ActorId>,
    /// `helpChanged` counter (`use_target_help` firings).
    help_changed: i32,
    /// `disguiseViolation` (`level.disguise_violator` + expiry).
    disguise_violation: Option<(ActorId, f64)>,
    /// Unsupported-spawn actors (TS `unsupported: Set<Q2Entity>`).
    unsupported_actors: HashSet<ActorId>,
    /// Dodge candidates (TS `dodgeCandidates`).
    dodge_candidates: HashSet<ActorId>,
    /// Foreign authored targets (TS `authoredTargets`).
    authored_targets: HashMap<ActorId, Q2AuthoredTarget>,
    /// Module item names (TS `Q2SpawnModule.itemName` results).
    item_names: HashMap<String, String>,
    /// Attack-provenance providers (TS `options.combatProvider` etc.;
    /// default to `options.provider`, overridable via `set_providers`
    /// so `Q2GameOptions` literals keep their current shape).
    combat_provider: String,
    inventory_provider: String,
    movement_provider: String,
    campaign: String,
    damage_powerup_owner: Option<String>,
    /// Original-attacker damage policy (TS
    /// `options.sourceDamageModifier`, applied by
    /// `applySourceDamageModifier`).
    source_damage_modifier: Option<Box<dyn SourceDamageModifier>>,
}

impl<H: Q2Host> Q2Foundation<H> {
    pub fn new(host: H, options: Q2GameOptions) -> Self {
        let identity = create_identity_owner("q2-runtime");
        let rerelease = options.edition == Q2Edition::Rerelease;
        let defs = q2_all_monster_definitions(rerelease);
        let mut monster_defs: HashMap<String, Q2MonsterDefinition> = HashMap::new();
        let mut registered: HashSet<String> = HashSet::new();
        registered.insert("worldspawn".to_string());
        registered.insert("player".to_string());
        for name in Q2_BASE_ENTITY_CLASSNAMES {
            registered.insert(name.to_string());
        }
        for def in defs {
            registered.insert(def.classname.to_string());
            monster_defs.insert(def.classname.to_string(), def);
        }
        // Boss3 stand spawn module (`boss3-stand.ts` `q2Boss3StandModule`):
        // registered so `load` admits it; the live behavior is the
        // `Boss3StandSpawn` plan (deathmatch-gated) rather than a
        // monster definition.
        registered.insert("monster_boss3_stand".to_string());
        // Actor target module (`actor.ts` `createActorTargetModule`):
        // `target_actor` is a trigger spawn module, not a species.
        registered.insert("target_actor".to_string());
        let max_clients = options.max_clients;
        let mut callbacks = Q2CallbackLive::new();
        // Built-in registrations (`entity-services.ts` constructor +
        // `Q2LinearMotion` / `Q2AngularMotion` / `Q2MoverModule` callback
        // definitions). Registration cannot fail on a fresh table.
        let _ = callbacks.register(
            CallbackFamily::Think,
            &[
                ("Think_Delay", "Think_Delay"),
                ("G_FreeEdict", "G_FreeEdict"),
                ("freeQ2Entity", "freeQ2Entity"),
                ("monster_stand", "monster_stand"),
                ("soldier_stand", "soldier_stand"),
                ("infantry_stand", "infantry_stand"),
                ("plat_go_down", "plat_go_down"),
                ("plat_go_up", "plat_go_up"),
                ("plat_hit_bottom", "plat_hit_bottom"),
                ("plat_hit_top", "plat_hit_top"),
                ("player_think", "player_think"),
                ("worldspawn", "worldspawn"),
                ("use_touch", "use_touch"),
                (LINEAR_THINK_BEGIN, LINEAR_THINK_BEGIN),
                (LINEAR_THINK_FINAL, LINEAR_THINK_FINAL),
                (LINEAR_THINK_DONE, LINEAR_THINK_DONE),
                (LINEAR_THINK_ACCELERATE, LINEAR_THINK_ACCELERATE),
                (LINEAR_THINK_CURVE, LINEAR_THINK_CURVE),
                (ANGULAR_THINK_BEGIN, ANGULAR_THINK_BEGIN),
                (ANGULAR_THINK_FINAL, ANGULAR_THINK_FINAL),
                (ANGULAR_THINK_DONE, ANGULAR_THINK_DONE),
                ("door_hit_bottom", "door_hit_bottom"),
                ("door_hit_top", "door_hit_top"),
                ("door_go_down", "door_go_down"),
                ("func_train_find", "func_train_find"),
                ("train_wait", "train_wait"),
                ("train_next", "train_next"),
                ("train_piece_wait", "train_piece_wait"),
                ("bob_hit_top", "bob_hit_top"),
                ("bob_hit_bottom", "bob_hit_bottom"),
                ("bob_go_up", "bob_go_up"),
                ("bob_go_down", "bob_go_down"),
                ("q2_path_touch", "q2_path_touch"),
            ],
        );
        let _ = callbacks.register(
            CallbackFamily::Die,
            &[
                ("G_FreeEdict", "G_FreeEdict"),
                ("freeQ2Entity", "freeQ2Entity"),
                ("door_killed", "door_killed"),
            ],
        );
        let _ = callbacks.register(
            CallbackFamily::Use,
            &[
                ("door_use", "door_use"),
                ("Door_Activate", "Door_Activate"),
                ("train_use", "train_use"),
                ("rotating_use", "rotating_use"),
            ],
        );
        let _ = callbacks.register(
            CallbackFamily::Touch,
            &[
                ("button_touch", "button_touch"),
                ("door_touch", "door_touch"),
                ("Touch_DoorTrigger", "Touch_DoorTrigger"),
                ("Touch_Plat_Center", "Touch_Plat_Center"),
                ("rotating_touch", "rotating_touch"),
                ("q2_path_touch", "q2_path_touch"),
            ],
        );
        let _ = callbacks.register(
            CallbackFamily::Blocked,
            &[
                ("door_blocked", "door_blocked"),
                ("smart_water_blocked", "smart_water_blocked"),
                ("train_blocked", "train_blocked"),
                ("rotating_blocked", "rotating_blocked"),
            ],
        );
        // Deathball live callbacks (`modes/deathball.ts` `callbacks`
        // getter, registered by `Q2DeathBall::spawn`): `q2_deathball::
        // register_deathball_live` targets the `Q2LiveCallbacks`
        // registry this foundation does not hold, so the same names
        // register on the in-crate table here (the built-in path).
        let deathball_think: Vec<(&str, &str)> =
            DEATHBALL_THINK.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Think, &deathball_think);
        let deathball_touch: Vec<(&str, &str)> =
            DEATHBALL_TOUCH.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Touch, &deathball_touch);
        let deathball_pain: Vec<(&str, &str)> =
            DEATHBALL_PAIN.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Pain, &deathball_pain);
        let deathball_die: Vec<(&str, &str)> =
            DEATHBALL_DIE.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Die, &deathball_die);
        // CTF live callbacks (`multiplayer/ctf/index.ts` `Q2Ctf::callbacks`,
        // `LiveMpHost::register_callbacks`): the same names register on
        // the in-crate table here (the built-in path).
        let ctf_think: Vec<(&str, &str)> = CTF_THINK.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Think, &ctf_think);
        let ctf_touch: Vec<(&str, &str)> = CTF_TOUCH.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Touch, &ctf_touch);
        let ctf_die: Vec<(&str, &str)> = CTF_DIE.iter().map(|name| (*name, *name)).collect();
        let _ = callbacks.register(CallbackFamily::Die, &ctf_die);
        // LMCTF live callbacks (`multiplayer/lmctf/runtime.ts`
        // `Q2Lmctf::callbacks`, `LiveMpHost::register_callbacks`).
        let lmctf_think: Vec<(&str, &str)> = Q2Lmctf::think_callbacks()
            .iter()
            .map(|name| (*name, *name))
            .collect();
        let _ = callbacks.register(CallbackFamily::Think, &lmctf_think);
        let lmctf_touch: Vec<(&str, &str)> = Q2Lmctf::touch_callbacks()
            .iter()
            .map(|name| (*name, *name))
            .collect();
        let _ = callbacks.register(CallbackFamily::Touch, &lmctf_touch);
        let lmctf_die: Vec<(&str, &str)> = Q2Lmctf::die_callbacks()
            .iter()
            .map(|name| (*name, *name))
            .collect();
        let _ = callbacks.register(CallbackFamily::Die, &lmctf_die);
        // Internal delayed-use entity (`create("DelayedUse")` in
        // `useTargets`): TS `create` runs no spawn module, so it must
        // not raise the unsupported diagnostic.
        registered.insert("DelayedUse".to_string());
        let provider = options.provider.clone();
        Self {
            host,
            options,
            identity,
            entities: HashMap::new(),
            source_slots: HashMap::new(),
            freed_slots: HashMap::new(),
            next_source_slot: max_clients + 1,
            generations: HashMap::new(),
            monster_defs,
            registered,
            unsupported: HashSet::new(),
            counters: Q2Counters::default(),
            sequence: 0,
            monster_admission: None,
            callbacks,
            linear: LinearMotionLive::new(),
            angular: AngularMotionLive::new(),
            movers: Q2MoverModule::new(),
            deathball: DeathballState::default(),
            ctf_live: Some(Q2Ctf::new(ctf_default_rules())),
            lmctf_live: Some(Q2Lmctf::new(create_lmctf_rules())),
            deathball_live: Some(DeathballLive::new(
                DeathballSettings {
                    team1_skin: "",
                    team2_skin: "",
                    goal_limit: 0.0,
                },
                rerelease,
            )),
            mp_inventory: HashMap::new(),
            mp_armor: HashMap::new(),
            mp_powered: HashMap::new(),
            mp_traits: HashMap::new(),
            mp_deathmatch_flags: None,
            current_actor: None,
            help_changed: 0,
            disguise_violation: None,
            unsupported_actors: HashSet::new(),
            dodge_candidates: HashSet::new(),
            authored_targets: HashMap::new(),
            item_names: HashMap::new(),
            combat_provider: provider.clone(),
            inventory_provider: provider.clone(),
            movement_provider: provider.clone(),
            campaign: provider,
            damage_powerup_owner: None,
            source_damage_modifier: None,
        }
    }

    pub fn register_classname(&mut self, classname: &str) {
        self.registered.insert(classname.to_string());
    }

    /// Register a module item name (TS `Q2SpawnModule.itemName`).
    pub fn register_item_name(&mut self, classname: &str, name: &str) {
        self.item_names
            .insert(classname.to_string(), name.to_string());
    }

    /// First module item name for a classname (TS `itemName`).
    pub fn item_name(&self, classname: &str) -> Option<String> {
        self.item_names.get(classname).cloned()
    }

    /// Register a dodgeable projectile (TS `markDodgeable`).
    pub fn mark_dodgeable(&mut self, actor: &ActorId) {
        self.dodge_candidates.insert(actor.clone());
    }

    /// Live dodgeable projectiles (TS `dodgeables`): stale members
    /// (released, or no longer projectile+dodgeable) drop as found.
    pub fn dodgeables(&mut self) -> Vec<ActorId> {
        let candidates: Vec<ActorId> = self.dodge_candidates.iter().cloned().collect();
        let mut live: Vec<ActorId> = Vec::new();
        for id in candidates {
            let keep = self
                .entities
                .get(&id)
                .map(|entity| entity.projectile && entity.dodgeable)
                .unwrap_or(false);
            if keep {
                live.push(id);
            } else {
                self.dodge_candidates.remove(&id);
            }
        }
        live.sort_by_key(|id| self.source_slot_of(id));
        live
    }

    /// Register a foreign authored target (TS `authoredTargets` set
    /// by the session for actors owned by other providers).
    pub fn register_authored_target(&mut self, target: Q2AuthoredTarget) {
        self.authored_targets
            .insert(target.actor.id().clone(), target);
    }

    /// One foreign authored target by actor.
    pub fn authored_target(&self, actor: &ActorId) -> Option<&Q2AuthoredTarget> {
        self.authored_targets.get(actor)
    }

    /// Weapon-target observation (TS `weaponTarget`): host override
    /// first, else the local entity (`misc_explobox` is the BFG
    /// explobox); `None` for dead/unknown actors.
    pub fn weapon_target(&self, actor: &ActorId) -> Option<Q2WeaponTarget> {
        if !self.entities.contains_key(actor) && !self.host.actor_live(actor) {
            return None;
        }
        if let Some(target) = self.host.weapon_target_override(actor) {
            return Some(target);
        }
        self.entities.get(actor).map(|entity| Q2WeaponTarget {
            solid: entity.solid.clone(),
            laser_immune: entity.laser_immune,
            damageable_target: entity.damageable_target,
            bfg_explobox: entity.classname == "misc_explobox",
        })
    }

    /// Monster-target observation (TS `monsterTarget`): host
    /// override first, else the local entity with the notarget flag
    /// mask (`32`, plus rerelease `0x1008000`).
    pub fn monster_target(&self, actor: Option<&ActorId>) -> Option<Q2MonsterTarget> {
        let actor = actor?;
        if let Some(target) = self.host.monster_target_override(actor) {
            return Some(target);
        }
        self.entities.get(actor).map(|entity| Q2MonsterTarget {
            view_height: entity.view_height,
            notarget: entity.flags & (32 | if self.rerelease() { 0x1008000 } else { 0 }) != 0,
            invisible: false,
            light_level: entity.light_level,
            hostile_until: None,
        })
    }

    pub fn is_registered(&self, classname: &str) -> bool {
        self.registered.contains(classname)
    }

    /// Install the monster admission hook (`runtime.ts`
    /// `monsterAdmission`); replaces any previous hook.
    pub fn set_monster_admission(&mut self, admission: Option<Box<dyn MonsterAdmission>>) {
        self.monster_admission = admission;
    }

    /// Borrow the admission hook (for host-driven `resolve`/`spawn`).
    pub fn monster_admission(&self) -> Option<&dyn MonsterAdmission> {
        self.monster_admission.as_deref()
    }

    /// Set the attack-provenance providers (TS `options.campaign` /
    /// `combatProvider` / `inventoryProvider` / `movementProvider` /
    /// `damagePowerupOwner`).
    pub fn set_providers(
        &mut self,
        campaign: &str,
        combat: &str,
        inventory: &str,
        movement: &str,
        damage_powerup_owner: Option<&str>,
    ) {
        self.campaign = campaign.to_string();
        self.combat_provider = combat.to_string();
        self.inventory_provider = inventory.to_string();
        self.movement_provider = movement.to_string();
        self.damage_powerup_owner = damage_powerup_owner.map(|name| name.to_string());
    }

    /// Install the source damage modifier (TS
    /// `options.sourceDamageModifier`).
    pub fn set_source_damage_modifier(&mut self, modifier: Option<Box<dyn SourceDamageModifier>>) {
        self.source_damage_modifier = modifier;
    }

    /// Random value for source callbacks: the rerelease stream when
    /// the edition is rerelease and the host provides one (TS
    /// `host.rereleaseRandom`), else `host.random`.
    pub fn next_random(&mut self) -> f64 {
        if self.rerelease() {
            if let Some(value) = self.host.rerelease_random() {
                return value;
            }
        }
        self.host.random()
    }

    pub fn monster_definition(&self, classname: &str) -> Option<&Q2MonsterDefinition> {
        self.monster_defs.get(classname)
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub fn entity(&self, actor: &ActorId) -> Option<&Q2Entity> {
        self.entities.get(actor)
    }

    /// Mutable entity access (hosts/tests adjust fields directly).
    pub fn entity_mut(&mut self, actor: &ActorId) -> Option<&mut Q2Entity> {
        self.entities.get_mut(actor)
    }

    /// All live entity actors in source-slot order (TS
    /// `this.entities.values()` iteration, ordered by
    /// `sourceSlots` / `host.actors.sourceOf`): insertion order in
    /// TS source, sorted here because the in-crate table is a
    /// `HashMap`. Lets in-order scans enumerate every native entity
    /// via [`Self::entity`] without touching the private map;
    /// foreign authored targets are excluded (TS `entities`, not
    /// `targetActors`).
    pub fn entity_actors(&self) -> Vec<ActorId> {
        let mut actors: Vec<ActorId> = self.entities.keys().cloned().collect();
        actors.sort_by_key(|id| self.source_slot_of(id));
        actors
    }

    /// Capture the live linear-motion table (`Q2LinearMotion::capture`).
    pub fn linear_capture(&self) -> Q2LinearMotionCheckpoint {
        self.linear.capture()
    }

    /// Capture the live angular-motion table (`Q2AngularMotion::capture`).
    pub fn angular_capture(&self) -> crate::q2_foundation::Q2AngularMotionCheckpoint {
        self.angular.capture()
    }

    /// Capture the mover module (`Q2MoverModule::capture`).
    pub fn movers_capture(&self) -> crate::q2_movers::MoverCheckpoint {
        self.movers.capture()
    }

    pub fn counters(&self) -> &Q2Counters {
        &self.counters
    }

    /// Deathball team scores (`Q2DeathBall::scores`).
    pub fn deathball_scores(&self) -> (i32, i32) {
        self.deathball.scores()
    }

    pub fn options(&self) -> &Q2GameOptions {
        &self.options
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    fn rerelease(&self) -> bool {
        self.options.edition == Q2Edition::Rerelease
    }

    fn monster_move_range(&self, move_name: &str, kind: &str) -> (i32, i32) {
        let rerelease = self.rerelease();
        if kind == "soldier" {
            let moves = if rerelease {
                RERELEASE_SOLDIER_MOVES
            } else {
                CLASSIC_SOLDIER_MOVES
            };
            if let Some(entry) = move_by_name(moves, move_name) {
                return (entry.first_frame, entry.last_frame);
            }
        } else if kind == "infantry" {
            let moves = if rerelease {
                RERELEASE_INFANTRY_MOVES
            } else {
                CLASSIC_INFANTRY_MOVES
            };
            if let Some(entry) = move_by_name(moves, move_name) {
                return (entry.first_frame, entry.last_frame);
            }
        }
        (0, 30)
    }

    fn allocate_actor(&mut self, fields: &Q2SpawnFields) -> OwnedActor {
        let definition = format!("q2:{}", fields.classname);
        self.allocate_actor_with(fields, &definition)
    }

    /// `allocateActor` (TS `entity-services.ts`): reusable-slot scan,
    /// registry allocation at the source slot, then shared-body
    /// creation at the authored origin/angles with zero bounds.
    fn allocate_actor_with(&mut self, fields: &Q2SpawnFields, definition: &str) -> OwnedActor {
        let now = self.host.now();
        let freed: Vec<i32> = self.freed_slots.keys().copied().collect();
        let times: Vec<f64> = freed.iter().map(|key| self.freed_slots[key]).collect();
        let reusable = reusable_slot(&freed, &times, now);
        let slot_i32 = allocated_slot(&fields.classname, reusable, &mut self.next_source_slot);
        self.freed_slots.remove(&slot_i32);
        let slot = slot_i32.max(0) as u32;
        let generation = *self.generations.get(&slot).unwrap_or(&0);
        self.generations.insert(slot, generation + 1);
        let id = self.identity.actor(slot, generation);
        let provider = self.options.provider.clone();
        let owned = self.identity.owned_actor(id.clone(), provider.clone());
        self.source_slots.insert(id, slot);
        // Registry + body wiring (`allocateAtSource` + `bodies.create`).
        self.host
            .register_actor(&owned, &provider, slot_i32, definition);
        let origin = vector_field(fields, "origin");
        let angles = if fields.get("angles").is_some() {
            vector_field(fields, "angles")
        } else {
            [0.0, number_field(fields, "angle", 0.0), 0.0]
        };
        self.host.create_body(
            &owned,
            &Q2BodyState {
                origin,
                angles,
                velocity: [0.0, 0.0, 0.0],
                bounds_min: [0.0, 0.0, 0.0],
                bounds_max: [0.0, 0.0, 0.0],
                ground: None,
            },
        );
        owned
    }

    fn mover_speed(&self, entity: &mut Q2Entity) {
        if entity.classname == "func_plat" {
            let raw = entity.speed;
            entity.speed = if raw == 0.0 {
                plat_speed(None)
            } else {
                plat_speed(Some(raw))
            };
            let distance = integer_field(&entity.spawn, "distance", 128) as f64;
            entity.plat_top = entity.origin;
            entity.plat_bottom = [
                entity.origin[0],
                entity.origin[1],
                entity.origin[2] - distance,
            ];
            entity.motion = "push".to_string();
            entity.solid = "brush".to_string();
        } else if entity.classname == "func_door" || entity.classname == "func_door_rotating" {
            let raw = if entity.speed == 0.0 {
                100.0
            } else {
                entity.speed
            };
            let base = door_speed(false, false);
            let deathmatch = self.options.mode == Q2GameMode::Deathmatch;
            let doubled = deathmatch_speed(base, deathmatch);
            entity.speed = if raw != 100.0 && raw > 0.0 {
                raw
            } else {
                doubled as f64
            };
            entity.motion = "push".to_string();
            entity.solid = "brush".to_string();
        } else {
            entity.motion = "push".to_string();
            entity.solid = "brush".to_string();
        }
    }

    fn bind_entity(&mut self, entity: &mut Q2Entity) {
        let classname = entity.classname.clone();
        let kind = entity_kind(&classname);
        match kind {
            Q2EntityKind::Monster => {
                let def = self.monster_defs.get(&classname).copied();
                if let Some(def) = def {
                    entity.monster_kind = Some(def.kind.to_string());
                    entity.model = def.model.to_string();
                    entity.skin = def.skin;
                    entity.scale = def.scale;
                    entity.max_health = def.health;
                    entity.health = def.health;
                    entity.current_move = def.initial_move.to_string();
                    let (first, last) = self.monster_move_range(def.initial_move, def.kind);
                    entity.move_first = first;
                    entity.move_last = last;
                    entity.frame = first;
                    entity.move_index = 0;
                    entity.view_height = 22.0;
                    entity.bounds_min = def.bounds_min;
                    entity.bounds_max = def.bounds_max;
                    let pain = format!("{}_pain", def.kind);
                    let die = format!("{}_death", def.kind);
                    entity.pain = Some(pain.clone());
                    entity.die = Some(die.clone());
                    // TS binds live closures (registered by spawn modules);
                    // here names are registered so `dispatch_pain/die`
                    // resolve through the registry.
                    let _ = self
                        .callbacks
                        .register(CallbackFamily::Pain, &[(&pain, pain.as_str())]);
                    let _ = self
                        .callbacks
                        .register(CallbackFamily::Die, &[(&die, die.as_str())]);
                    entity.think = Some("monster_stand".to_string());
                    self.counters.total_monsters += 1;
                }
            }
            Q2EntityKind::Mover => {
                self.mover_speed(entity);
                entity.think = Some("plat_go_down".to_string());
                // `Q2MoverModule::spawn` plans override the plat default
                // for door/train/rotating/bobbing/path classnames.
                let slot = entity.source_slot;
                let origin = entity.origin;
                let spawnflags = entity.spawnflags;
                let size = [0.0, 0.0, 0.0];
                let deathmatch = self.options.mode == Q2GameMode::Deathmatch;
                let authored_speed = entity.speed;
                let authored_wait = entity.wait;
                if let Ok(plan) = self.movers.spawn_plan(
                    &classname,
                    spawnflags,
                    size,
                    origin,
                    deathmatch,
                    self.rerelease(),
                    authored_speed,
                    authored_wait,
                    0.0,
                ) {
                    match plan.kind {
                        "door" => {
                            self.movers.register_door(
                                slot,
                                &plan,
                                classname == "func_door_rotating",
                                classname == "func_water",
                                classname == "func_button",
                                authored_wait,
                            );
                            entity.use_ = plan.use_.map(|name| name.to_string());
                            entity.touch = plan.touch.map(|name| name.to_string());
                        }
                        "train" => {
                            self.movers
                                .register_train(slot, classname == "misc_strogg_ship");
                            entity.use_ = plan.use_.map(|name| name.to_string());
                        }
                        "rotating" => {
                            let movedir = crate::q2_foundation_movers::rotating_movedir(spawnflags);
                            self.movers.register_rotating(
                                slot,
                                movedir,
                                authored_speed,
                                entity.damage,
                            );
                            entity.use_ = plan.use_.map(|name| name.to_string());
                            entity.touch = plan.touch.map(|name| name.to_string());
                        }
                        "bobbing" => {
                            let height = size[2].max(32.0);
                            let top = [origin[0], origin[1], origin[2] + height];
                            self.movers.register_bobbing(
                                slot,
                                origin,
                                top,
                                authored_wait,
                                authored_speed,
                            );
                        }
                        "path" => {
                            let half = crate::q2_movers::path_half(classname == "point_combat");
                            self.movers.register_path(slot, half);
                            entity.touch = plan.touch.map(|name| name.to_string());
                        }
                        _ => {}
                    }
                    entity.think = Some(plan.think.to_string());
                }
            }
            Q2EntityKind::Worldspawn => {
                entity.think = Some("worldspawn".to_string());
            }
            Q2EntityKind::Player => {
                entity.view_height = 22.0;
                entity.think = Some("player_think".to_string());
            }
            Q2EntityKind::Trigger | Q2EntityKind::Scenery | Q2EntityKind::Turret => {
                entity.think = Some("use_touch".to_string());
            }
            Q2EntityKind::Other => {}
        }
    }

    fn attach(&mut self, actor: OwnedActor, fields: Q2SpawnFields) -> ActorId {
        let slot = *self.source_slots.get(actor.id()).unwrap_or(&0);
        let mut entity = Q2Entity::blank(actor.clone(), slot, fields.clone());
        entity.target = fields.get("target").unwrap_or("").to_string();
        entity.targetname = fields.get("targetname").unwrap_or("").to_string();
        entity.killtarget = fields.get("killtarget").unwrap_or("").to_string();
        entity.message = fields.get("message").unwrap_or("").to_string();
        entity.model = fields.get("model").unwrap_or("").to_string();
        let rerelease = self.rerelease();
        let raw_flags = integer_field(&fields, "spawnflags", 0);
        entity.spawnflags = masked_spawnflags(raw_flags, rerelease);
        entity.delay = number_field(&fields, "delay", 0.0);
        entity.wait = number_field(&fields, "wait", 0.0);
        entity.speed = number_field(&fields, "speed", 0.0);
        entity.accel = number_field(&fields, "accel", 0.0);
        entity.decel = number_field(&fields, "decel", 0.0);
        entity.count = integer_field(&fields, "count", 0);
        entity.noise = fields.get("noise").unwrap_or("").to_string();
        entity.map = fields.get("map").unwrap_or("").to_string();
        entity.volume = number_field(&fields, "volume", 0.0);
        entity.attenuation = number_field(&fields, "attenuation", 0.0);
        entity.random = number_field(&fields, "random", 0.0);
        entity.style = integer_field(&fields, "style", 0);
        entity.damage = integer_field(&fields, "dmg", 0);
        let hp = integer_field(&fields, "health", 0) as f64;
        entity.max_health = hp;
        entity.health = hp;
        entity.flags = 0;
        self.bind_entity(&mut entity);
        let id = actor.id().clone();
        self.entities.insert(id.clone(), entity);
        // Callback-table binding + entity registration (TS
        // `bindCallbacks` + `host.registerEntity?.(entity, this)`).
        self.host.bind_callbacks(&actor);
        self.host.register_entity(&id);
        id
    }

    /// Register a continuation around an existing shared actor and
    /// body, without spawning (TS `attach`): fails when the actor
    /// already has a continuation or has neither a shared body nor a
    /// foundation allocation.
    pub fn attach_actor(
        &mut self,
        actor: OwnedActor,
        fields: Q2SpawnFields,
    ) -> Result<ActorId, String> {
        if self.entities.contains_key(actor.id()) {
            return Err("Q2 actor already has an entity continuation".to_string());
        }
        let has_body = self.host.read_body(actor.id()).is_some();
        let allocated = self.source_slots.contains_key(actor.id());
        if !has_body && !allocated {
            return Err("Q2 entity attachment requires an existing shared body".to_string());
        }
        if !allocated {
            self.source_slots
                .insert(actor.id().clone(), actor.id().slot());
        }
        Ok(self.attach(actor, fields))
    }

    /// Run the spawn-module leg for one attached entity (TS
    /// `spawnEntity`): registered classnames are handled by
    /// `bind_entity`; anything else joins the unsupported set with
    /// the TS diagnostic. Returns true when a module handled it.
    pub fn spawn_entity(&mut self, actor: &ActorId) -> bool {
        let Some(entity) = self.entities.get(actor) else {
            return false;
        };
        let classname = entity.classname.clone();
        let ordinal = entity.spawn.ordinal;
        if self.is_registered(&classname) {
            return true;
        }
        self.unsupported.insert(classname.clone());
        self.unsupported_actors.insert(actor.clone());
        self.host.diagnostic(format!(
            "Q2 spawn handler not yet imported: {} at authored entity {}",
            classname, ordinal
        ));
        false
    }

    /// Spawn one authored field block (TS `spawn`: allocate, then
    /// `spawnEntity`).
    pub fn spawn(&mut self, fields: Q2SpawnFields) -> ActorId {
        let actor = self.allocate_actor(&fields);
        let id = self.attach(actor, fields);
        self.spawn_entity(&id);
        id
    }

    /// Create a runtime entity without an authored ordinal.
    pub fn create(&mut self, classname: &str, values: Vec<(String, String)>) -> ActorId {
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: classname.to_string(),
            values,
        };
        self.spawn(fields)
    }

    /// Authored map admission (`Q2Foundation::load`).
    /// Defaults to the full keep-set (`None`) and the installed
    /// `monster_admission` hook (if any).
    pub fn load(&mut self, source: &str) -> Result<Q2SpawnReport, String> {
        self.load_with_keep(source, None)
    }

    /// `load` with an explicit keep-set (`runtime.ts`
    /// `load(source, keep)`): worldspawn always spawns; other ordinals
    /// spawn only when kept.
    pub fn load_with_keep(
        &mut self,
        source: &str,
        keep: Option<&std::collections::HashSet<usize>>,
    ) -> Result<Q2SpawnReport, String> {
        let taken = self.monster_admission.take();
        let admission = taken.as_deref().map(|a| a as &dyn MonsterAdmission);
        let result = self.load_impl(source, keep, admission);
        self.monster_admission = taken;
        result
    }

    /// `load` with a caller-supplied admission hook overriding the
    /// installed one for this call.
    pub fn load_with_admission(
        &mut self,
        source: &str,
        keep: Option<&std::collections::HashSet<usize>>,
        admission: Option<&dyn MonsterAdmission>,
    ) -> Result<Q2SpawnReport, String> {
        self.load_impl(source, keep, admission)
    }

    /// Two-pass `load` implementation matching `runtime.ts`
    /// (`Q2Foundation::load`): a first pass resolves admission
    /// replacements (skipping inhibited / deathmatch-`monster_` rows),
    /// a second pass spawns with keep-filtering, inhibit-gating, and
    /// admission replacement.
    fn load_impl(
        &mut self,
        source: &str,
        keep: Option<&std::collections::HashSet<usize>>,
        admission: Option<&dyn MonsterAdmission>,
    ) -> Result<Q2SpawnReport, String> {
        let rerelease = self.rerelease();
        let parsed = parse_q2_entities(source, rerelease)?;
        // TS `authored: fields.length` counts keep-filtered rows too.
        let authored = parsed.len();
        let deathmatch = self.options.mode == Q2GameMode::Deathmatch;
        let coop = self.options.mode == Q2GameMode::Coop;
        // First pass: resolve replacements.
        let mut replacements: std::collections::HashMap<usize, ()> =
            std::collections::HashMap::new();
        // We store the resolved definition classname to avoid holding a
        // borrow across `resolve`; the admission hook owns the table.
        // The second pass re-resolves for the spawn call.
        let mut replacement_ordinals: std::collections::HashSet<usize> =
            std::collections::HashSet::new();
        if let Some(admission) = admission {
            for field in &parsed {
                if !keep_spawn(keep, field.ordinal) {
                    continue;
                }
                if inhibit_q2_spawn(field, deathmatch, rerelease, coop, self.options.skill) {
                    continue;
                }
                if deathmatch && field.classname.starts_with("monster_") {
                    continue;
                }
                if admission.resolve(&field.classname, field).is_some() {
                    replacement_ordinals.insert(field.ordinal);
                    replacements.insert(field.ordinal, ());
                }
            }
        }
        let mut inhibited_ordinals: Vec<usize> = Vec::new();
        let mut entities: Vec<ActorId> = Vec::new();
        let mut monsters: Vec<ActorId> = Vec::new();
        let mut replaced_actors: Vec<ActorId> = Vec::new();
        let mut removed_by_source: Vec<usize> = Vec::new();
        for field in parsed {
            let ordinal = field.ordinal;
            if !keep_spawn(keep, ordinal) {
                continue;
            }
            if inhibit_q2_spawn(&field, deathmatch, rerelease, coop, self.options.skill) {
                inhibited_ordinals.push(ordinal);
                continue;
            }
            if replacement_ordinals.contains(&ordinal) {
                if let Some(admission) = admission {
                    if let Some(def) = admission.resolve(&field.classname, &field) {
                        // TS allocates under the definition provider
                        // (`${definition.source.provider}/${classname}`);
                        // the in-crate definition carries no provider,
                        // so the game provider names the definition.
                        let definition = format!("{}/{}", self.options.provider, def.classname);
                        let actor = self.allocate_actor_with(&field, &definition);
                        let id = actor.id().clone();
                        // Inert combat placeholder (TS `combat.create`:
                        // health 0, no armor, mass 100, not damageable)
                        // until the admission spawn installs real stats.
                        self.host.combat_create(
                            &actor,
                            &Q2CombatState {
                                health: 0.0,
                                armor_regular: "none".to_string(),
                                armor_powered: "none".to_string(),
                                mass: 100.0,
                                can_take_damage: false,
                                invulnerable: false,
                                team: None,
                            },
                        );
                        // The in-crate entity is attached with the
                        // definition stats so `monsters` counts it
                        // uniformly; TS replaced actors are reported
                        // separately from `spawned`.
                        let mut replacement = Q2SpawnFields {
                            ordinal,
                            classname: field.classname.clone(),
                            values: field.values.clone(),
                        };
                        replacement
                            .values
                            .push(("health".to_string(), (def.health as i32).to_string()));
                        let replaced_id = self.attach(actor.clone(), replacement);
                        if self
                            .entities
                            .get(&replaced_id)
                            .map(|e| e.monster_kind.is_some())
                            .unwrap_or(false)
                        {
                            monsters.push(replaced_id.clone());
                        }
                        replaced_actors.push(replaced_id.clone());
                        let _ = id;
                        admission.spawn(&replaced_id, &field, &def);
                        continue;
                    }
                }
            }
            let id = self.spawn(field);
            // TS: live spawns report as `spawned`; a spawn whose
            // module removed/released its actor is `removedBySource`.
            let live = self.entities.contains_key(&id) && self.host.actor_live(&id);
            if !live {
                if self.entities.contains_key(&id) {
                    self.handle_release(&id);
                }
                removed_by_source.push(ordinal);
                continue;
            }
            entities.push(id.clone());
            if self
                .entities
                .get(&id)
                .map(|e| e.monster_kind.is_some())
                .unwrap_or(false)
            {
                monsters.push(id);
            }
        }
        self.find_teams();
        // TS reports the cumulative unsupported set in entity order.
        let mut unsupported_ids: Vec<ActorId> = self.unsupported_actors.iter().cloned().collect();
        unsupported_ids.sort_by_key(|id| self.source_slot_of(id));
        let unsupported_classnames: Vec<String> = unsupported_ids
            .iter()
            .filter_map(|id| self.entities.get(id).map(|entity| entity.classname.clone()))
            .collect();
        Ok(Q2SpawnReport {
            authored,
            inhibited: inhibited_ordinals.len(),
            spawned: entities.len(),
            replaced: replaced_actors.len(),
            unsupported: unsupported_classnames.len(),
            entities,
            monsters,
            inhibited_ordinals,
            unsupported_classnames,
            replaced_actors,
            removed_by_source,
        })
    }

    /// `G_FindTeams` plus the rerelease `G_FixTeams` train repair.
    pub fn find_teams(&mut self) {
        let rerelease = self.rerelease();
        let mut ordered: Vec<ActorId> = self.entities.keys().cloned().collect();
        ordered.sort_by_key(|id| *self.source_slots.get(id).unwrap_or(&0));
        let team_of = |this: &Self, id: &ActorId| -> Option<String> {
            let entity = this.entities.get(id)?;
            team_name(&entity.spawn).map(|name| name.to_string())
        };
        let mut masters: Vec<ActorId> = Vec::new();
        for candidate in ordered.clone() {
            let Some(name) = team_of(self, &candidate) else {
                continue;
            };
            let flagged = self.entities[&candidate].flags & TEAM_MEMBER_FLAG != 0;
            if flagged {
                continue;
            }
            let master_slot = *self.source_slots.get(&candidate).unwrap_or(&0) as i32;
            let _ = name;
            let _ = master_slot;
            masters.push(candidate);
        }
        for master in masters {
            let Some(name) = team_of(self, &master) else {
                continue;
            };
            // TS re-checks the member flag per row (earlier masters
            // flag their members), then sets the master unconditionally.
            if self.entities[&master].flags & TEAM_MEMBER_FLAG != 0 {
                continue;
            }
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master.clone());
                if rerelease {
                    entity.flags |= 0x4000000;
                }
            }
            let master_slot = *self.source_slots.get(&master).unwrap_or(&0) as i32;
            let mut chain_head = master.clone();
            for member in ordered.clone() {
                if member.equals(&master) {
                    continue;
                }
                let member_slot = *self.source_slots.get(&member).unwrap_or(&0) as i32;
                let member_team = team_of(self, &member);
                let already = self.entities[&member].flags & TEAM_MEMBER_FLAG != 0;
                let eligible = team_member_eligible(
                    member.equals(&master),
                    member_slot,
                    master_slot,
                    member_team.as_deref() == Some(name.as_str()),
                    already,
                );
                if !eligible {
                    continue;
                }
                if let Some(prev) = self.entities.get_mut(&chain_head) {
                    prev.team_chain = Some(member.clone());
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master.clone());
                    entity.flags |= TEAM_MEMBER_FLAG;
                }
                chain_head = member;
            }
        }
        if !rerelease {
            return;
        }
        let mut trains: Vec<ActorId> = Vec::new();
        for candidate in ordered {
            let Some(name) = team_of(self, &candidate) else {
                continue;
            };
            let (classname, spawnflags, flagged) = {
                let entity = &self.entities[&candidate];
                (
                    entity.classname.clone(),
                    entity.spawnflags,
                    entity.flags & TEAM_MEMBER_FLAG != 0,
                )
            };
            let _ = name;
            if train_repair_applies(&classname, spawnflags, flagged) {
                trains.push(candidate);
            }
        }
        for master in trains {
            let Some(name) = team_of(self, &master) else {
                continue;
            };
            let master_speed = self.entities[&master].speed;
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master.clone());
                entity.team_chain = None;
                entity.flags = (entity.flags & !TEAM_MEMBER_FLAG) | 0x4000000;
            }
            let mut chain_head = master.clone();
            let mut others: Vec<ActorId> = self.entities.keys().cloned().collect();
            others.sort_by_key(|id| *self.source_slots.get(id).unwrap_or(&0));
            for member in others {
                if member.equals(&master) {
                    continue;
                }
                let member_team = team_of(self, &member);
                if member_team.as_deref() != Some(name.as_str()) {
                    continue;
                }
                if let Some(prev) = self.entities.get_mut(&chain_head) {
                    prev.team_chain = Some(member.clone());
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master.clone());
                    entity.team_chain = None;
                    entity.flags = (entity.flags & !0x4000000) | TEAM_MEMBER_FLAG;
                    entity.speed = master_speed;
                }
                // TS `this.motion(member, "push")`: full motion record.
                self.motion(&member, "push");
                chain_head = member;
            }
        }
    }

    /// Walk the team chain (TS `pushTeam`): resolve through
    /// `teamMaster` first, then follow `teamChain` from the master.
    pub fn push_team(&self, actor: &ActorId) -> Vec<ActorId> {
        let Some(entity) = self.entities.get(actor) else {
            return Vec::new();
        };
        let master = entity
            .team_master
            .clone()
            .filter(|id| self.entities.contains_key(id))
            .unwrap_or_else(|| actor.clone());
        let mut out: Vec<ActorId> = Vec::new();
        let mut current = Some(master);
        while let Some(id) = current {
            out.push(id.clone());
            current = self
                .entities
                .get(&id)
                .and_then(|entity| entity.team_chain.clone());
        }
        out
    }

    /// Targets sharing a `targetname`, in source-slot order.
    pub fn targets(&self, name: &str) -> Vec<ActorId> {
        if name.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<ActorId> = self
            .entities
            .values()
            .filter(|entity| entity.targetname == name)
            .map(|entity| entity.actor.id().clone())
            .collect();
        found.sort_by_key(|id| *self.source_slots.get(id).unwrap_or(&0));
        found
    }

    /// One random target among the first eight matches.
    pub fn pick_target(&mut self, name: &str) -> Option<ActorId> {
        let targets = self.targets(name);
        let index = pick_target_index(targets.len(), self.host.random())?;
        targets.get(index).cloned()
    }

    /// Registry-release cleanup (TS `host.actors.onRelease` handler
    /// registered in the `Q2EntityServices` constructor): drop the
    /// unsupported/dodge/authored records, free the source slot for
    /// reuse when it is above the client range, and delete the
    /// continuation. Session hosts that release an actor directly
    /// call this to mirror the TS callback.
    pub fn handle_release(&mut self, actor: &ActorId) {
        self.unsupported_actors.remove(actor);
        self.dodge_candidates.remove(actor);
        self.authored_targets.remove(actor);
        let slot = self
            .source_slots
            .get(actor)
            .map(|value| *value as i32)
            .or_else(|| self.host.registry_source_slot(actor));
        if let Some(slot) = slot {
            if slot > self.options.max_clients {
                let now = self.host.now();
                self.freed_slots.insert(slot, now);
            }
        }
        self.source_slots.remove(actor);
        self.entities.remove(actor);
        self.host.schedule(actor, None);
    }

    /// Remove one entity (TS `remove`): unlink the body; `bodyque`
    /// and client-slot actors are never released; otherwise cancel
    /// the think, hide the actor, and release it through the
    /// registry (which runs `handle_release` cleanup in-crate).
    pub fn remove(&mut self, actor: &ActorId) {
        let Some((owned, classname, source_slot)) = self.entities.get(actor).map(|entity| {
            (
                entity.actor.clone(),
                entity.classname.clone(),
                entity.source_slot as i32,
            )
        }) else {
            return;
        };
        self.host.unlink_body(&owned);
        if classname == "bodyque" || source_slot <= self.options.max_clients {
            return;
        }
        self.cancel(actor);
        self.host
            .emit_presentation(&Q2PresentationEvent::Visibility {
                actor: actor.clone(),
                visible: false,
            });
        self.host.release_actor(&owned);
        self.handle_release(actor);
    }

    /// Schedule a think (`schedule` in entity-services).
    pub fn schedule(&mut self, actor: &ActorId, delay: f64, think: &str) {
        let rerelease = self.rerelease();
        let now = self.host.now();
        let due = schedule_time(now, delay, rerelease);
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.think = Some(think.to_string());
            entity.next_think = Some(due);
        }
        self.host.schedule(actor, Some(due));
    }

    /// Cancel a scheduled think.
    pub fn cancel(&mut self, actor: &ActorId) {
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.think = None;
            entity.next_think = None;
        }
        self.host.schedule(actor, None);
    }

    fn advance_monster_frame(&mut self, actor: &ActorId) -> bool {
        let due = schedule_time(self.host.now(), 0.1, self.rerelease());
        let Some(entity) = self.entities.get_mut(actor) else {
            return false;
        };
        if entity.monster_kind.is_none() || entity.dead {
            return false;
        }
        let span = (entity.move_last - entity.move_first + 1).max(1);
        entity.move_index = (entity.move_index + 1) % span;
        entity.frame = entity.move_first + entity.move_index;
        entity.next_think = Some(due);
        let id = actor.clone();
        self.host.schedule(&id, Some(due));
        true
    }

    fn advance_plat(&mut self, actor: &ActorId) -> bool {
        let phase = self
            .entities
            .get(actor)
            .map(|entity| entity.plat_phase.clone());
        let Some(phase) = phase else {
            return false;
        };
        match phase.as_str() {
            "top" => {
                if let Some(entity) = self.entities.get_mut(actor) {
                    entity.plat_phase = "down".to_string();
                    entity.origin = entity.plat_bottom;
                    entity.think = Some("plat_go_up".to_string());
                }
            }
            "down" => {
                if let Some(entity) = self.entities.get_mut(actor) {
                    entity.plat_phase = "bottom".to_string();
                    entity.think = Some("plat_hit_bottom".to_string());
                }
            }
            "bottom" => {
                if let Some(entity) = self.entities.get_mut(actor) {
                    entity.plat_phase = "up".to_string();
                    entity.origin = entity.plat_top;
                    entity.think = Some("plat_go_down".to_string());
                }
            }
            _ => {
                if let Some(entity) = self.entities.get_mut(actor) {
                    entity.plat_phase = "top".to_string();
                    entity.think = Some("plat_go_down".to_string());
                }
            }
        }
        let due = schedule_time(self.host.now(), 0.5, self.rerelease());
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.next_think = Some(due);
        }
        self.host.schedule(actor, Some(due));
        true
    }

    /// Step one think dispatch (registry-resolved; the `dispatch_think`
    /// entry point below is the fallible form).
    pub fn think(&mut self, actor: &ActorId) -> bool {
        self.dispatch_think(actor).unwrap_or(false)
    }

    /// Step a fixed number of frames for all entities (test stepping).
    pub fn step(&mut self, count: usize) -> usize {
        let mut stepped = 0usize;
        for _ in 0..count {
            let actors: Vec<ActorId> = self.entities.keys().cloned().collect();
            for actor in actors {
                let emtpy = self
                    .entities
                    .get(&actor)
                    .map(|entity| entity.think.is_none())
                    .unwrap_or(true);
                if !emtpy && self.think(&actor) {
                    stepped += 1;
                }
            }
        }
        stepped
    }

    fn pain_move_for(&self, kind: &str, damage: f64) -> &'static str {
        match kind {
            "berserk" => {
                if damage < 20.0 {
                    "berserk_move_pain1"
                } else {
                    "berserk_move_pain2"
                }
            }
            "chick" => {
                if damage <= 10.0 {
                    "chick_move_pain1"
                } else if damage <= 25.0 {
                    "chick_move_pain2"
                } else {
                    "chick_move_pain3"
                }
            }
            "gunner" => {
                if damage <= 10.0 {
                    "gunner_move_pain3"
                } else if damage <= 25.0 {
                    "gunner_move_pain2"
                } else {
                    "gunner_move_pain1"
                }
            }
            "supertank" => {
                if damage <= 10.0 {
                    "supertank_move_pain1"
                } else if damage <= 25.0 {
                    "supertank_move_pain2"
                } else {
                    "supertank_move_pain3"
                }
            }
            "tank" => {
                if damage <= 30.0 {
                    "tank_move_pain1"
                } else if damage <= 60.0 {
                    "tank_move_pain2"
                } else {
                    "tank_move_pain3"
                }
            }
            "soldier" => "soldier_move_pain1",
            "infantry" => "infantry_move_pain1",
            _ => "pain",
        }
    }

    fn death_move_for(&self, kind: &str, damage: f64) -> &'static str {
        match kind {
            "berserk" => {
                if damage >= 50.0 {
                    "berserk_move_death1"
                } else {
                    "berserk_move_death2"
                }
            }
            "soldier" => "soldier_move_death1",
            "infantry" => "infantry_move_death1",
            _ => "death",
        }
    }

    /// Pain dispatch: subtract health, select the pain move unless dead.
    pub fn pain(&mut self, actor: &ActorId, damage: f64) -> Option<String> {
        let kind = self.entities.get(actor)?.monster_kind.clone()?;
        let (already_dead, pain_time) = {
            let entity = self.entities.get(actor)?;
            (entity.dead, entity.pain_time)
        };
        if already_dead {
            return None;
        }
        let now = self.host.now();
        if now < pain_time {
            return None;
        }
        let next = self.pain_move_for(kind.as_str(), damage);
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.health -= damage;
            if entity.health <= 0.0 {
                return None;
            }
            entity.pain_time = now + 3.0;
            entity.current_move = next.to_string();
        }
        Some(next.to_string())
    }

    /// Die dispatch: mark dead, select the death move, gib below threshold.
    pub fn die(&mut self, actor: &ActorId, damage: f64) -> Option<String> {
        let (kind, gib_health, already_dead) = {
            let entity = self.entities.get(actor)?;
            let kind = entity
                .monster_kind
                .clone()
                .unwrap_or_else(|| entity.classname.clone());
            let defs = q2_all_monster_definitions(self.rerelease());
            let def = find_monster_definition(&defs, &entity.classname)
                .map(|entry| entry.gib_health)
                .unwrap_or(-40.0);
            (kind, def, entity.dead)
        };
        if already_dead {
            return None;
        }
        let next = self.death_move_for(kind.as_str(), damage);
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.health -= damage;
            entity.dead = true;
            entity.current_move = next.to_string();
            entity.visible = true;
            if entity.health <= gib_health {
                entity.gibbed = true;
                entity.model = "models/objects/gibs/sm_meat/tris.md2".to_string();
                entity.velocity = gib_velocity(damage, 0.5, 0.5, 0.5);
            }
        }
        self.counters.killed_monsters += 1;
        Some(next.to_string())
    }

    /// Touch dispatch: movers report the touch; monsters ignore.
    pub fn touch(&mut self, actor: &ActorId, other: &ActorId) -> Option<String> {
        let entity = self.entities.get(actor)?;
        if entity.touch.is_some() {
            Some(entity.touch.clone().unwrap())
        } else if entity.classname == "func_plat" {
            Some("Touch_Plat_Center".to_string())
        } else if entity.touch.is_none() {
            let _ = other;
            None
        } else {
            None
        }
    }

    /// Use dispatch: reset the mover phase to `top`.
    pub fn use_target(&mut self, actor: &ActorId) -> bool {
        if let Some(entity) = self.entities.get_mut(actor) {
            if entity.classname == "func_plat" {
                entity.plat_phase = "top".to_string();
                entity.origin = entity.plat_top;
                entity.think = Some("plat_go_down".to_string());
                true
            } else {
                let _ = entity;
                false
            }
        } else {
            false
        }
    }

    /// Eye height for a player entity (covers gib/dead/ducked mapping).
    pub fn eye_height(&self, actor: &ActorId) -> f64 {
        let entity = self.entities.get(actor);
        let (gibbed, dead, ducked) = match entity {
            Some(entry) => (entry.gibbed, entry.dead, false),
            None => (false, false, false),
        };
        eye_height(gibbed, dead, ducked)
    }

    /// Attach a player actor (`attachPlayer`): wraps an existing actor with
    /// `Q2PlayerState` defaults. Allocates at the given source slot.
    pub fn attach_player(&mut self, slot: u32, entered_at: f64) -> ActorId {
        let now = self.host.now();
        let generation = *self.generations.get(&slot).unwrap_or(&0);
        self.generations.insert(slot, generation + 1);
        let id = self.identity.actor(slot, generation);
        let owned = self
            .identity
            .owned_actor(id.clone(), self.options.provider.clone());
        self.source_slots.insert(id.clone(), slot);
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: "player".to_string(),
            values: vec![],
        };
        let mut entity = Q2Entity::blank(owned.clone(), slot, fields);
        entity.max_health = 100.0;
        entity.health = 100.0;
        entity.view_height = 22.0;
        entity.think = Some("player_think".to_string());
        let mut state = Q2PlayerState::new(slot as i32, entered_at.max(now));
        state.air_finished = now + 12.0;
        entity.player = Some(Q2PlayerRuntime {
            state,
            rules: Q2PlayerRules::default(),
        });
        self.entities.insert(id.clone(), entity);
        // Registry/body/callback wiring for the player slot (the
        // session allocated this actor; record it like `attach`).
        let provider = self.options.provider.clone();
        self.host
            .register_actor(&owned, &provider, slot as i32, "q2:player");
        self.host.bind_callbacks(&owned);
        self.host.register_entity(&id);
        id
    }

    /// Wrap the session's existing player actor (TS
    /// `attachPlayer(actor: OwnedActor)`): an existing continuation
    /// is returned unchanged; otherwise attach with player fields
    /// (`maxHealth` 100, `viewHeight` 22; character/movement state
    /// stays with their own providers).
    pub fn attach_player_actor(&mut self, actor: OwnedActor) -> ActorId {
        if self.entities.contains_key(actor.id()) {
            return actor.id().clone();
        }
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: "player".to_string(),
            values: vec![],
        };
        let id = self.attach(actor, fields);
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.max_health = 100.0;
            entity.health = 100.0;
            entity.view_height = 22.0;
        }
        id
    }

    /// Player think: drowning timer, respawn gating and eye height refresh.
    pub fn player_think(&mut self, actor: &ActorId) -> bool {
        let (dead, respawn_time, air_finished) = {
            let Some(entity) = self.entities.get(actor) else {
                return false;
            };
            let Some(player) = &entity.player else {
                return false;
            };
            (
                player.state.dead,
                player.state.respawn_time,
                player.state.air_finished,
            )
        };
        let now = self.host.now();
        let _ = (respawn_time, air_finished, now);
        let _ = dead;
        let due = schedule_time(now, 0.1, self.rerelease());
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.frame += 1;
            if entity.frame > 39 {
                entity.frame = 0;
            }
            entity.next_think = Some(due);
        }
        self.host.schedule(actor, Some(due));
        true
    }

    /// Player pain: debounce, damage accumulation and gib check.
    pub fn player_pain(&mut self, actor: &ActorId, damage: f64) -> bool {
        let now = self.host.now();
        let Some(entity) = self.entities.get_mut(actor) else {
            return false;
        };
        let Some(player) = &mut entity.player else {
            return false;
        };
        if player.state.dead || now < player.state.pain_debounce {
            return false;
        }
        player.state.pain_debounce = now + 1.0;
        player.state.damage_blood += damage;
        entity.health -= damage;
        entity.pain_time = now + 1.0;
        if entity.health <= GIB_HEALTH {
            entity.gibbed = true;
            player.state.gibbed = true;
        }
        true
    }

    /// Player die: dead flag, respawn timer, death animation frame.
    pub fn player_die(&mut self, actor: &ActorId, damage: f64) -> bool {
        let now = self.host.now();
        let Some(entity) = self.entities.get_mut(actor) else {
            return false;
        };
        if entity.dead {
            return false;
        }
        entity.dead = true;
        entity.health -= damage;
        entity.frame = 0;
        if let Some(player) = &mut entity.player {
            player.state.dead = true;
            player.state.respawn_time = now + RESPAWN_DELAY;
            player.state.animation_end = 39;
            if entity.health <= GIB_HEALTH {
                entity.gibbed = true;
                player.state.gibbed = true;
                entity.model = "models/objects/gibs/sm_meat/tris.md2".to_string();
            }
        }
        entity.velocity = gib_velocity(damage, 0.5, 0.5, 0.5);
        true
    }

    /// Respawn readiness through the `respawn_ready` kernel.
    pub fn player_respawn_ready(&self, actor: &ActorId, latched: i32) -> bool {
        let deathmatch = self.options.mode == Q2GameMode::Deathmatch;
        respawn_ready(deathmatch, self.options.deathmatch_flags, latched)
            && self
                .entities
                .get(actor)
                .map(|entity| entity.dead)
                .unwrap_or(false)
    }

    /// Reset a dead player to spawn state.
    pub fn player_respawn(&mut self, actor: &ActorId) {
        let now = self.host.now();
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.dead = false;
            entity.gibbed = false;
            entity.health = 100.0;
            entity.max_health = 100.0;
            entity.frame = 0;
            if let Some(player) = &mut entity.player {
                player.state.dead = false;
                player.state.gibbed = false;
                player.state.respawn_time = 0.0;
                player.state.air_finished = now + 12.0;
                player.state.animation_end = 39;
            }
        }
    }

    /// Player state accessor.
    pub fn player_state(&self, actor: &ActorId) -> Option<&Q2PlayerState> {
        self.entities
            .get(actor)?
            .player
            .as_ref()
            .map(|player| &player.state)
    }
}

// ---------------------------------------------------------------------------
// Live execution (`Q2EntityServices` / `Q2Foundation` in
// `foundation/entity-services.ts` + `foundation/runtime.ts`): spawn/attach
// (above) plus `move`/`link`/`solid`/`motion`, `useTargets`, `canDamage`/
// `radiusDamage`/`damage`, callback-registry dispatch, schedule execution
// (`step_time`), motion steppers, and checkpoint wiring — all executing
// in-crate over the in-memory world (`MockQ2Host`, the `MockQ1Host`
// analogue) through the existing host trait.
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::{
    capture_entity_checkpoint, Q2EntityCallbacks, Q2EntityCheckpoint, Q2EntityLinks, Q2EntitySpawn,
    Q2EntityValues, Q2FoundationCheckpoint, SavedActor, CHECKPOINT_VERSION,
};
use crate::q2_motion::{restore_linear_motion, Q2LinearMotionCheckpoint};

impl<H: Q2Host> Q2Foundation<H> {
    /// Source slot of an actor (TS
    /// `host.actors.sourceOf(actor)?.slot ?? actor.slot`): the shared
    /// registry wins, then the in-crate allocation map, then the
    /// identity slot.
    pub fn source_slot_of(&self, actor: &ActorId) -> i32 {
        if let Some(slot) = self.host.registry_source_slot(actor) {
            return slot;
        }
        self.source_slots
            .get(actor)
            .map(|slot| *slot as i32)
            .unwrap_or(actor.slot() as i32)
    }

    /// Liveness through the registry and local maps (TS
    /// `host.actors.isLive` as read by `load`/`useTargets`).
    pub fn actor_live(&self, actor: &ActorId) -> bool {
        (self.entities.contains_key(actor) || self.authored_targets.contains_key(actor))
            && self.host.actor_live(actor)
    }

    /// Find a live actor by identity slot.
    pub fn entity_by_slot(&self, slot: u32) -> Option<ActorId> {
        self.entities.keys().find(|id| id.slot() == slot).cloned()
    }

    /// `currentActor` invoke scoping (TS `invoke` / `runActor`).
    pub fn current_actor(&self) -> Option<ActorId> {
        self.current_actor.clone()
    }

    /// `helpChanged` (`use_target_help` firings).
    pub fn help_changed(&self) -> i32 {
        self.help_changed
    }

    /// `disguiseViolation` (actor + expiry).
    pub fn disguise_violation(&self) -> Option<(ActorId, f64)> {
        self.disguise_violation.clone()
    }

    /// Register callback names into the live registry
    /// (`sourceCallbacks.register`).
    pub fn register_callbacks(
        &mut self,
        family: CallbackFamily,
        definitions: &[(&str, &str)],
    ) -> Result<(), String> {
        self.callbacks.register(family, definitions)
    }

    /// Register one trajectory projection keyed by a named touch
    /// callback (`Q2SourceCallbacks::register` trajectory leg).
    pub fn register_trajectory(&mut self, touch: &str, projector: &str) -> Result<(), String> {
        self.callbacks.register_trajectory(touch, projector)
    }

    /// Body truth for one actor: `(origin, velocity)` (shared body
    /// table first, entity fields as the in-crate fallback).
    pub fn body(&self, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        self.body_state(actor)
            .map(|state| (state.origin, state.velocity))
    }

    /// Full body state (TS `body(entity)`: `host.bodies.read`,
    /// failing for released bodies — `None` here; entity fields are
    /// the fallback when the host holds no body table entry).
    pub fn body_state(&self, actor: &ActorId) -> Option<Q2BodyState> {
        if let Some(state) = self.host.read_body(actor) {
            return Some(state);
        }
        self.entities.get(actor).map(|entity| Q2BodyState {
            origin: entity.origin,
            angles: entity.angles,
            velocity: entity.velocity,
            bounds_min: entity.bounds_min,
            bounds_max: entity.bounds_max,
            ground: None,
        })
    }

    /// `move` (TS `move`: keyword in Rust, hence `move_body`): apply
    /// the partial body write through the shared body table, then
    /// optionally link.
    pub fn move_body(
        &mut self,
        actor: &ActorId,
        origin: Option<[f64; 3]>,
        velocity: Option<[f64; 3]>,
        link: bool,
    ) -> bool {
        self.move_body_full(
            actor,
            Q2BodyChanges {
                origin,
                velocity,
                ..Q2BodyChanges::default()
            },
            link,
        )
    }

    /// Partial body write (TS `move(entity, changes, link)`:
    /// `bodies.write(actor, {...body(entity), ...changes})`).
    pub fn move_body_full(&mut self, actor: &ActorId, changes: Q2BodyChanges, link: bool) -> bool {
        let Some(mut state) = self.body_state(actor) else {
            return false;
        };
        if let Some(value) = changes.origin {
            state.origin = value;
        }
        if let Some(value) = changes.angles {
            state.angles = value;
        }
        if let Some(value) = changes.velocity {
            state.velocity = value;
        }
        if let Some((min, max)) = changes.bounds {
            state.bounds_min = min;
            state.bounds_max = max;
        }
        if let Some(value) = changes.ground {
            state.ground = value;
        }
        let owned = match self.entities.get(actor) {
            Some(entity) => entity.actor.clone(),
            None => return false,
        };
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.origin = state.origin;
            entity.angles = state.angles;
            entity.velocity = state.velocity;
            entity.bounds_min = state.bounds_min;
            entity.bounds_max = state.bounds_max;
        }
        self.host.write_body(&owned, &state);
        if link {
            self.host.link_body(actor);
        }
        true
    }

    /// `link`: link the body into spatial queries (TS
    /// `host.bodies.link`).
    pub fn link(&mut self, actor: &ActorId) -> bool {
        if !self.entities.contains_key(actor) {
            return false;
        }
        self.host.link_body(actor);
        true
    }

    /// `solid` (TS `solid`): set the solid kind; an inline model
    /// (`*N`) first adopts the host's inline-model bounds without
    /// linking, then `setSolid` carries the model index and links.
    pub fn solid(&mut self, actor: &ActorId, solid: &str) -> bool {
        let model = {
            let Some(entity) = self.entities.get_mut(actor) else {
                return false;
            };
            entity.solid = solid.to_string();
            entity
                .model
                .strip_prefix('*')
                .and_then(|index| index.parse::<i32>().ok())
        };
        if let Some(index) = model {
            if let Some(bounds) = self.host.inline_model_bounds(index) {
                self.move_body_full(
                    actor,
                    Q2BodyChanges {
                        bounds: Some(bounds),
                        ..Q2BodyChanges::default()
                    },
                    false,
                );
            }
        }
        self.host.set_solid_model(actor, solid, model);
        self.link(actor)
    }

    /// `motion` (TS `motion`): set the kind and submit the full
    /// `Q2Motion` record (body velocity, angular velocity, gravity,
    /// clip mask, owner) to the movement provider.
    pub fn motion(&mut self, actor: &ActorId, kind: &str) -> bool {
        {
            let Some(entity) = self.entities.get_mut(actor) else {
                return false;
            };
            entity.motion = kind.to_string();
        }
        let Some(entity) = self.entities.get(actor) else {
            return false;
        };
        let velocity = self
            .body_state(actor)
            .map(|state| state.velocity)
            .unwrap_or(entity.velocity);
        let motion = Q2Motion {
            actor: entity.actor.clone(),
            kind: kind.to_string(),
            velocity,
            angular_velocity: entity.angular_velocity,
            gravity: entity.gravity,
            gravity_vector: entity.gravity_vector,
            clip_mask: entity.clip_mask,
            owner: entity.owner.clone(),
        };
        self.host.set_motion_full(&motion);
        true
    }

    /// `show` (TS `show`): model event (attachments, frames, scale,
    /// alpha, skin, effects, render flags) then visibility.
    pub fn show(&mut self, actor: &ActorId) -> bool {
        let Some(entity) = self.entities.get(actor) else {
            return false;
        };
        let event = Q2PresentationEvent::Model {
            actor: actor.clone(),
            path: entity.model.clone(),
            attached_models: vec![
                entity.model2.clone(),
                entity.model3.clone(),
                entity.model4.clone(),
            ],
            frame: entity.frame,
            old_frame: entity.old_frame,
            scale: entity.scale,
            alpha: entity.alpha,
            skin: entity.skin,
            effects: entity.effects,
            render_flags: entity.render_flags,
        };
        let visible = entity.visible;
        self.host.emit_presentation(&event);
        self.host
            .emit_presentation(&Q2PresentationEvent::Visibility {
                actor: actor.clone(),
                visible,
            });
        true
    }

    /// `sound`: one-shot sound with TS defaults (channel 2).
    pub fn sound(&mut self, actor: &ActorId, path: &str) -> bool {
        self.sound_full(actor, path, 2, 1.0, 1.0)
    }

    /// `sound(entity, path, channel, volume, attenuation)` at the
    /// body origin.
    pub fn sound_full(
        &mut self,
        actor: &ActorId,
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: f64,
    ) -> bool {
        let Some(origin) = self.body_state(actor).map(|state| state.origin) else {
            return false;
        };
        self.host.emit_presentation(&Q2PresentationEvent::Sound {
            actor: Some(actor.clone()),
            origin,
            path: path.to_string(),
            channel,
            volume,
            attenuation,
            reliable: false,
            loop_kind: "once".to_string(),
            local: false,
        });
        true
    }

    /// Emit one typed presentation event (TS `host.emit`).
    pub fn emit(&mut self, event: &Q2PresentationEvent) {
        self.host.emit_presentation(event);
    }

    /// Projectile-behavior step (TS `applyProjectileBehavior`):
    /// attached bodies are skipped; a host weapon-behavior update
    /// is projected through `projectTrajectory`.
    pub fn apply_projectile_behavior(&mut self, actor: &ActorId, seconds: f64) {
        let Some(owned) = self.entities.get(actor).map(|entity| entity.actor.clone()) else {
            return;
        };
        if self.host.body_attachment(actor).is_some() {
            return;
        }
        let Some(body) = self.body_state(actor) else {
            return;
        };
        if let Some(update) = self.host.weapon_step(&owned, &body, seconds) {
            self.project_trajectory(actor, &update);
        }
    }

    /// Trajectory projection (TS `projectTrajectory`): resolve the
    /// touch callback's registered projector name (projector bodies
    /// are spawn-module closures in TS; in-crate the name resolution
    /// is the registry leg), then move and re-assert motion.
    pub fn project_trajectory(&mut self, actor: &ActorId, update: &WeaponTrajectoryUpdate) {
        let (touch, kind) = match self.entities.get(actor) {
            Some(entity) => (entity.touch.clone(), entity.motion.clone()),
            None => return,
        };
        if let Some(touch) = touch.as_deref() {
            let _ = self.callbacks.project_trajectory_name(touch);
        }
        let vec =
            |value: &quake_contracts::math::Vec3| [value.x as f64, value.y as f64, value.z as f64];
        self.move_body_full(
            actor,
            Q2BodyChanges {
                origin: Some(vec(&update.origin)),
                velocity: Some(vec(&update.velocity)),
                angles: Some(vec(&update.angles)),
                ..Q2BodyChanges::default()
            },
            true,
        );
        self.motion(actor, &kind);
    }

    /// `attack`: sequence number of the full provenance (kept for
    /// existing callers; `attack_provenance` returns the record).
    pub fn attack(
        &mut self,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        means_of_death: i32,
        flags: i32,
    ) -> i64 {
        self.attack_provenance(inflictor, attacker, means_of_death, flags, None)
            .sequence
    }

    /// `attack(inflictor, attacker, meansOfDeath, flags, weapon)`:
    /// post-increment sequence, source-clock time, and the provider
    /// set (weapon provider is the game provider; the damage
    /// powerup owner defaults to it).
    pub fn attack_provenance(
        &mut self,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) -> AttackProvenance {
        let sequence = self.sequence as i64;
        self.sequence += 1;
        AttackProvenance {
            sequence,
            time: SourceTime::Seconds(self.host.now()),
            attacker: attacker.cloned(),
            inflictor: Some(inflictor.clone()),
            originating_projectile: None,
            weapon,
            weapon_provider: self.options.provider.clone(),
            damage_powerup_owner: Some(
                self.damage_powerup_owner
                    .clone()
                    .unwrap_or_else(|| self.options.provider.clone()),
            ),
            combat_provider: self.combat_provider.clone(),
            inventory_provider: self.inventory_provider.clone(),
            movement_provider: self.movement_provider.clone(),
            cause: AttackProvenanceCause::Q2 {
                means_of_death,
                damage_flags: flags,
                native: None,
            },
        }
    }

    /// Convert provenance to the checkpoint `LiveAttack` shape
    /// (`lastAttack` on the damaged entity).
    fn live_attack(attack: &AttackProvenance) -> crate::q2_checkpoint::LiveAttack {
        let saved = |actor: &Option<ActorId>| {
            actor
                .as_ref()
                .map(|id| (id.slot() as i32, id.generation() as i32))
        };
        let (means_of_death, damage_flags) = match &attack.cause {
            AttackProvenanceCause::Q2 {
                means_of_death,
                damage_flags,
                ..
            } => (*means_of_death, *damage_flags),
            _ => (0, 0),
        };
        crate::q2_checkpoint::LiveAttack {
            sequence: attack.sequence,
            time: attack.time.to_seconds(),
            attacker: saved(&attack.attacker),
            inflictor: saved(&attack.inflictor),
            originating_projectile: saved(&attack.originating_projectile),
            weapon: attack.weapon.clone(),
            weapon_provider: attack.weapon_provider.clone(),
            damage_powerup_owner: attack.damage_powerup_owner.clone(),
            combat_provider: attack.combat_provider.clone(),
            inventory_provider: attack.inventory_provider.clone(),
            movement_provider: attack.movement_provider.clone(),
            cause_kind: "q2".to_string(),
            means_of_death,
            damage_flags,
        }
    }

    /// `applySourceDamageModifier` (`world/gameplay/damage-modifier.ts`):
    /// stale attacker/inflictor references null out; the modifier
    /// transforms the amount unless it already owns the damage
    /// powerup, and stamps itself as that owner either way. Source
    /// kick (knockback) is never transformed.
    pub fn apply_source_damage_modifier(&self, mut request: Q2DamageRequest) -> Q2DamageRequest {
        let Some(modifier) = self.source_damage_modifier.as_deref() else {
            return request;
        };
        let current =
            |actor: Option<ActorId>| -> Option<ActorId> { actor.filter(|id| self.actor_live(id)) };
        request.attack.attacker = current(request.attack.attacker.clone());
        request.attack.inflictor = current(request.attack.inflictor.clone());
        if request.attack.damage_powerup_owner.as_deref() != Some(modifier.owner().as_str()) {
            request.amount = modifier.transform(request.attack.attacker.clone(), request.amount);
        }
        request.attack.damage_powerup_owner = Some(modifier.owner().clone());
        request
    }

    /// Submit one damage request (TS `host.combat.apply` leg shared
    /// by `damage`/`radiusDamage`): record `lastAttack` on a local
    /// target, let the host combat authority commit when it holds
    /// state, else apply the in-crate health leg. Returns true when
    /// the target died.
    pub fn apply_damage_request(&mut self, request: &Q2DamageRequest) -> bool {
        let means = match &request.attack.cause {
            AttackProvenanceCause::Q2 { means_of_death, .. } => *means_of_death,
            _ => 0,
        };
        if let Some(inflictor) = request.attack.inflictor.as_ref() {
            self.host.note_damage(
                &request.target,
                inflictor,
                request.attack.attacker.as_ref(),
                request.amount,
                means,
            );
        }
        if let Some(entity) = self.entities.get_mut(&request.target) {
            entity.last_attack = Some(Self::live_attack(&request.attack));
        }
        if let Some(survived) = self.host.combat_apply(request) {
            return !survived;
        }
        self.apply_damage(&request.target, request.amount)
    }

    /// Apply one damage amount (health), dispatching `die` when lethal.
    /// Returns true when the target died.
    pub fn apply_damage(&mut self, target: &ActorId, amount: f64) -> bool {
        if self.entities.contains_key(target) {
            let is_monster = self.entities[target].monster_kind.is_some();
            if is_monster {
                // `pain`/`die` both subtract health; lethal goes to
                // `die`, otherwise the debounced `pain` dispatch.
                let health = self.entities[target].health;
                if health - amount <= 0.0 {
                    let _ = self.die(target, amount);
                    return true;
                }
                let _ = self.pain(target, amount);
                return false;
            }
        }
        let died = {
            let Some(entity) = self.entities.get_mut(target) else {
                return false;
            };
            if entity.dead {
                return false;
            }
            entity.health -= amount;
            if entity.health <= 0.0 {
                entity.dead = true;
                true
            } else {
                false
            }
        };
        if died {
            let die_name = self.entities.get(target).and_then(|e| e.die.clone());
            let callbacks = std::mem::take(&mut self.callbacks);
            let _ = callbacks.dispatch_die(self, target, die_name.as_deref(), amount);
            self.callbacks = callbacks;
        }
        died
    }

    /// `damage` (short form kept for existing callers): direct
    /// delivery with no knockback geometry.
    pub fn damage(
        &mut self,
        target: &ActorId,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        amount: f64,
        means_of_death: i32,
    ) -> bool {
        self.damage_full(
            target,
            inflictor,
            attacker,
            amount,
            0.0,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            means_of_death,
            0,
            None,
        )
    }

    /// `damage(target, inflictor, attacker, amount, knockback,
    /// direction, point, normal, meansOfDeath, flags, weapon)`:
    /// build provenance, run the source damage modifier, and submit
    /// to the combat authority (in-crate health leg as fallback).
    /// Returns true when the target died (TS returns the full
    /// `DamageOutcome`).
    #[allow(clippy::too_many_arguments)]
    pub fn damage_full(
        &mut self,
        target: &ActorId,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        amount: f64,
        knockback: f64,
        direction: [f64; 3],
        point: [f64; 3],
        normal: [f64; 3],
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) -> bool {
        let attack = self.attack_provenance(inflictor, attacker, means_of_death, flags, weapon);
        // Deathball rules (`Q2ProductMatch::damage`/`knockback`): the
        // amount and kick are transformed before submission; the
        // source damage modifier then applies to the transformed
        // amount (kick is never transformed by it).
        let adjusted_amount = self.deathball_damage(target, attacker, amount as i32) as f64;
        let adjusted_knockback =
            self.deathball_knockback(target, knockback as i32, means_of_death) as f64;
        let request = self.apply_source_damage_modifier(Q2DamageRequest {
            attack,
            target: target.clone(),
            amount: adjusted_amount,
            knockback: adjusted_knockback,
            direction,
            point,
            normal,
            delivery: "direct".to_string(),
        });
        self.apply_damage_request(&request)
    }

    /// `canDamage` (TS `canDamage`): body-table reads for target and
    /// inflictor, push-motion center destination, primary trace,
    /// target-hit check, then the four corner fallbacks for
    /// non-push targets.
    pub fn can_damage(&mut self, target: &ActorId, inflictor: &ActorId) -> bool {
        let Some(body) = self.body_state(target) else {
            return false;
        };
        let Some(source) = self.body_state(inflictor).map(|state| state.origin) else {
            return false;
        };
        let push = self
            .entities
            .get(target)
            .map(|entity| entity.motion == "push")
            .unwrap_or(false);
        let destination =
            can_damage_destination(body.origin, body.bounds_min, body.bounds_max, push);
        let (fraction, hit) = self.host.trace(&Q2TraceRequest {
            start: source,
            end: destination,
            bounds: None,
            ignore: Some(inflictor.clone()),
            mask: MASK_SOLID,
            exclude: Vec::new(),
        });
        if fraction >= 1.0 {
            return true;
        }
        if let Some((slot, generation)) = hit {
            if slot == target.slot() && generation == target.generation() {
                return true;
            }
        }
        if !can_damage_needs_corners(push) {
            return false;
        }
        for corner in CAN_DAMAGE_CORNERS {
            let end = [
                destination[0] + corner.0,
                destination[1] + corner.1,
                destination[2] + corner.2,
            ];
            let (fraction, _) = self.host.trace(&Q2TraceRequest {
                start: source,
                end,
                bounds: None,
                ignore: Some(inflictor.clone()),
                mask: MASK_SOLID,
                exclude: Vec::new(),
            });
            if fraction >= 1.0 {
                return true;
            }
        }
        false
    }

    /// `radiusDamage` (TS `radiusDamage`): iterate `host.nearby`
    /// (foreign actors included; unioned with the in-crate scan so
    /// hosts without a spatial index keep working), gate on the
    /// combat authority's `canTakeDamage` when it holds state and
    /// on `canDamage`, and submit truncated center-distance points
    /// as amount and knockback with `damageFlags | 1`, direction
    /// `body.origin - origin`, point at the inflictor origin.
    pub fn radius_damage(
        &mut self,
        inflictor: &ActorId,
        attacker: Option<ActorId>,
        damage: f64,
        ignore: Option<ActorId>,
        radius: f64,
        means_of_death: i32,
        flags: i32,
    ) {
        self.radius_damage_weapon(
            inflictor,
            attacker,
            damage,
            ignore,
            radius,
            means_of_death,
            flags,
            None,
        );
    }

    /// `radiusDamage` with the TS `weapon` argument.
    #[allow(clippy::too_many_arguments)]
    pub fn radius_damage_weapon(
        &mut self,
        inflictor: &ActorId,
        attacker: Option<ActorId>,
        damage: f64,
        ignore: Option<ActorId>,
        radius: f64,
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) {
        let Some(origin) = self.body_state(inflictor).map(|state| state.origin) else {
            return;
        };
        let mut targets: Vec<ActorId> = self.host.nearby(origin, radius);
        for id in self.entities.keys() {
            if targets.iter().any(|known| known.equals(id)) {
                continue;
            }
            let entity = &self.entities[id];
            let dx = entity.origin[0] - origin[0];
            let dy = entity.origin[1] - origin[1];
            let dz = entity.origin[2] - origin[2];
            if (dx * dx + dy * dy + dz * dz).sqrt() <= radius {
                targets.push(id.clone());
            }
        }
        targets.sort_by_key(|id| self.source_slot_of(id));
        for target in targets {
            if ignore
                .as_ref()
                .map(|id| id.equals(&target))
                .unwrap_or(false)
            {
                continue;
            }
            // TS skips targets the combat authority cannot damage;
            // `None` state keeps the in-crate health gate instead.
            if let Some(state) = self.host.combat_read(&target) {
                if !state.can_take_damage {
                    continue;
                }
            }
            let Some(body) = self.body_state(&target) else {
                continue;
            };
            let center = [
                body.origin[0] + (body.bounds_min[0] + body.bounds_max[0]) * 0.5,
                body.origin[1] + (body.bounds_min[1] + body.bounds_max[1]) * 0.5,
                body.origin[2] + (body.bounds_min[2] + body.bounds_max[2]) * 0.5,
            ];
            let distance = ((center[0] - origin[0]).powi(2)
                + (center[1] - origin[1]).powi(2)
                + (center[2] - origin[2]).powi(2))
            .sqrt();
            let is_self = attacker
                .as_ref()
                .map(|id| id.equals(&target))
                .unwrap_or(false);
            let points = radius_points(damage, distance, is_self);
            if !radius_eligible(points, self.can_damage(&target, inflictor)) {
                continue;
            }
            let truncated = (points as f64).trunc();
            // Deathball rules (`Q2ProductMatch::damage`/`knockback`):
            // both legs transform before submission.
            let adjusted_amount =
                self.deathball_damage(&target, attacker.as_ref(), truncated as i32) as f64;
            let adjusted_knockback =
                self.deathball_knockback(&target, truncated as i32, means_of_death) as f64;
            let attack = self.attack_provenance(
                inflictor,
                attacker.as_ref(),
                means_of_death,
                radius_flags(flags),
                weapon.clone(),
            );
            let request = self.apply_source_damage_modifier(Q2DamageRequest {
                attack,
                target: target.clone(),
                amount: adjusted_amount,
                knockback: adjusted_knockback,
                direction: [
                    body.origin[0] - origin[0],
                    body.origin[1] - origin[1],
                    body.origin[2] - origin[2],
                ],
                point: origin,
                normal: [0.0, 0.0, 0.0],
                delivery: "radius".to_string(),
            });
            self.apply_damage_request(&request);
        }
    }

    /// `useTargets`: delayed `DelayedUse` thought routing, message/sound
    /// emit, killtargets, then next-slot `target` traversal with
    /// `dispatch_use` (self-target diagnostic + areaportal skip).
    pub fn use_targets(
        &mut self,
        actor: &ActorId,
        activator: Option<ActorId>,
        ignore_delay: bool,
    ) -> Result<(), String> {
        // TS `useTargets(entity: AuthoredTarget, ...)` accepts a
        // foreign authored target as the subject too.
        let snapshot = self
            .entities
            .get(actor)
            .map(|e| {
                (
                    e.classname.clone(),
                    e.delay,
                    e.message.clone(),
                    e.target.clone(),
                    e.killtarget.clone(),
                    e.spawnflags,
                    crate::q2_entities::integer_field(&e.spawn, "sounds", 0),
                    e.noise.clone(),
                )
            })
            .or_else(|| {
                self.authored_targets.get(actor).map(|entry| {
                    (
                        entry.classname.clone(),
                        entry.delay,
                        entry.message.clone(),
                        entry.target.clone(),
                        entry.killtarget.clone(),
                        0,
                        0,
                        String::new(),
                    )
                })
            });
        let Some((classname, delay, message, target, killtarget, sounds, sounds_field, noise)) =
            snapshot
        else {
            return Ok(());
        };
        let _ = sounds_field;
        if use_targets_delayed(delay, ignore_delay) {
            let delayed = self.create(
                "DelayedUse",
                vec![
                    ("message".to_string(), message.clone()),
                    ("target".to_string(), target.clone()),
                    ("killtarget".to_string(), killtarget.clone()),
                ],
            );
            if let Some(entity) = self.entities.get_mut(&delayed) {
                entity.activator = activator.clone();
            }
            self.schedule(&delayed, delay, "Think_Delay");
            return Ok(());
        }
        if !message.is_empty() {
            if let Some(ref user) = activator {
                if !self.host.is_monster(user) {
                    // TS: centerprint always; the talk sound only
                    // when the activator has a shared body.
                    self.host
                        .emit_presentation(&Q2PresentationEvent::Centerprint {
                            actor: user.clone(),
                            text: message.clone(),
                        });
                    if let Some(origin) = self.body_state(user).map(|state| state.origin) {
                        let path = noise_index(&classname, sounds, Some(&noise));
                        self.host.emit_presentation(&Q2PresentationEvent::Sound {
                            actor: Some(user.clone()),
                            origin,
                            path: path.to_string(),
                            channel: 0,
                            volume: 1.0,
                            attenuation: 1.0,
                            reliable: false,
                            loop_kind: "once".to_string(),
                            local: false,
                        });
                    }
                }
            }
        }
        // Killtargets (TS `targetActors(killtarget)`): native
        // entities remove; foreign authored targets release through
        // the registry.
        let kills = self.target_actors(&killtarget);
        for victim in kills {
            if self.entities.contains_key(&victim) {
                self.remove(&victim);
            } else if let Some(foreign) = self.authored_targets.get(&victim).cloned() {
                if self.host.actor_live(&victim) {
                    self.host.release_actor(&foreign.actor);
                }
                self.authored_targets.remove(&victim);
            }
            if !self.actor_live(actor) {
                return Ok(());
            }
        }
        let mut after: i32 = -1;
        while let Some(next) = self.next_target_actor(&target, after) {
            after = self.source_slot_of(&next);
            if next.equals(actor) {
                self.host
                    .diagnostic(format!("Q2 {classname} targets itself"));
            } else {
                let target_class = self
                    .entities
                    .get(&next)
                    .map(|e| e.classname.clone())
                    .or_else(|| {
                        self.authored_targets
                            .get(&next)
                            .map(|entry| entry.classname.clone())
                    })
                    .unwrap_or_default();
                if !areaportal_skip(&target_class, &classname) {
                    if self.entities.contains_key(&next) {
                        self.dispatch_use(&next, Some(actor.clone()), activator.clone())?;
                    } else if let Some(foreign) = self.authored_targets.get(&next).cloned() {
                        // TS `host.callbacks.use` routes to the
                        // provider that bound the foreign actor.
                        self.host
                            .host_use(&foreign.actor, Some(actor), activator.as_ref());
                    }
                }
            }
            if !self.actor_live(actor) {
                break;
            }
        }
        Ok(())
    }

    /// Live authored targets by `targetname` (TS `targetActors`:
    /// native entities plus foreign authored targets, source order).
    pub fn target_actors(&self, name: &str) -> Vec<ActorId> {
        if name.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<ActorId> = Vec::new();
        for (id, entity) in &self.entities {
            if entity.targetname == name && self.host.actor_live(id) {
                found.push(id.clone());
            }
        }
        for (id, entry) in &self.authored_targets {
            if entry.targetname == name && self.host.actor_live(id) {
                found.push(id.clone());
            }
        }
        found.sort_by_key(|id| self.source_slot_of(id));
        found
    }

    /// The live target with the lowest source slot above `after`
    /// (TS `nextTargetActor`, non-sorting scan over native entities
    /// and foreign authored targets).
    pub fn next_target_actor(&self, name: &str, after: i32) -> Option<ActorId> {
        if name.is_empty() {
            return None;
        }
        let mut best: Option<(i32, ActorId)> = None;
        let consider = |id: &ActorId, targetname: &str, best: &mut Option<(i32, ActorId)>| {
            if targetname != name || !self.host.actor_live(id) {
                return;
            }
            let slot = self.source_slot_of(id);
            if slot > after
                && best
                    .as_ref()
                    .map(|(best_slot, _)| slot < *best_slot)
                    .unwrap_or(true)
            {
                *best = Some((slot, id.clone()));
            }
        };
        for (id, entity) in &self.entities {
            consider(id, &entity.targetname, &mut best);
        }
        for (id, entry) in &self.authored_targets {
            consider(id, &entry.targetname, &mut best);
        }
        best.map(|(_, id)| id)
    }

    /// `Think_Delay` (`delayedUse`): re-fire `useTargets` then remove.
    fn delayed_use(&mut self, actor: &ActorId) -> Result<Q2ThinkOutcome, String> {
        let activator = self.entities.get(actor).and_then(|e| e.activator.clone());
        self.use_targets(actor, activator, true)?;
        self.remove(actor);
        Ok(Q2ThinkOutcome::Removed)
    }

    /// `invoke` + registry-resolved think dispatch (TS `bindCallbacks`
    /// think wrapper: clears `nextThink`, scopes `currentActor`).
    pub fn dispatch_think(&mut self, actor: &ActorId) -> Result<bool, String> {
        let think = self.entities.get(actor).and_then(|e| e.think.clone());
        let Some(name) = think else {
            return Ok(false);
        };
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.next_think = None;
        }
        let previous = self.current_actor.clone();
        self.current_actor = Some(actor.clone());
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_think(self, actor, Some(&name));
        self.callbacks = callbacks;
        self.current_actor = previous;
        result?;
        Ok(true)
    }

    /// `runActor`: scope `currentActor` around a callback body
    /// (kept as the no-body form for existing callers).
    pub fn run_actor(&mut self, actor: &ActorId) -> Result<(), String> {
        self.run_actor_with(actor, |_| Ok(()))
    }

    /// `runActor(actor, callback)` / `invoke`: run `body` with
    /// `level.current_entity` (`currentActor`) scoped to `actor`,
    /// restoring the previous value afterwards.
    pub fn run_actor_with<F>(&mut self, actor: &ActorId, body: F) -> Result<(), String>
    where
        F: FnOnce(&mut Self) -> Result<(), String>,
    {
        let previous = self.current_actor.clone();
        self.current_actor = Some(actor.clone());
        let result = body(self);
        self.current_actor = previous;
        result
    }

    /// Dispatch one named think-family callback with invoke scoping
    /// (the `prethink`/`postthink` execution shape: `nextThink` is
    /// not cleared, unlike the scheduled think wrapper).
    pub fn dispatch_named_think(&mut self, actor: &ActorId, name: &str) -> Result<(), String> {
        let name = name.to_string();
        self.run_actor_with(actor, move |this| {
            let callbacks = std::mem::take(&mut this.callbacks);
            let result = callbacks.dispatch_think(this, actor, Some(&name));
            this.callbacks = callbacks;
            result.map(|_| ())
        })
    }

    /// `prePhysics`: invoke the entity's `prethink` when bound.
    pub fn pre_physics(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some(name) = self.entities.get(actor).and_then(|e| e.prethink.clone()) else {
            return Ok(());
        };
        self.dispatch_named_think(actor, &name)
    }

    /// `postPhysics`: invoke the entity's `postthink` when bound.
    pub fn post_physics(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some(name) = self.entities.get(actor).and_then(|e| e.postthink.clone()) else {
            return Ok(());
        };
        self.dispatch_named_think(actor, &name)
    }

    /// Registry-resolved use dispatch (TS `use?.(...)`).
    pub fn dispatch_use(
        &mut self,
        actor: &ActorId,
        other: Option<ActorId>,
        activator: Option<ActorId>,
    ) -> Result<(), String> {
        let name = self.entities.get(actor).and_then(|e| e.use_.clone());
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_use(
            self,
            actor,
            name.as_deref(),
            other.as_ref(),
            activator.as_ref(),
        );
        self.callbacks = callbacks;
        result
    }

    /// Registry-resolved touch dispatch (TS `touch?.(...)`).
    pub fn dispatch_touch(&mut self, actor: &ActorId, other: &ActorId) -> Result<(), String> {
        let name = self.touch(actor, other);
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_touch(self, actor, name.as_deref(), other);
        self.callbacks = callbacks;
        result
    }

    /// Registry-resolved pain dispatch (TS `pain?.(...)`).
    pub fn dispatch_pain(&mut self, actor: &ActorId, damage: f64) -> Result<(), String> {
        let name = self.entities.get(actor).and_then(|e| e.pain.clone());
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_pain(self, actor, name.as_deref(), damage);
        self.callbacks = callbacks;
        result
    }

    /// Registry-resolved die dispatch (TS `die?.(...)`).
    pub fn dispatch_die(&mut self, actor: &ActorId, damage: f64) -> Result<(), String> {
        let name = self.entities.get(actor).and_then(|e| e.die.clone());
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_die(self, actor, name.as_deref(), damage);
        self.callbacks = callbacks;
        result
    }

    /// Registry-resolved blocked dispatch (TS `blocked?.(...)`).
    pub fn dispatch_blocked(&mut self, actor: &ActorId, other: &ActorId) -> Result<(), String> {
        let name = self.entities.get(actor).and_then(|e| e.blocked.clone());
        let callbacks = std::mem::take(&mut self.callbacks);
        let result = callbacks.dispatch_blocked(self, actor, name.as_deref(), other);
        self.callbacks = callbacks;
        result
    }

    /// Fire due thinks up to `to`, in due/source-slot order, through
    /// `dispatch_think`; returns the number fired. Mirrors the scheduler
    /// leg of `Q1EntityServices::step_time` (the shared session clock
    /// replaces `self.time` here).
    pub fn step_time(&mut self, to: f64) -> Result<usize, String> {
        if self.current_actor.is_some() {
            return Err("Q2 source saves require a completed callback boundary".to_string());
        }
        let mut fired = 0usize;
        loop {
            let mut best: Option<(f64, i32, ActorId)> = None;
            for (id, entity) in &self.entities {
                let Some(due) = entity.next_think else {
                    continue;
                };
                if due > to {
                    continue;
                }
                let slot = self.source_slot_of(id);
                let better = match &best {
                    None => true,
                    Some((best_due, best_slot, _)) => {
                        due < *best_due || (due == *best_due && slot < *best_slot)
                    }
                };
                if better {
                    best = Some((due, slot, id.clone()));
                }
            }
            let Some((due, _, actor)) = best else {
                break;
            };
            self.host.set_now(due);
            self.dispatch_think(&actor)?;
            fired += 1;
            if fired > 1_000_000 {
                return Err("Q2 think step budget exceeded".to_string());
            }
        }
        self.host.set_now(to);
        // Composition frame poll (TS `finishFrame` ->
        // `source.product.checkRules()`): the goal-limit check runs
        // once per advance; `deathball_check_rules` is a pass-through
        // (`false`) when no ball is in the world.
        let _ = self.deathball_check_rules();
        Ok(fired)
    }

    /// Start a linear move (`Q2LinearMotion::moveTo`) ending in `done`.
    pub fn linear_move_to(
        &mut self,
        actor: &ActorId,
        destination: [f64; 3],
        done: &str,
    ) -> Result<(), String> {
        let _ = self
            .callbacks
            .register(CallbackFamily::Think, &[(done, done)]);
        let slot = actor.slot();
        let generation = actor.generation() as i32;
        let mut linear = std::mem::take(&mut self.linear);
        let result = linear.move_to(self, slot, generation, destination, done);
        self.linear = linear;
        result
    }

    /// Start an angular move (`Q2AngularMotion::moveTo`) ending in `done`.
    pub fn angular_move_to(
        &mut self,
        actor: &ActorId,
        destination: [f64; 3],
        done: &str,
    ) -> Result<(), String> {
        let _ = self
            .callbacks
            .register(CallbackFamily::Think, &[(done, done)]);
        let slot = actor.slot();
        let generation = actor.generation() as i32;
        let mut angular = std::mem::take(&mut self.angular);
        let result = angular.move_to(self, slot, generation, destination, done);
        self.angular = angular;
        result
    }

    /// Apply one `MoverAction` plan (move and/or schedule).
    pub fn apply_mover_action(
        &mut self,
        actor: &ActorId,
        action: MoverAction,
    ) -> Result<(), String> {
        match action {
            MoverAction::None => Ok(()),
            MoverAction::Schedule(delay, think) => {
                self.schedule(actor, delay, think);
                Ok(())
            }
            MoverAction::Move(_, origin) => {
                self.move_body(actor, Some(origin), None, true);
                Ok(())
            }
            MoverAction::MoveAndSchedule(_, origin, delay, think) => {
                self.move_body(actor, Some(origin), None, true);
                if delay > 0.0 {
                    self.schedule(actor, delay, think);
                } else {
                    // Immediate re-think: dispatch inline (TS schedules
                    // with zero delay on the same think).
                    self.schedule(actor, 0.0, think);
                    let due = self.host.now();
                    self.host.set_now(due);
                }
                Ok(())
            }
        }
    }

    /// Resolve + validate one checkpoint callback name; `None` saves as
    /// `None`, unregistered names fail closed like TS `name()` / `resolve()`.
    fn checkpoint_callback(
        &self,
        family: CallbackFamily,
        name: Option<&str>,
    ) -> Result<Option<String>, String> {
        match name {
            None => Ok(None),
            Some(value) => {
                self.callbacks.resolve(family, value)?;
                Ok(Some(value.to_string()))
            }
        }
    }

    /// `capture` (`Q2EntityServices::capture`): entity checkpoints with
    /// callback names from the live registry (unnamed handlers fail closed).
    pub fn capture(&self) -> Result<Q2FoundationCheckpoint, String> {
        if self.current_actor.is_some() {
            return Err("Q2 source saves require a completed callback boundary".to_string());
        }
        let mut order: Vec<ActorId> = self.entities.keys().cloned().collect();
        order.sort_by_key(|id| self.source_slot_of(id));
        let mut entities: Vec<Q2EntityCheckpoint> = Vec::new();
        for id in &order {
            let entity = &self.entities[id];
            let saved = SavedActor {
                slot: id.slot() as i32,
                generation: id.generation() as i32,
            };
            let values = Q2EntityValues {
                classname: entity.classname.clone(),
                target: entity.target.clone(),
                targetname: entity.targetname.clone(),
                killtarget: entity.killtarget.clone(),
                combat_target: entity.combat_target.clone(),
                death_target: entity.death_target.clone(),
                health_target: entity.health_target.clone(),
                item_target: entity.item_target.clone(),
                message: entity.message.clone(),
                model: entity.model.clone(),
                model2: entity.model2.clone(),
                model3: entity.model3.clone(),
                model4: entity.model4.clone(),
                spawnflags: entity.spawnflags,
                delay: entity.delay,
                wait: entity.wait,
                speed: entity.speed,
                accel: entity.accel,
                decel: entity.decel,
                damage: entity.damage as f64,
                damage_radius: entity.damage_radius,
                radius_damage: entity.radius_damage_amount,
                count: entity.count,
                max_health: entity.max_health,
                view_height: entity.view_height,
                frame: entity.frame,
                old_frame: entity.old_frame,
                scale: entity.scale,
                alpha: entity.alpha,
                skin: entity.skin,
                effects: entity.effects,
                render_flags: entity.render_flags,
                flags: entity.flags,
                server_flags: entity.server_flags,
                light_level: entity.light_level,
                power_cubes: entity.power_cubes,
                timestamp: entity.timestamp,
                noise: entity.noise.clone(),
                sound: entity.sound.clone(),
                volume: entity.volume,
                attenuation: entity.attenuation,
                random: entity.random,
                map: entity.map.clone(),
                style: entity.style,
                transition_started: entity.transition_started,
                item_dropped: entity.item_dropped,
                clip_mask: entity.clip_mask,
                projectile: entity.projectile,
                dodgeable: entity.dodgeable,
                laser_immune: entity.laser_immune,
                damageable_target: entity.damageable_target,
                visible: entity.visible,
                solid: entity.solid.clone(),
                motion: entity.motion.clone(),
                gravity: entity.gravity,
                gravity_vector: entity.gravity_vector,
                angular_velocity: entity.angular_velocity,
                movedir: entity.movedir,
                pos1: entity.plat_top,
                pos2: entity.plat_bottom,
                next_think: entity.next_think,
            };
            let link = |value: &Option<ActorId>| {
                value.clone().map(|id| SavedActor {
                    slot: id.slot() as i32,
                    generation: id.generation() as i32,
                })
            };
            let links = Q2EntityLinks {
                activator: link(&entity.activator),
                enemy: link(&entity.enemy),
                owner: link(&entity.owner),
                goal: link(&entity.goal),
                team_master: link(&entity.team_master),
                team_chain: link(&entity.team_chain),
                chain: link(&entity.chain),
                beam: link(&entity.beam),
                beam2: link(&entity.beam2),
                proboscus: link(&entity.proboscus),
            };
            let callbacks = Q2EntityCallbacks {
                think: self.checkpoint_callback(CallbackFamily::Think, entity.think.as_deref())?,
                prethink: self
                    .checkpoint_callback(CallbackFamily::Think, entity.prethink.as_deref())?,
                postthink: self
                    .checkpoint_callback(CallbackFamily::Think, entity.postthink.as_deref())?,
                use_: self.checkpoint_callback(CallbackFamily::Use, entity.use_.as_deref())?,
                touch: self.checkpoint_callback(CallbackFamily::Touch, entity.touch.as_deref())?,
                pain: self.checkpoint_callback(CallbackFamily::Pain, entity.pain.as_deref())?,
                die: self.checkpoint_callback(CallbackFamily::Die, entity.die.as_deref())?,
                blocked: self
                    .checkpoint_callback(CallbackFamily::Blocked, entity.blocked.as_deref())?,
            };
            let spawn = Q2EntitySpawn {
                classname: entity.spawn.classname.clone(),
                ordinal: entity.spawn.ordinal as i32,
                values: entity.spawn.values.clone(),
            };
            entities.push(capture_entity_checkpoint(
                saved,
                Some(entity.source_slot as i32),
                spawn,
                values,
                links,
                entity
                    .last_attack
                    .as_ref()
                    .map(crate::q2_checkpoint::save_attack),
                callbacks,
            ));
        }
        let mut freed: Vec<(i32, f64)> = self
            .freed_slots
            .iter()
            .map(|(slot, time)| (*slot, *time))
            .collect();
        // HashMap order is nondeterministic; sort for checkpoint stability.
        freed.sort_by_key(|(slot, _)| *slot);
        Ok(Q2FoundationCheckpoint {
            version: CHECKPOINT_VERSION,
            next_source_slot: self.next_source_slot,
            sequence: self.sequence as i64,
            freed_slots: freed,
            counters: vec![
                (
                    "totalSecrets".to_string(),
                    self.counters.total_secrets as i64,
                ),
                (
                    "foundSecrets".to_string(),
                    self.counters.found_secrets as i64,
                ),
                ("totalGoals".to_string(), self.counters.total_goals as i64),
                ("foundGoals".to_string(), self.counters.found_goals as i64),
                (
                    "totalMonsters".to_string(),
                    self.counters.total_monsters as i64,
                ),
                (
                    "killedMonsters".to_string(),
                    self.counters.killed_monsters as i64,
                ),
                ("serverFlags".to_string(), self.counters.server_flags as i64),
            ],
            entities,
        })
    }

    /// `restore` (`Q2EntityServices::restore`): rebuild entities directly
    /// (no spawn callbacks), re-resolve callbacks, then wire the linear,
    /// angular and mover motion checkpoints. Body origins re-derive from
    /// the saved spawn fields in-crate (session hosts restore the
    /// shared body table first, per TS); `lastAttack`, callback
    /// bindings and entity registration restore with each entity.
    pub fn restore(
        &mut self,
        checkpoint: &Q2FoundationCheckpoint,
        linear_cp: &Q2LinearMotionCheckpoint,
        angular_cp: &crate::q2_foundation::Q2AngularMotionCheckpoint,
        movers_cp: crate::q2_movers::MoverCheckpoint,
    ) -> Result<(), String> {
        if self.current_actor.is_some() {
            return Err("Q2 source restore requires a completed callback boundary".to_string());
        }
        self.entities.clear();
        self.source_slots.clear();
        self.freed_slots.clear();
        // TS `restore` also clears the unsupported/dodge sets.
        self.unsupported.clear();
        self.unsupported_actors.clear();
        self.dodge_candidates.clear();
        self.next_source_slot = checkpoint.next_source_slot;
        self.sequence = checkpoint.sequence as i32;
        for (key, value) in &checkpoint.counters {
            match key.as_str() {
                "totalSecrets" => self.counters.total_secrets = *value as i32,
                "foundSecrets" => self.counters.found_secrets = *value as i32,
                "totalGoals" => self.counters.total_goals = *value as i32,
                "foundGoals" => self.counters.found_goals = *value as i32,
                "totalMonsters" => self.counters.total_monsters = *value as i32,
                "killedMonsters" => self.counters.killed_monsters = *value as i32,
                "serverFlags" => self.counters.server_flags = *value as i32,
                _ => {}
            }
        }
        for (slot, time) in &checkpoint.freed_slots {
            self.freed_slots.insert(*slot, *time);
        }
        // Pass 1: resolve saved actors through the shared registry
        // (`restoreQ2Actor` / `referenceSaved`; the in-crate identity
        // owner mints the same slot/generation when the host holds
        // no registry), validating saved source slots against it.
        let mut ids: std::collections::HashMap<(i32, i32), ActorId> =
            std::collections::HashMap::new();
        for entry in &checkpoint.entities {
            if entry.actor.slot < 0 || entry.actor.generation < 0 {
                return Err(format!(
                    "Q2 checkpoint references missing actor {}:{}",
                    entry.actor.slot, entry.actor.generation
                ));
            }
            let id = self
                .host
                .reference_saved(entry.actor.slot, entry.actor.generation)
                .unwrap_or_else(|| {
                    self.identity
                        .actor(entry.actor.slot as u32, entry.actor.generation as u32)
                });
            if let Some(source_slot) = entry.source_slot {
                if let Some(registry_slot) = self.host.registry_source_slot(&id) {
                    if registry_slot != source_slot {
                        return Err(
                            "Q2 checkpoint source slot disagrees with the shared registry"
                                .to_string(),
                        );
                    }
                }
            }
            ids.insert((entry.actor.slot, entry.actor.generation), id);
        }
        // Link resolution (`reference` in TS `restore`): restored
        // set first, then the shared registry (`referenceSaved`).
        // Defined as a macro-free inline helper through a closure
        // created per entry below so host borrows stay short.
        // Pass 2: rebuild entities (no spawn callbacks run here).
        for entry in &checkpoint.entities {
            let id = ids[&(entry.actor.slot, entry.actor.generation)].clone();
            let source_slot = entry.source_slot.unwrap_or(entry.actor.slot);
            let owned = self
                .identity
                .owned_actor(id.clone(), self.options.provider.clone());
            let fields = Q2SpawnFields {
                ordinal: entry.spawn.ordinal as usize,
                classname: entry.spawn.classname.clone(),
                values: entry.spawn.values.clone(),
            };
            let mut entity = Q2Entity::blank(owned.clone(), source_slot as u32, fields);
            let v = &entry.values;
            entity.target = v.target.clone();
            entity.targetname = v.targetname.clone();
            entity.killtarget = v.killtarget.clone();
            entity.combat_target = v.combat_target.clone();
            entity.death_target = v.death_target.clone();
            entity.health_target = v.health_target.clone();
            entity.item_target = v.item_target.clone();
            entity.message = v.message.clone();
            entity.model = v.model.clone();
            entity.model2 = v.model2.clone();
            entity.model3 = v.model3.clone();
            entity.model4 = v.model4.clone();
            entity.spawnflags = v.spawnflags;
            entity.delay = v.delay;
            entity.wait = v.wait;
            entity.speed = v.speed;
            entity.accel = v.accel;
            entity.decel = v.decel;
            entity.damage = v.damage as i32;
            entity.damage_radius = v.damage_radius;
            entity.radius_damage_amount = v.radius_damage;
            entity.count = v.count;
            entity.max_health = v.max_health;
            entity.view_height = v.view_height;
            entity.frame = v.frame;
            entity.old_frame = v.old_frame;
            entity.scale = v.scale;
            entity.alpha = v.alpha;
            entity.skin = v.skin;
            entity.effects = v.effects;
            entity.render_flags = v.render_flags;
            entity.flags = v.flags;
            entity.server_flags = v.server_flags;
            entity.light_level = v.light_level;
            entity.power_cubes = v.power_cubes;
            entity.timestamp = v.timestamp;
            entity.noise = v.noise.clone();
            entity.sound = v.sound.clone();
            entity.map = v.map.clone();
            entity.volume = v.volume;
            entity.attenuation = v.attenuation;
            entity.random = v.random;
            entity.style = v.style;
            entity.transition_started = v.transition_started;
            entity.item_dropped = v.item_dropped;
            entity.clip_mask = v.clip_mask;
            entity.projectile = v.projectile;
            entity.dodgeable = v.dodgeable;
            entity.laser_immune = v.laser_immune;
            entity.damageable_target = v.damageable_target;
            entity.gravity = v.gravity;
            entity.gravity_vector = v.gravity_vector;
            entity.angular_velocity = v.angular_velocity;
            entity.movedir = v.movedir;
            entity.solid = v.solid.clone();
            entity.motion = v.motion.clone();
            entity.plat_top = v.pos1;
            entity.plat_bottom = v.pos2;
            entity.visible = v.visible;
            entity.next_think = v.next_think;
            // `lastAttack` restores through the registry reference
            // shape (saved ids are slot/generation pairs in-crate).
            entity.last_attack = entry.last_attack.as_ref().map(|saved| {
                crate::q2_checkpoint::restore_attack(saved, &|actor: &SavedActor| {
                    (actor.slot, actor.generation)
                })
            });
            // Monster identity re-derives from the saved classname (TS
            // restores the module-bound `monster_*` behavior for the
            // saved class); value fields above already carry health/move.
            if let Some(def) = self.monster_defs.get(&entry.spawn.classname).copied() {
                entity.monster_kind = Some(def.kind.to_string());
            }
            {
                let resolve_link = |saved: Option<SavedActor>| -> Result<Option<ActorId>, String> {
                    match saved {
                        None => Ok(None),
                        Some(link) => match ids
                            .get(&(link.slot, link.generation))
                            .cloned()
                            .or_else(|| self.host.reference_saved(link.slot, link.generation))
                        {
                            Some(id) => Ok(Some(id)),
                            None => Err(format!(
                                "Q2 checkpoint references missing actor {}:{}",
                                link.slot, link.generation
                            )),
                        },
                    }
                };
                entity.activator = resolve_link(entry.links.activator)?;
                entity.enemy = resolve_link(entry.links.enemy)?;
                entity.owner = resolve_link(entry.links.owner)?;
                entity.goal = resolve_link(entry.links.goal)?;
                entity.team_master = resolve_link(entry.links.team_master)?;
                entity.team_chain = resolve_link(entry.links.team_chain)?;
                entity.chain = resolve_link(entry.links.chain)?;
                entity.beam = resolve_link(entry.links.beam)?;
                entity.beam2 = resolve_link(entry.links.beam2)?;
                entity.proboscus = resolve_link(entry.links.proboscus)?;
            }
            // TS restores against the full module callback table; the
            // in-crate table is built from the entities themselves, so
            // carried names self-register here (handles are names, so the
            // inserts are idempotent and conflict-free).
            for (family, carried) in [
                (CallbackFamily::Think, entry.callbacks.think.as_deref()),
                (CallbackFamily::Think, entry.callbacks.prethink.as_deref()),
                (CallbackFamily::Think, entry.callbacks.postthink.as_deref()),
                (CallbackFamily::Use, entry.callbacks.use_.as_deref()),
                (CallbackFamily::Touch, entry.callbacks.touch.as_deref()),
                (CallbackFamily::Pain, entry.callbacks.pain.as_deref()),
                (CallbackFamily::Die, entry.callbacks.die.as_deref()),
                (CallbackFamily::Blocked, entry.callbacks.blocked.as_deref()),
            ] {
                if let Some(name) = carried {
                    let _ = self.callbacks.register(family, &[(name, name)]);
                }
            }
            entity.think =
                self.checkpoint_callback(CallbackFamily::Think, entry.callbacks.think.as_deref())?;
            entity.prethink = self
                .checkpoint_callback(CallbackFamily::Think, entry.callbacks.prethink.as_deref())?;
            entity.postthink = self
                .checkpoint_callback(CallbackFamily::Think, entry.callbacks.postthink.as_deref())?;
            entity.use_ =
                self.checkpoint_callback(CallbackFamily::Use, entry.callbacks.use_.as_deref())?;
            entity.touch =
                self.checkpoint_callback(CallbackFamily::Touch, entry.callbacks.touch.as_deref())?;
            entity.pain =
                self.checkpoint_callback(CallbackFamily::Pain, entry.callbacks.pain.as_deref())?;
            entity.die =
                self.checkpoint_callback(CallbackFamily::Die, entry.callbacks.die.as_deref())?;
            entity.blocked = self
                .checkpoint_callback(CallbackFamily::Blocked, entry.callbacks.blocked.as_deref())?;
            self.source_slots.insert(id.clone(), source_slot as u32);
            // TS `restore` re-adds dodgeable projectiles, re-binds
            // callbacks, and re-registers the entity with the host.
            if entity.projectile && entity.dodgeable {
                self.dodge_candidates.insert(id.clone());
            }
            self.entities.insert(id.clone(), entity);
            self.host.bind_callbacks(&owned);
            self.host.register_entity(&id);
        }
        // Motion wiring: actor + end-function resolution gates.
        let resolve_actor = |saved: &SavedActor| ids.contains_key(&(saved.slot, saved.generation));
        restore_linear_motion(linear_cp, &resolve_actor, &|done| {
            self.callbacks.resolve(CallbackFamily::Think, done).is_ok()
        })?;
        crate::q2_foundation::restore_angular_motion(angular_cp, &resolve_actor, &|done| {
            self.callbacks.resolve(CallbackFamily::Think, done).is_ok()
        })?;
        self.linear.restore(linear_cp)?;
        self.angular.restore(angular_cp)?;
        self.movers.restore(movers_cp)?;
        // Re-arm scheduled thinks on the shared clock.
        let ids_to_arm: Vec<ActorId> = self
            .entities
            .values()
            .filter(|e| e.next_think.is_some())
            .map(|e| e.actor.id().clone())
            .collect();
        for id in ids_to_arm {
            let due = self.entities[&id].next_think;
            let _ = due;
            let due = self.entities[&id].next_think;
            self.host.schedule(&id, due);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// CTF/LMCTF/deathball live dispatch (`multiplayer/ctf/index.ts` `Q2Ctf`,
// `multiplayer/lmctf/runtime.ts` `Q2Lmctf`, `missionpacks/modes/deathball.ts`
// `Q2DeathBall`): the `Q2CallbackWorld` arms below call the literal Live
// entry points over a per-call [`LiveMpHost`], so entity/body/combat/
// score writes land in the live tables. No `Q2Host`-seam duplicates
// remain for these names. Every dispatch runs through [`Self::mp_with_host`],
// which preloads the foundation-held `LiveMpHost` inventory/armor/traits
// store and harvests it back, so carried flags, runes and techs persist
// across touches/thinks instead of resetting per dispatch. Spawn and
// admission entry points (`spawn`/`postSpawn`/`afterSpawn`,
// `admitted`/`join`/`selectSpawn`, `clientBegin`) are wired as the
// public `ctf_*` / `lmctf_*` / `deathball_*` composition methods on the
// foundation, which populate the orchestrator rosters the flag touches
// read.
//
// REMAINDER (documented, not faked): the grapple/plasma names rely on
// the grapple layer (`Q2Ctf::die_dispatch` declines to execute; `Q2Lmctf`
// has no die method for `lmctf:hook_die`, which falls through to the
// generic die); `LiveMpHost` kick/end-level receipts stay host-bound
// (no setter seam, and `end_level` re-fires the level transition, so
// neither is replayed from the store).
// ---------------------------------------------------------------------------

/// Inventory capacity for harvested entries: matches
/// `LiveMpHost::mp_item_capacity` (CTF flag / LMCTF rune items hold one,
/// everything else 100) plus the LMCTF flag capacity, which the flags
/// layer provisions explicitly (`inventory.configure` with
/// `FLAG_CAPACITY`, so the table rule alone would understate it).
fn mp_item_capacity(item: &str) -> i32 {
    if item == "q2:flag" {
        return FLAG_CAPACITY;
    }
    if CTF_FLAGS.iter().any(|entry| entry.2 == item)
        || LMCTF_RUNES.iter().any(|entry| entry.3 == item)
    {
        1
    } else {
        100
    }
}

/// Seed one regular armor entry (`kind`, `points`) into a fresh
/// `LiveMpHost`. Jacket armor has a direct setter; any other kind has no
/// `Q2MpHost` setter, so the combat table is seeded first and
/// `set_armor_points` preserves the kind from `armor()`'s combat
/// fallback.
fn mp_preload_armor<H: Q2Host>(
    host: &mut LiveMpHost<'_, H>,
    actor: &ActorId,
    kind: &str,
    points: i32,
) {
    if kind == "q2" {
        host.set_armor_jacket(actor, points);
        return;
    }
    if let Some(owned) = host.game.entity(actor).map(|entity| entity.actor.clone()) {
        let health = host
            .game
            .entity(actor)
            .map(|entity| entity.health)
            .unwrap_or(0.0);
        let mut state = host
            .game
            .host()
            .combat_read(actor)
            .unwrap_or(Q2CombatState {
                health,
                armor_regular: "none".to_string(),
                armor_powered: "none".to_string(),
                mass: 0.0,
                can_take_damage: true,
                invulnerable: false,
                team: None,
            });
        state.armor_regular = kind.to_string();
        host.game.host_mut().combat_create(&owned, &state);
    }
    host.set_armor_points(actor, points);
}

/// Seed one powered armor kind into a fresh `LiveMpHost`. There is no
/// `Q2MpHost` power-armor setter (power cells only ever arrive through
/// the combat fallback at 0), so only the kind is seeded.
fn mp_preload_powered<H: Q2Host>(host: &mut LiveMpHost<'_, H>, actor: &ActorId, kind: &str) {
    if let Some(owned) = host.game.entity(actor).map(|entity| entity.actor.clone()) {
        let health = host
            .game
            .entity(actor)
            .map(|entity| entity.health)
            .unwrap_or(0.0);
        let mut state = host
            .game
            .host()
            .combat_read(actor)
            .unwrap_or(Q2CombatState {
                health,
                armor_regular: "none".to_string(),
                armor_powered: "none".to_string(),
                mass: 0.0,
                can_take_damage: true,
                invulnerable: false,
                team: None,
            });
        state.armor_powered = kind.to_string();
        host.game.host_mut().combat_create(&owned, &state);
    }
}

impl<H: Q2Host> Q2Foundation<H> {
    /// Inventory items harvested across Live dispatches: every
    /// `host.inventory_*` key the CTF/LMCTF/deathball orchestrators use
    /// (flag, tech, rune, grapple/hook and plasma-ammo items), so
    /// carried items survive the per-call host rebuild.
    const MP_INVENTORY_ITEMS: &[&str] = &[
        "q2:item_flag_team1",
        "q2:item_flag_team2",
        "q2:item_tech1",
        "q2:item_tech2",
        "q2:item_tech3",
        "q2:item_tech4",
        "q2:flag",
        "q2:damage_rune",
        "q2:haste_rune",
        "q2:resist_rune",
        "q2:regen_rune",
        "q2:vampire_rune",
        "q2:weapon_grapple",
        "q2:weapon_hook",
        "q2:ammo_cells",
    ];

    /// Run one Live dispatch over a [`LiveMpHost`] that is preloaded
    /// from, and harvested back into, the foundation-held
    /// inventory/armor/traits store. This is the sole construction point
    /// for Live hosts: `LiveMpHost::new` starts empty, so without this
    /// wrapper carried flags/runes/techs would reset every dispatch.
    fn mp_with_host<R>(&mut self, dispatch: impl FnOnce(&mut LiveMpHost<'_, H>) -> R) -> R {
        let saved_inventory = self.mp_inventory.clone();
        let saved_armor = self.mp_armor.clone();
        let saved_powered = self.mp_powered.clone();
        let saved_traits = self.mp_traits.clone();
        let saved_flags = self.mp_deathmatch_flags;
        let mut actors: HashSet<ActorId> = self.entity_actors().into_iter().collect();
        actors.extend(saved_inventory.keys().map(|(actor, _)| actor.clone()));
        actors.extend(saved_armor.keys().cloned());
        actors.extend(saved_powered.keys().cloned());
        actors.extend(saved_traits.keys().cloned());
        let (result, inventory, armor, powered, traits, flags) = {
            let mut host = LiveMpHost::new(self);
            for ((actor, item), (count, capacity)) in &saved_inventory {
                host.inventory_configure(actor, item, *count, *capacity);
            }
            for (actor, (kind, points)) in &saved_armor {
                mp_preload_armor(&mut host, actor, kind, *points);
            }
            for (actor, (kind, _cells)) in &saved_powered {
                mp_preload_powered(&mut host, actor, kind);
            }
            for (actor, (team, can_take, invulnerable)) in &saved_traits {
                host.set_combat_traits(actor, team.as_deref(), *can_take, *invulnerable);
            }
            if let Some(saved) = saved_flags {
                host.set_deathmatch_flags(saved);
            }
            let result = dispatch(&mut host);
            let mut inventory: HashMap<(ActorId, String), (i32, i32)> = HashMap::new();
            let mut armor: HashMap<ActorId, (String, i32)> = HashMap::new();
            let mut powered: HashMap<ActorId, (String, i32)> = HashMap::new();
            let mut traits: HashMap<ActorId, (Option<String>, bool, bool)> = HashMap::new();
            for actor in &actors {
                for item in Self::MP_INVENTORY_ITEMS {
                    let count = host.inventory_count(actor, item);
                    if count != 0 {
                        inventory.insert(
                            (actor.clone(), item.to_string()),
                            (count, mp_item_capacity(item)),
                        );
                    }
                }
                let (kind, points) = host.armor(actor);
                if kind != "none" || points != 0 {
                    armor.insert(actor.clone(), (kind, points));
                }
                if let Some((kind, cells)) = host.powered_armor(actor) {
                    powered.insert(actor.clone(), (kind, cells));
                }
                if saved_traits.contains_key(actor) || host.game.host().combat_read(actor).is_some()
                {
                    let can_take = host.can_take_damage(actor);
                    let state = host.game.host().combat_read(actor);
                    let team = state.as_ref().and_then(|entry| entry.team.clone());
                    let invulnerable = state.map(|entry| entry.invulnerable).unwrap_or(false);
                    traits.insert(actor.clone(), (team, can_take, invulnerable));
                }
            }
            let flags = host.deathmatch_flags();
            (result, inventory, armor, powered, traits, flags)
        };
        self.mp_inventory = inventory;
        self.mp_armor = armor;
        self.mp_powered = powered;
        self.mp_traits = traits;
        self.mp_deathmatch_flags = Some(flags);
        result
    }

    /// Persisted inventory count for one actor (`mp_with_host` store).
    pub fn mp_inventory_count(&self, actor: &ActorId, item: &str) -> i32 {
        self.mp_inventory
            .get(&(actor.clone(), item.to_string()))
            .map(|entry| entry.0)
            .unwrap_or(0)
    }

    /// Persisted regular armor `(kind, points)` for one actor.
    pub fn mp_armor(&self, actor: &ActorId) -> (String, i32) {
        self.mp_armor
            .get(actor)
            .cloned()
            .unwrap_or_else(|| ("none".to_string(), 0))
    }

    /// Persisted combat traits `(team, canTakeDamage, invulnerable)`
    /// for one actor.
    pub fn mp_traits(&self, actor: &ActorId) -> Option<(Option<String>, bool, bool)> {
        self.mp_traits.get(actor).cloned()
    }

    /// The live deathball (`Q2DeathBall::ballActor`): the `dm_dball_ball`
    /// entity in source-slot order. Spawn wiring sets TS `this.ball`;
    /// without it the live table is the only source.
    fn deathball_ball(&self) -> Option<ActorId> {
        self.entity_actors().into_iter().find(|id| {
            self.entities
                .get(id)
                .map(|entity| entity.classname == BALL_CLASSNAME)
                .unwrap_or(false)
        })
    }

    /// Live ball starts (`dm_dball_ball_start`) in source-slot order
    /// (TS `respawn` collects them from `game.entities.values()`).
    fn deathball_starts(&self) -> Vec<ActorId> {
        self.entity_actors()
            .into_iter()
            .filter(|id| {
                self.entities
                    .get(id)
                    .map(|entity| entity.classname == BALL_START_CLASSNAME)
                    .unwrap_or(false)
            })
            .collect()
    }

    /// Take the live deathball, pushing the foundation's live ball,
    /// starts and scores into it (the `restore` host pattern: the host
    /// resolves the live ball and passes it). `spawn`/`postSpawn`
    /// wiring is composition-owned, so the ball and start count come
    /// from the entity scan (`deathball_ball` / `deathball_starts`).
    fn deathball_live_take(&mut self) -> DeathballLive {
        let mut live = self
            .deathball_live
            .take()
            .expect("Q2 deathball live layer missing");
        let ball = self.deathball_ball();
        let starts = self.deathball_starts().len() as i32;
        live.restore(
            &DeathballCheckpoint {
                ball: ball.as_ref().map(|id| id.slot() as i32),
                starts,
                team1_score: self.deathball.team1_score,
                team2_score: self.deathball.team2_score,
            },
            ball,
        );
        live
    }

    /// Put the live deathball back, pulling its team scores into the
    /// `DeathballState` that `deathball_scores` reports.
    fn deathball_live_put(&mut self, live: DeathballLive) {
        let (team1_score, team2_score) = live.scores();
        self.deathball.team1_score = team1_score;
        self.deathball.team2_score = team2_score;
        self.deathball_live = Some(live);
    }

    /// Recorded attacker for `DBall_BallPain` (the `lastAttack` set by
    /// `apply_damage_request` before dispatch), resolved through the
    /// registry like checkpoint restore.
    fn deathball_last_attacker(&self, actor: &ActorId) -> Option<ActorId> {
        self.entities
            .get(actor)
            .and_then(|entity| entity.last_attack.as_ref())
            .and_then(|attack| attack.attacker)
            .map(|(slot, generation)| {
                self.host
                    .reference_saved(slot, generation)
                    .unwrap_or_else(|| self.identity.actor(slot as u32, generation as u32))
            })
    }

    /// `DBall_BallRespawn` through `DeathballLive::think_dispatch`.
    fn deathball_think_live(&mut self, name: &str, actor: &ActorId) {
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.think_dispatch(host, name, actor);
        });
        self.deathball_live_put(live);
    }

    /// Deathball touches through `DeathballLive::touch_dispatch`.
    fn deathball_touch_live(&mut self, name: &str, actor: &ActorId, other: &ActorId) {
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.touch_dispatch(host, name, actor, other);
        });
        self.deathball_live_put(live);
    }

    /// `DBall_BallPain` through `DeathballLive::pain_dispatch`; the
    /// attacker comes from the recorded `lastAttack`.
    fn deathball_pain_live(&mut self, name: &str, actor: &ActorId) {
        let attacker = self.deathball_last_attacker(actor);
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.pain_dispatch(host, name, actor, attacker.as_ref());
        });
        self.deathball_live_put(live);
    }

    /// `DBall_BallDie` through `DeathballLive::die_dispatch`.
    fn deathball_die_live(&mut self, name: &str, actor: &ActorId) {
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.die_dispatch(host, name, actor);
        });
        self.deathball_live_put(live);
    }

    /// CTF think through `Q2Ctf::think` over a `LiveMpHost`.
    fn ctf_think_live(&mut self, name: &str, actor: &ActorId) {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        self.mp_with_host(|host| {
            ctf.think(host, name, actor);
        });
        self.ctf_live = Some(ctf);
    }

    /// CTF touch through `Q2Ctf::touch` over a `LiveMpHost`.
    fn ctf_touch_live(&mut self, name: &str, actor: &ActorId, other: &ActorId) {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        self.mp_with_host(|host| {
            ctf.touch(host, name, actor, other);
        });
        self.ctf_live = Some(ctf);
    }

    /// CTF die through `Q2Ctf::die_dispatch` over a `LiveMpHost`
    /// (grapple-owned).
    fn ctf_die_live(&mut self, name: &str, actor: &ActorId) {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        self.mp_with_host(|host| {
            ctf.die_dispatch(host, name, actor);
        });
        self.ctf_live = Some(ctf);
    }

    /// LMCTF think through `Q2Lmctf::think` over a `LiveMpHost`.
    fn lmctf_think_live(&mut self, name: &str, actor: &ActorId) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.think(host, name, actor);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// LMCTF touch through `Q2Lmctf::touch` over a `LiveMpHost`.
    fn lmctf_touch_live(&mut self, name: &str, actor: &ActorId, other: &ActorId) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.touch(host, name, actor, other);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// LMCTF die through `Q2Lmctf::die_dispatch` over a `LiveMpHost` (`lmctf:hook_die`).
    fn lmctf_die_live(&mut self, name: &str, actor: &ActorId) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.die_dispatch(host, name, actor);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// `BecomeExplosion1` crusher rescue (`ctf/g_misc.c:309-330`): intercepts crushed
    /// CTF flags (`item_flag_team1`/`item_flag_team2`) and techs (`item_tech1..4`)
    /// before freeing. Returns `true` if rescued, `false` if normal explosion/free applies.
    pub fn become_explosion1_live(&mut self, actor: &ActorId) -> bool {
        let classname = self
            .entity(actor)
            .map(|e| e.classname.clone())
            .unwrap_or_default();
        match crate::q2_base_scenery::become_explosion1_rescue(&classname) {
            crate::q2_base_scenery::BecomeExplosion1Rescue::ResetFlag { team, message } => {
                self.mp_with_host(|host| {
                    crate::q2_ctf::Q2CtfFlags::reset_flag(host, team);
                    host.print(&message, None, "high");
                });
                true
            }
            crate::q2_base_scenery::BecomeExplosion1Rescue::RespawnTech => {
                self.mp_with_host(|host| {
                    crate::q2_ctf_techs::Q2CtfTechs::respawn(host, actor);
                });
                true
            }
            crate::q2_base_scenery::BecomeExplosion1Rescue::Explode => false,
        }
    }

    /// `Q2Ctf::spawn` composition point (`ctfSpawnRoute` spawn module):
    /// flag/tech/banner/teleporter setup for one actor.
    pub fn ctf_spawn(&mut self, actor: &ActorId) -> bool {
        let ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        let spawned = self.mp_with_host(|host| ctf.spawn(host, actor));
        self.ctf_live = Some(ctf);
        spawned
    }

    /// `Q2Ctf::after_spawn` composition point: match phase + tech wave.
    pub fn ctf_after_spawn(&mut self) {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        self.mp_with_host(|host| {
            ctf.after_spawn(host);
        });
        self.ctf_live = Some(ctf);
    }

    /// `Q2Ctf::admitted` composition point: fast-join or observer +
    /// join menu. Populates the CTF roster the flag touches read.
    pub fn ctf_admitted(&mut self, actor: &ActorId) {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        self.mp_with_host(|host| {
            ctf.admitted(host, actor);
        });
        self.ctf_live = Some(ctf);
    }

    /// `Q2Ctf::join` composition point: team assignment with the
    /// match-lock/force gates.
    pub fn ctf_join(&mut self, actor: &ActorId, team: i32, ghost: bool) -> bool {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        let joined = self.mp_with_host(|host| ctf.join(host, actor, team, ghost));
        self.ctf_live = Some(ctf);
        joined
    }

    /// `Q2Ctf::select_spawn` composition point: team spawns first,
    /// deathmatch fallback.
    pub fn ctf_select_spawn(&mut self, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        let mut ctf = self.ctf_live.take().expect("Q2 CTF live layer missing");
        let selected = self.mp_with_host(|host| ctf.select_spawn(host, actor));
        self.ctf_live = Some(ctf);
        selected
    }

    /// `Q2Lmctf::spawn` composition point: renormalization plus
    /// flag/rune routing for one actor.
    pub fn lmctf_spawn(&mut self, actor: &ActorId) -> bool {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        let spawned = self.mp_with_host(|host| lmctf.spawn(host, actor));
        self.lmctf_live = Some(lmctf);
        spawned
    }

    /// `Q2Lmctf::post_spawn` composition point: flags, runes and the
    /// travel countdown.
    pub fn lmctf_post_spawn(&mut self) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.post_spawn(host);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// `Q2Lmctf::admitted` composition point: travel restore, observer,
    /// or balanced join. Populates the LMCTF roster.
    pub fn lmctf_admitted(&mut self, actor: &ActorId) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.admitted(host, actor);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// `Q2Lmctf::join` composition point: team switch with the
    /// lock/flag gates and the death penalty.
    pub fn lmctf_join(&mut self, actor: &ActorId, team: i32) {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        self.mp_with_host(|host| {
            lmctf.join(host, actor, team);
        });
        self.lmctf_live = Some(lmctf);
    }

    /// `Q2Lmctf::select_spawn` composition point: team-first,
    /// deathmatch-vs-team, flag fallback.
    pub fn lmctf_select_spawn(&mut self, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        let mut lmctf = self.lmctf_live.take().expect("Q2 LMCTF live layer missing");
        let selected = self.mp_with_host(|host| lmctf.select_spawn(host, actor));
        self.lmctf_live = Some(lmctf);
        selected
    }

    /// `DeathballLive::spawn` composition point: classname gate,
    /// deathmatch gate, ball/goal/pad setup.
    pub fn deathball_spawn(&mut self, actor: &ActorId) -> bool {
        let mut live = self.deathball_live_take();
        let spawned = self.mp_with_host(|host| live.spawn(host, actor));
        self.deathball_live_put(live);
        spawned
    }

    /// `DeathballLive::post_spawn` composition point: ball-start tally
    /// and teleporter-destination solid clearing.
    pub fn deathball_post_spawn(&mut self) {
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.post_spawn(host);
        });
        self.deathball_live_put(live);
    }

    /// `DeathballLive::client_begin` composition point (the deathball
    /// admission entry): assign the minority team skin to the joiner.
    /// Populates the skin roster the goal awards read.
    pub fn deathball_client_begin(&mut self, actor: &ActorId) {
        let mut live = self.deathball_live_take();
        self.mp_with_host(|host| {
            live.client_begin(host, actor);
        });
        self.deathball_live_put(live);
    }

    /// `DeathballLive::select_spawn` composition point: farthest team
    /// start (z + 9), `None` defers to the host fallback.
    pub fn deathball_select_spawn(&mut self, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        let mut live = self.deathball_live_take();
        let selected = self.mp_with_host(|host| live.select_spawn(host, actor));
        self.deathball_live_put(live);
        selected
    }

    /// Whether deathball damage rules apply: a `dm_dball_ball` in
    /// the live table (the entity-scan analogue of TS
    /// `Q2ProductMatch::damage`, which no-ops unless the source is
    /// `Q2DeathBall`).
    fn deathball_live_in_world(&self) -> bool {
        self.entities
            .values()
            .any(|entity| entity.classname == BALL_CLASSNAME)
    }

    /// `DeathballLive::change_damage` composition point (TS
    /// `Q2ProductMatch::damage`): the ball takes 1, a non-ball
    /// attacker halves, the ball attacker deals full damage.
    /// Pass-through without a ball in the world.
    pub fn deathball_damage(
        &mut self,
        target: &ActorId,
        attacker: Option<&ActorId>,
        damage: i32,
    ) -> i32 {
        if !self.deathball_live_in_world() {
            return damage;
        }
        let live = self.deathball_live_take();
        let adjusted = live.change_damage(target, attacker, damage);
        self.deathball_live_put(live);
        adjusted
    }

    /// `DeathballLive::change_knockback` composition point (TS
    /// `Q2ProductMatch::knockback`): non-ball targets keep their
    /// knockback; ball targets use the means table, with the
    /// zero-knockback diagnostic emitted through the host.
    /// Pass-through without a ball in the world.
    pub fn deathball_knockback(&mut self, target: &ActorId, knockback: i32, means: i32) -> i32 {
        if !self.deathball_live_in_world() {
            return knockback;
        }
        let live = self.deathball_live_take();
        let adjusted =
            self.mp_with_host(|host| live.change_knockback(host, target, knockback, means));
        self.deathball_live_put(live);
        adjusted
    }

    /// `DeathballLive::check_rules` composition point (TS
    /// `Q2ProductMatch::checkRules`): at the goal limit, print the
    /// winner and end the level. `false` without a ball in the
    /// world.
    pub fn deathball_check_rules(&mut self) -> bool {
        if !self.deathball_live_in_world() {
            return false;
        }
        let mut live = self.deathball_live_take();
        let ended = self.mp_with_host(|host| live.check_rules(host));
        self.deathball_live_put(live);
        ended
    }
}

impl<H: Q2Host> Q2CallbackWorld for Q2Foundation<H> {
    fn q2_think(&mut self, name: &str, actor: &ActorId) -> Result<Q2ThinkOutcome, String> {
        match name {
            "monster_stand" | "soldier_stand" | "infantry_stand" => {
                if !self.advance_monster_frame(actor) {
                    return Err(format!("Q2 think {name} has no live entity"));
                }
                Ok(Q2ThinkOutcome::Complete)
            }
            "plat_go_down" | "plat_go_up" | "plat_hit_bottom" | "plat_hit_top" => {
                if !self.advance_plat(actor) {
                    return Err(format!("Q2 think {name} has no live entity"));
                }
                Ok(Q2ThinkOutcome::Complete)
            }
            "player_think" => {
                if !self.player_think(actor) {
                    return Err(format!("Q2 think {name} has no live entity"));
                }
                Ok(Q2ThinkOutcome::Complete)
            }
            "worldspawn" | "use_touch" => Ok(Q2ThinkOutcome::Complete),
            "G_FreeEdict" | "freeQ2Entity" => {
                self.remove(actor);
                Ok(Q2ThinkOutcome::Removed)
            }
            "Think_Delay" => self.delayed_use(actor),
            LINEAR_THINK_BEGIN => {
                let mut linear = std::mem::take(&mut self.linear);
                let result = linear.begin(self, actor.slot());
                self.linear = linear;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            LINEAR_THINK_FINAL => {
                let mut linear = std::mem::take(&mut self.linear);
                let result = linear.final_step(self, actor.slot());
                self.linear = linear;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            LINEAR_THINK_DONE => {
                let mut linear = std::mem::take(&mut self.linear);
                let result = linear.done_step(self, actor.slot());
                self.linear = linear;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            LINEAR_THINK_ACCELERATE => {
                let mut linear = std::mem::take(&mut self.linear);
                let result = linear.accelerate_step(self, actor.slot());
                self.linear = linear;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            LINEAR_THINK_CURVE => {
                let mut linear = std::mem::take(&mut self.linear);
                let result = linear.curve_step(self, actor.slot());
                self.linear = linear;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            ANGULAR_THINK_BEGIN => {
                let mut angular = std::mem::take(&mut self.angular);
                let result = angular.begin(self, actor.slot());
                self.angular = angular;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            ANGULAR_THINK_FINAL => {
                let mut angular = std::mem::take(&mut self.angular);
                let result = angular.final_step(self, actor.slot());
                self.angular = angular;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            ANGULAR_THINK_DONE => {
                let mut angular = std::mem::take(&mut self.angular);
                let result = angular.done_step(self, actor.slot());
                self.angular = angular;
                result?;
                Ok(Q2ThinkOutcome::Complete)
            }
            "door_hit_bottom" | "door_hit_top" | "door_go_down" => {
                let now = self.host.now();
                let (phase, after) = self.movers.door_think(actor.slot(), now, 0.0)?;
                if let Some(delay) = after {
                    self.schedule(actor, delay, Q2MoverModule::door_think_name(phase));
                }
                Ok(Q2ThinkOutcome::Complete)
            }
            "func_train_find" | "train_next" => {
                let action = self.train_find_action(actor)?;
                self.apply_mover_action(actor, action)?;
                Ok(Q2ThinkOutcome::Complete)
            }
            "train_wait" => {
                let wait = self.entities.get(actor).map(|e| e.wait).unwrap_or(0.0);
                let action = self
                    .movers
                    .train_wait(actor.slot(), wait, self.rerelease())?;
                self.apply_mover_action(actor, action)?;
                Ok(Q2ThinkOutcome::Complete)
            }
            "train_piece_wait" => {
                let action = self.movers.train_piece_wait(actor.slot())?;
                self.apply_mover_action(actor, action)?;
                Ok(Q2ThinkOutcome::Complete)
            }
            "bob_hit_top" | "bob_hit_bottom" | "bob_go_up" | "bob_go_down" => {
                let action = self.movers.bob_step(actor.slot())?;
                self.apply_mover_action(actor, action)?;
                Ok(Q2ThinkOutcome::Complete)
            }
            "q2_path_touch" => Ok(Q2ThinkOutcome::Complete),
            "DBall_BallRespawn" => {
                self.deathball_think_live(name, actor);
                Ok(Q2ThinkOutcome::Complete)
            }
            "CTFFlagThink"
            | "CTFFlagSetup"
            | "CTFDropFlagThink"
            | "TechThink"
            | "SpawnTechs"
            | "misc_ctf_banner_think" => {
                self.ctf_think_live(name, actor);
                Ok(Q2ThinkOutcome::Complete)
            }
            "lmctf:ctf_flagwave"
            | "lmctf:Drop_Flag_Think"
            | "lmctf:Rune_Think"
            | "lmctf:Drop_Rune_Think"
            | "lmctf:Grapple_Bolt_Think"
            | "lmctf:plasma_free" => {
                self.lmctf_think_live(name, actor);
                Ok(Q2ThinkOutcome::Complete)
            }
            _ => Err(format!("Q2 no live handler for think {name}")),
        }
    }

    fn q2_use(
        &mut self,
        name: &str,
        actor: &ActorId,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
    ) -> Result<(), String> {
        let _ = (other, activator);
        match name {
            "door_use" | "Door_Activate" => {
                self.movers.door_use(actor.slot())?;
                Ok(())
            }
            "train_use" => {
                let action = self.movers.train_use(actor.slot())?;
                self.apply_mover_action(actor, action)
            }
            "rotating_use" => {
                let action = self.movers.rotating_use(actor.slot())?;
                self.apply_mover_action(actor, action)
            }
            _ => Err(format!("Q2 no live handler for use {name}")),
        }
    }

    fn q2_touch(&mut self, name: &str, actor: &ActorId, other: &ActorId) -> Result<(), String> {
        match name {
            "q2_path_touch" => {
                let action = self.movers.path_touch(actor.slot())?;
                self.apply_mover_action(actor, action)
            }
            "rotating_touch" | "button_touch" | "door_touch" | "Touch_DoorTrigger"
            | "Touch_Plat_Center" => Ok(()),
            "DBall_BallTouch" | "DBall_GoalTouch" | "DBall_SpeedTouch" => {
                self.deathball_touch_live(name, actor, other);
                Ok(())
            }
            "CTFDropFlagTouch" | "CTF_FlagTouch" | "old_teleporter_touch" => {
                self.ctf_touch_live(name, actor, other);
                Ok(())
            }
            "lmctf:ctf_flagtouch"
            | "lmctf:Flag_DropTouch"
            | "lmctf:Rune_Touch"
            | "lmctf:Rune_DropTouch"
            | "lmctf:hook_touch"
            | "lmctf:plasma_reflect_touch"
            | "lmctf:plasma_spread_touch" => {
                self.lmctf_touch_live(name, actor, other);
                Ok(())
            }
            _ => Err(format!("Q2 no live handler for touch {name}")),
        }
    }

    fn q2_pain(&mut self, name: &str, actor: &ActorId, damage: f64) -> Result<(), String> {
        match name {
            "DBall_BallPain" => {
                self.deathball_pain_live(name, actor);
                Ok(())
            }
            _ => {
                let _ = self.pain(actor, damage);
                Ok(())
            }
        }
    }

    fn q2_die(&mut self, name: &str, actor: &ActorId, damage: f64) -> Result<(), String> {
        match name {
            "DBall_BallDie" => {
                self.deathball_die_live(name, actor);
                Ok(())
            }
            "grapple_die" => {
                self.ctf_die_live(name, actor);
                Ok(())
            }
            "lmctf:hook_die" => {
                self.lmctf_die_live(name, actor);
                Ok(())
            }
            _ => {
                let _ = self.die(actor, damage);
                Ok(())
            }
        }
    }

    fn q2_blocked(&mut self, name: &str, actor: &ActorId, other: &ActorId) -> Result<(), String> {
        let _ = (actor, other);
        match name {
            "door_blocked" | "smart_water_blocked" | "train_blocked" | "rotating_blocked" => Ok(()),
            _ => Err(format!("Q2 no live handler for blocked {name}")),
        }
    }
}

impl<H: Q2Host> Q2Foundation<H> {
    /// `func_train_find` / `train_next` target resolution + destination
    /// plan (`Q2MoverModule::trainFind`/`trainNext` legs): the train
    /// follows its authored `target` name to the first live corner.
    fn train_find_action(&mut self, actor: &ActorId) -> Result<MoverAction, String> {
        let (target_name, bounds_min, spawnflags) = match self.entities.get(actor) {
            Some(entity) => (entity.target.clone(), entity.bounds_min, entity.spawnflags),
            None => return Err(format!("Missing Q2 train state {}", actor.slot())),
        };
        let corner = self.targets(&target_name).first().cloned();
        let target = corner.map(|corner_id| {
            let (corner_actor, corner_origin, corner_wait) = self
                .entities
                .get(&corner_id)
                .map(|e| (corner_id.slot(), e.origin, e.wait))
                .unwrap_or((corner_id.slot(), [0.0, 0.0, 0.0], 0.0));
            (corner_actor, corner_origin, corner_wait)
        });
        let corner_origin = target
            .map(|(_, origin, _)| origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        self.movers.train_find(
            actor.slot(),
            target,
            corner_origin,
            bounds_min,
            self.rerelease(),
            spawnflags,
        )
    }
}

impl<H: Q2Host> LinearMotionWorld for Q2Foundation<H> {
    fn lm_origin(&self, slot: u32) -> Option<[f64; 3]> {
        self.entity_by_slot(slot)
            .and_then(|id| self.entities.get(&id).map(|e| e.origin))
    }

    fn lm_set_velocity(&mut self, slot: u32, velocity: [f64; 3]) {
        if let Some(actor) = self.entity_by_slot(slot) {
            let kind = self
                .entities
                .get(&actor)
                .map(|e| e.motion.clone())
                .unwrap_or_else(|| "stationary".to_string());
            // Body-table write + full motion record (TS `move` +
            // `setMotion` legs of the linear stepper).
            self.move_body(&actor, None, Some(velocity), false);
            self.motion(&actor, &kind);
        }
    }

    fn lm_rerelease(&self) -> bool {
        self.rerelease()
    }

    fn lm_frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }

    fn lm_entity_rates(&self, slot: u32) -> Option<(f64, f64, f64)> {
        self.entity_by_slot(slot)
            .and_then(|id| self.entities.get(&id).map(|e| (e.speed, e.accel, e.decel)))
    }

    fn lm_is_anchor(&self, slot: u32) -> bool {
        let Some(actor) = self.entity_by_slot(slot) else {
            return false;
        };
        let anchor = self
            .entities
            .get(&actor)
            .and_then(|e| e.team_master.clone())
            .unwrap_or_else(|| actor.clone());
        self.current_actor
            .as_ref()
            .map(|cur| cur.equals(&anchor))
            .unwrap_or(false)
    }

    fn lm_schedule(&mut self, slot: u32, delay: f64, think: &str) {
        if let Some(actor) = self.entity_by_slot(slot) {
            self.schedule(&actor, delay, think);
        }
    }

    fn lm_run_done(&mut self, slot: u32, done: &str) -> Result<(), String> {
        let Some(actor) = self.entity_by_slot(slot) else {
            return Err("Q2 mover callback has no active move".to_string());
        };
        let _ = self.q2_think(done, &actor)?;
        Ok(())
    }
}

impl<H: Q2Host> AngularMotionWorld for Q2Foundation<H> {
    fn am_angles(&self, slot: u32) -> Option<[f64; 3]> {
        self.entity_by_slot(slot)
            .and_then(|id| self.entities.get(&id).map(|e| e.angles))
    }

    fn am_set_angular_velocity(&mut self, slot: u32, velocity: [f64; 3]) {
        if let Some(actor) = self.entity_by_slot(slot) {
            let kind = self
                .entities
                .get(&actor)
                .map(|e| e.motion.clone())
                .unwrap_or_else(|| "stationary".to_string());
            if let Some(entity) = self.entities.get_mut(&actor) {
                entity.angular_velocity = velocity;
            }
            // Full motion record carries the angular velocity.
            self.motion(&actor, &kind);
        }
    }

    fn am_rerelease(&self) -> bool {
        self.rerelease()
    }

    fn am_frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }

    fn am_entity_rates(&self, slot: u32) -> Option<(f64, f64)> {
        self.entity_by_slot(slot)
            .and_then(|id| self.entities.get(&id).map(|e| (e.speed, e.accel)))
    }

    fn am_is_anchor(&self, slot: u32) -> bool {
        let Some(actor) = self.entity_by_slot(slot) else {
            return false;
        };
        let anchor = self
            .entities
            .get(&actor)
            .and_then(|e| e.team_master.clone())
            .unwrap_or_else(|| actor.clone());
        self.current_actor
            .as_ref()
            .map(|cur| cur.equals(&anchor))
            .unwrap_or(false)
    }

    fn am_schedule(&mut self, slot: u32, delay: f64, think: &str) {
        if let Some(actor) = self.entity_by_slot(slot) {
            self.schedule(&actor, delay, think);
        }
    }

    fn am_run_done(&mut self, slot: u32, done: &str) -> Result<(), String> {
        let Some(actor) = self.entity_by_slot(slot) else {
            return Err("Q2 angular callback has no active move".to_string());
        };
        let _ = self.q2_think(done, &actor)?;
        Ok(())
    }
}
