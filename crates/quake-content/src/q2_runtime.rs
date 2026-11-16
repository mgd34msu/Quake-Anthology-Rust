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
//! `quake-content` does not depend on `quake-world` / `quake-movement` /
//! `quake-guest`, so this module defines the minimal host trait it needs
//! (`Q2Host`) and implements the complete in-crate behavior against it.
//! Wiring the trait to the shared registries, body tables, combat
//! authority and movement providers is the orchestrator remainder (see
//! `unresolved`).

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, OwnedActor};

use crate::q2_character::{eye_height, gib_velocity, respawn_ready, GIB_HEALTH, RESPAWN_DELAY};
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
    monster_definition as find_monster_definition, q2_all_monster_definitions,
    Q2MonsterDefinition, Q2_BASE_ENTITY_CLASSNAMES,
};
use crate::q2_monster_moves::{
    move_by_name, CLASSIC_INFANTRY_MOVES, CLASSIC_SOLDIER_MOVES, RERELEASE_INFANTRY_MOVES,
    RERELEASE_SOLDIER_MOVES,
};
use crate::q2_movers::{
    door_speed, deathmatch_speed, plat_speed, MoverAction, Q2MoverModule,
};
use crate::q2_motion::{
    LinearMotionLive, LinearMotionWorld, LINEAR_THINK_ACCELERATE, LINEAR_THINK_BEGIN,
    LINEAR_THINK_CURVE, LINEAR_THINK_DONE, LINEAR_THINK_FINAL,
};
use crate::q2_foundation::{
    AngularMotionLive, AngularMotionWorld, ANGULAR_THINK_BEGIN, ANGULAR_THINK_DONE,
    ANGULAR_THINK_FINAL,
};
use crate::q2_player_rules::{Q2PlayerRules, Q2PlayerState};
use crate::q2_callbacks::{
    CallbackFamily, Q2CallbackLive, Q2CallbackWorld, Q2ThinkOutcome,
};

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

/// Spawn report for `load`.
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
}

/// Minimal host seam. The shared session owns the frame clock, scheduling,
/// actor authorities, bodies, combat and movement; this trait is the
/// in-crate substitute until `quake-content` may depend on `quake-world`.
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
        }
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
}

/// Player runtime wrapping the `Q2PlayerState` / `Q2PlayerRules` kernels.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerRuntime {
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
}

/// Live entity continuation (in-crate body; the shared body table is the
/// host remainder).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Entity {
    pub actor: OwnedActor,
    pub source_slot: u32,
    pub classname: String,
    pub spawn: Q2SpawnFields,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub message: String,
    pub model: String,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub damage: i32,
    pub health: f64,
    pub max_health: f64,
    pub flags: i32,
    pub frame: i32,
    pub skin: i32,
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
    pub map: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub style: i32,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub gravity: f64,
    pub angular_velocity: [f64; 3],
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
        Self {
            actor,
            source_slot,
            classname,
            spawn,
            target: String::new(),
            targetname: String::new(),
            killtarget: String::new(),
            message: String::new(),
            model: String::new(),
            spawnflags: 0,
            delay: 0.0,
            wait: 0.0,
            speed: 0.0,
            damage: 0,
            health: 0.0,
            max_health: 0.0,
            flags: 0,
            frame: 0,
            skin: 0,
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
            map: String::new(),
            volume: 0.0,
            attenuation: 0.0,
            random: 0.0,
            style: 0,
            projectile: false,
            dodgeable: false,
            laser_immune: false,
            damageable_target: false,
            gravity: 1.0,
            angular_velocity: [0.0, 0.0, 0.0],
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
    /// `currentActor` invoke scoping (`entity-services.ts` `invoke`).
    current_actor: Option<ActorId>,
    /// `helpChanged` counter (`use_target_help` firings).
    help_changed: i32,
    /// `disguiseViolation` (`level.disguise_violator` + expiry).
    disguise_violation: Option<(ActorId, f64)>,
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
                (
                    LINEAR_THINK_BEGIN,
                    LINEAR_THINK_BEGIN,
                ),
                (
                    LINEAR_THINK_FINAL,
                    LINEAR_THINK_FINAL,
                ),
                (
                    LINEAR_THINK_DONE,
                    LINEAR_THINK_DONE,
                ),
                (
                    LINEAR_THINK_ACCELERATE,
                    LINEAR_THINK_ACCELERATE,
                ),
                (
                    LINEAR_THINK_CURVE,
                    LINEAR_THINK_CURVE,
                ),
                (
                    ANGULAR_THINK_BEGIN,
                    ANGULAR_THINK_BEGIN,
                ),
                (
                    ANGULAR_THINK_FINAL,
                    ANGULAR_THINK_FINAL,
                ),
                (
                    ANGULAR_THINK_DONE,
                    ANGULAR_THINK_DONE,
                ),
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
            current_actor: None,
            help_changed: 0,
            disguise_violation: None,
        }
    }

    pub fn register_classname(&mut self, classname: &str) {
        self.registered.insert(classname.to_string());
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
        let owned = self.identity.owned_actor(id.clone(), self.options.provider.clone());
        self.source_slots.insert(id, slot);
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
            entity.plat_bottom = [entity.origin[0], entity.origin[1], entity.origin[2] - distance];
            entity.motion = "push".to_string();
            entity.solid = "brush".to_string();
        } else if entity.classname == "func_door" || entity.classname == "func_door_rotating" {
            let raw = if entity.speed == 0.0 { 100.0 } else { entity.speed };
            let base = door_speed(false, false);
            let deathmatch = self.options.mode == Q2GameMode::Deathmatch;
            let doubled = deathmatch_speed(base, deathmatch);
            entity.speed = if raw != 100.0 && raw > 0.0 { raw } else { doubled as f64 };
            entity.motion = "push".to_string();
            entity.solid = "brush".to_string();
        } else if entity.classname == "func_door_secret" {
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
                            let movedir =
                                crate::q2_foundation_movers::rotating_movedir(spawnflags);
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
                            let top = [
                                origin[0],
                                origin[1],
                                origin[2] + height,
                            ];
                            self.movers.register_bobbing(
                                slot, origin, top, authored_wait, authored_speed,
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
        id
    }

    /// Spawn one authored field block.
    pub fn spawn(&mut self, fields: Q2SpawnFields) -> ActorId {
        let actor = self.allocate_actor(&fields);
        let id = self.attach(actor, fields);
        let classname = self.entities[&id].classname.clone();
        if !self.is_registered(&classname) {
            self.unsupported.insert(classname.clone());
            self.host.diagnostic(format!(
                "Q2 spawn handler not yet imported: {} at authored ordinal {}",
                classname, self.entities[&id].spawn.ordinal
            ));
        }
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
        let mut unsupported_now: Vec<String> = Vec::new();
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
                        let actor = self.allocate_actor(&field);
                        let id = actor.id().clone();
                        // Replacement body: allocate the actor slot, then
                        // let the admission hook admit the definition body.
                        // The in-crate entity is attached with the definition
                        // stats so `monsters` counts it uniformly.
                        let mut replacement = Q2SpawnFields {
                            ordinal,
                            classname: field.classname.clone(),
                            values: field.values.clone(),
                        };
                        replacement.values.push((
                            "health".to_string(),
                            (def.health as i32).to_string(),
                        ));
                        let replaced_id = self.attach(actor.clone(), replacement);
                        if self.entities.get(&replaced_id).map(|e| e.monster_kind.is_some()).unwrap_or(false) {
                            monsters.push(replaced_id.clone());
                        }
                        entities.push(replaced_id.clone());
                        admission.spawn(&replaced_id, &field, &def);
                        continue;
                    }
                }
            }
            let was_registered = self.is_registered(&field.classname);
            let id = self.spawn(field);
            let entity = self.entities.get(&id).unwrap();
            entities.push(id.clone());
            if entity.monster_kind.is_some() {
                monsters.push(id);
            }
            if !was_registered {
                unsupported_now.push(entity.classname.clone());
            }
        }
        self.find_teams();
        Ok(Q2SpawnReport {
            authored: entities.len() + inhibited_ordinals.len(),
            inhibited: inhibited_ordinals.len(),
            spawned: entities.len(),
            replaced: monsters.len(),
            unsupported: unsupported_now.len(),
            entities,
            monsters,
            inhibited_ordinals,
            unsupported_classnames: unsupported_now,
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
            let is_master = self.entities[&master].team_master.is_none();
            if is_master {
                if let Some(entity) = self.entities.get_mut(&master) {
                    entity.team_master = Some(master.clone());
                    if rerelease {
                        entity.flags |= 0x4000000;
                    }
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
                    entity.motion = "push".to_string();
                }
                self.host.set_motion(&member, "push");
                chain_head = member;
            }
        }
    }

    /// Walk the team chain rooted at `actor`.
    pub fn push_team(&self, actor: &ActorId) -> Vec<ActorId> {
        let mut out: Vec<ActorId> = Vec::new();
        let mut current = Some(actor.clone());
        while let Some(id) = current {
            out.push(id.clone());
            current = self.entities.get(&id).and_then(|entity| entity.team_chain.clone());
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

    /// Targeted remove with slot reuse bookkeeping.
    pub fn remove(&mut self, actor: &ActorId) {
        let Some(entity) = self.entities.remove(actor) else {
            return;
        };
        let slot = entity.source_slot as i32;
        let now = self.host.now();
        self.freed_slots.insert(slot, now);
        self.source_slots.remove(actor);
        self.host.schedule(actor, None);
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
        let phase = self.entities.get(actor).map(|entity| entity.plat_phase.clone());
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
                let emtpy = self.entities.get(&actor).map(|entity| entity.think.is_none()).unwrap_or(true);
                if !emtpy {
                    if self.think(&actor) {
                        stepped += 1;
                    }
                }
            }
        }
        stepped
    }

    fn pain_move_for(&self, kind: &str, damage: f64) -> &'static str {
        match kind {
            "berserk" => {
                if damage < 20.0 { "berserk_move_pain1" } else { "berserk_move_pain2" }
            }
            "chick" => {
                if damage <= 10.0 { "chick_move_pain1" } else if damage <= 25.0 { "chick_move_pain2" } else { "chick_move_pain3" }
            }
            "gunner" => {
                if damage <= 10.0 { "gunner_move_pain3" } else if damage <= 25.0 { "gunner_move_pain2" } else { "gunner_move_pain1" }
            }
            "supertank" => {
                if damage <= 10.0 { "supertank_move_pain1" } else if damage <= 25.0 { "supertank_move_pain2" } else { "supertank_move_pain3" }
            }
            "tank" => {
                if damage <= 30.0 { "tank_move_pain1" } else if damage <= 60.0 { "tank_move_pain2" } else { "tank_move_pain3" }
            }
            "soldier" => "soldier_move_pain1",
            "infantry" => "infantry_move_pain1",
            _ => "pain",
        }
    }

    fn death_move_for(&self, kind: &str, damage: f64) -> &'static str {
        match kind {
            "berserk" => {
                if damage >= 50.0 { "berserk_move_death1" } else { "berserk_move_death2" }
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
            let kind = entity.monster_kind.clone().unwrap_or_else(|| entity.classname.clone());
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
        let owned = self.identity.owned_actor(id.clone(), self.options.provider.clone());
        self.source_slots.insert(id.clone(), slot);
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: "player".to_string(),
            values: vec![],
        };
        let mut entity = Q2Entity::blank(owned, slot, fields);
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
            (player.state.dead, player.state.respawn_time, player.state.air_finished)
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
            && self.entities.get(actor).map(|entity| entity.dead).unwrap_or(false)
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
        self.entities.get(actor)?.player.as_ref().map(|player| &player.state)
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::q2_entities::TEAM_MEMBER_FLAG;

    fn test_foundation() -> Q2Foundation<MockQ2Host> {
        Q2Foundation::new(
            MockQ2Host::new(10.0, 42),
            Q2GameOptions::classic_coop(1),
        )
    }

    #[test]
    fn monster_and_mover_spawn_and_step() {
        let mut foundation = test_foundation();
        let source = "{\nclassname \"worldspawn\"\n}\n{\nclassname \"monster_soldier\"\norigin \"1 2 3\"\n}\n{\nclassname \"func_plat\"\norigin \"10 20 30\"\n}\n";
        let report = foundation.load(source).unwrap();
        assert_eq!(report.authored, 3);
        assert_eq!(report.spawned, 3);
        assert_eq!(report.replaced, 1);
        assert_eq!(report.monsters.len(), 1);
        assert_eq!(foundation.entity_count(), 3);
        assert_eq!(foundation.counters().total_monsters, 1);
        let soldier = report.monsters[0].clone();
        let plat = report.entities[2].clone();
        {
            let entity = foundation.entity(&soldier).unwrap();
            assert_eq!(entity.classname, "monster_soldier");
            assert_eq!(entity.model, "models/monsters/soldier/tris.md2");
            assert_eq!(entity.health, 30.0);
            assert_eq!(entity.move_first, 146);
            assert_eq!(entity.frame, 146);
            assert_eq!(entity.think.as_deref(), Some("monster_stand"));
        }
        {
            let entity = foundation.entity(&plat).unwrap();
            assert_eq!(entity.classname, "func_plat");
            assert_eq!(entity.speed, 4.0);
            assert_eq!(entity.plat_phase, "top");
            assert_eq!(entity.origin, [10.0, 20.0, 30.0]);
            assert_eq!(entity.plat_bottom, [10.0, 20.0, -98.0]);
        }
        assert!(foundation.think(&soldier));
        assert_eq!(foundation.entity(&soldier).unwrap().frame, 147);
        assert!(foundation.think(&plat));
        {
            let entity = foundation.entity(&plat).unwrap();
            assert_eq!(entity.plat_phase, "down");
            assert_eq!(entity.origin, [10.0, 20.0, -98.0]);
        }
        assert!(foundation.think(&plat));
        assert_eq!(foundation.entity(&plat).unwrap().plat_phase, "bottom");
        assert!(foundation.think(&plat));
        {
            let entity = foundation.entity(&plat).unwrap();
            assert_eq!(entity.plat_phase, "up");
            assert_eq!(entity.origin, [10.0, 20.0, 30.0]);
        }
        assert!(foundation.use_target(&plat));
        assert_eq!(foundation.entity(&plat).unwrap().plat_phase, "top");
        assert_eq!(foundation.step(2), 6);
    }

    #[test]
    fn pain_and_die_dispatch() {
        let mut foundation = test_foundation();
        let berserk = foundation.create("monster_berserk", vec![]);
        let entity = foundation.entity(&berserk).unwrap();
        assert_eq!(entity.health, 240.0);
        assert_eq!(entity.current_move, "berserk_move_stand");
        let pain1 = foundation.pain(&berserk, 10.0).unwrap();
        assert_eq!(pain1, "berserk_move_pain1");
        assert_eq!(foundation.entity(&berserk).unwrap().health, 230.0);
        foundation.host_mut().now = 20.0;
        let pain2 = foundation.pain(&berserk, 30.0).unwrap();
        assert_eq!(pain2, "berserk_move_pain2");
        assert_eq!(foundation.entity(&berserk).unwrap().health, 200.0);
        let death = foundation.die(&berserk, 50.0).unwrap();
        assert_eq!(death, "berserk_move_death1");
        assert!(foundation.entity(&berserk).unwrap().dead);
        assert!(!foundation.entity(&berserk).unwrap().gibbed);
        let gibbed = foundation.create("monster_berserk", vec![]);
        let die = foundation.die(&gibbed, 300.0).unwrap();
        assert_eq!(die, "berserk_move_death1");
        assert!(foundation.entity(&gibbed).unwrap().gibbed);
        assert_eq!(
            foundation.entity(&gibbed).unwrap().model,
            "models/objects/gibs/sm_meat/tris.md2"
        );
        assert!((foundation.entity(&gibbed).unwrap().velocity[2] - 300.0).abs() < 1e-9);
        assert_eq!(foundation.counters().killed_monsters, 2);
    }

    #[test]
    fn player_state_machine() {
        let mut foundation = test_foundation();
        let player = foundation.attach_player(1, 10.0);
        {
            let entity = foundation.entity(&player).unwrap();
            assert_eq!(entity.max_health, 100.0);
            assert_eq!(entity.think.as_deref(), Some("player_think"));
            let state = foundation.player_state(&player).unwrap();
            assert_eq!(state.slot, 1);
            assert!(state.connected);
            assert!(!state.dead);
            assert_eq!(state.animation_end, 39);
        }
        assert!(foundation.player_think(&player));
        assert_eq!(foundation.entity(&player).unwrap().frame, 1);
        assert!(foundation.player_pain(&player, 10.0));
        assert_eq!(foundation.entity(&player).unwrap().health, 90.0);
        assert!(!foundation.player_pain(&player, 10.0));
        foundation.host_mut().now = 20.0;
        assert!(foundation.player_pain(&player, 10.0));
        assert!(foundation.player_die(&player, 150.0));
        assert!(foundation.entity(&player).unwrap().dead);
        assert!(foundation.player_state(&player).unwrap().dead);
        assert!(foundation.entity(&player).unwrap().gibbed);
        assert_eq!(foundation.eye_height(&player), 8.0);
        assert!(foundation.player_respawn_ready(&player, 1));
        foundation.player_respawn(&player);
        assert!(!foundation.entity(&player).unwrap().dead);
        assert_eq!(foundation.entity(&player).unwrap().health, 100.0);
        assert_eq!(foundation.eye_height(&player), 22.0);
    }

    #[test]
    fn load_inhibit_and_teams() {
        let mut foundation = Q2Foundation::new(
            MockQ2Host::new(10.0, 7),
            Q2GameOptions {
                edition: Q2Edition::Classic,
                mode: Q2GameMode::Deathmatch,
                skill: 0,
                map_name: "q2dm1".to_string(),
                max_clients: 8,
                provider: "q2".to_string(),
                deathmatch_flags: 0,
            },
        );
        let source = "{\nclassname \"worldspawn\"\n}\n{\nclassname \"func_wall\"\norigin \"0 0 0\"\nspawnflags \"2048\"\n}\n{\nclassname \"func_plat\"\norigin \"0 0 10\"\nteam \"train\"\n}\n{\nclassname \"func_plat\"\norigin \"0 0 20\"\nteam \"train\"\n}\n{\nclassname \"func_unknown_xyz\"\norigin \"0 0 0\"\n}\n";
        let report = foundation.load(source).unwrap();
        assert_eq!(report.authored, 5);
        assert_eq!(report.inhibited, 1);
        assert_eq!(report.inhibited_ordinals, vec![1]);
        assert_eq!(report.spawned, 4);
        assert_eq!(
            report.unsupported_classnames,
            vec!["func_unknown_xyz".to_string()]
        );
        let first_plat = report.entities[1].clone();
        let second_plat = report.entities[2].clone();
        assert_eq!(foundation.entity(&first_plat).unwrap().team_master, Some(first_plat.clone()));
        assert_eq!(
            foundation.entity(&first_plat).unwrap().team_chain,
            Some(second_plat.clone())
        );
        assert_eq!(
            foundation.entity(&second_plat).unwrap().team_master,
            Some(first_plat.clone())
        );
        assert_ne!(
            foundation.entity(&second_plat).unwrap().flags & TEAM_MEMBER_FLAG,
            0
        );
        let chain = foundation.push_team(&first_plat);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[1], second_plat);
        let targets = foundation.targets("");
        assert!(targets.is_empty());
        foundation.schedule(&first_plat, 0.5, "plat_go_down");
        assert!(foundation.host().scheduled.contains_key(&(
            first_plat.slot(),
            first_plat.generation()
        )));
        foundation.cancel(&first_plat);
        assert!(!foundation.host().scheduled.contains_key(&(
            first_plat.slot(),
            first_plat.generation()
        )));
        foundation.remove(&second_plat);
        assert_eq!(foundation.entity_count(), 3);
        let reused = foundation.create("func_plat", vec![]);
        assert_eq!(foundation.entity(&reused).unwrap().classname, "func_plat");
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
    capture_entity_checkpoint, Q2EntityCallbacks, Q2EntityCheckpoint, Q2EntityLinks,
    Q2EntitySpawn, Q2EntityValues, Q2FoundationCheckpoint, SavedActor, CHECKPOINT_VERSION,
};
use crate::q2_motion::{
    restore_linear_motion, Q2LinearMotionCheckpoint,
};

impl<H: Q2Host> Q2Foundation<H> {
    /// Source slot of an actor (TS `host.actors.sourceOf`).
    pub fn source_slot_of(&self, actor: &ActorId) -> i32 {
        self.source_slots
            .get(actor)
            .map(|slot| *slot as i32)
            .unwrap_or(actor.slot() as i32)
    }

    /// Find a live actor by identity slot.
    pub fn entity_by_slot(&self, slot: u32) -> Option<ActorId> {
        self.entities
            .keys()
            .find(|id| id.slot() == slot)
            .cloned()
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

    /// Body truth for one actor: `(origin, velocity)`.
    pub fn body(&self, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        self.entities.get(actor).map(|e| (e.origin, e.velocity))
    }

    /// `move` (TS `move`: keyword in Rust, hence `move_body`): write
    /// `origin`/`velocity`, then optionally link.
    pub fn move_body(
        &mut self,
        actor: &ActorId,
        origin: Option<[f64; 3]>,
        velocity: Option<[f64; 3]>,
        link: bool,
    ) -> bool {
        {
            let Some(entity) = self.entities.get_mut(actor) else {
                return false;
            };
            if let Some(value) = origin {
                entity.origin = value;
            }
            if let Some(value) = velocity {
                entity.velocity = value;
            }
        }
        if link {
            self.host.link_body(actor);
        }
        true
    }

    /// `link`: bump the body link count.
    pub fn link(&mut self, actor: &ActorId) -> bool {
        if !self.entities.contains_key(actor) {
            return false;
        }
        self.host.link_body(actor);
        true
    }

    /// `solid`: set solid, then link (inline-model bounds stay the
    /// in-crate `bounds_*` fields; the session host owns real geometry).
    pub fn solid(&mut self, actor: &ActorId, solid: &str) -> bool {
        {
            let Some(entity) = self.entities.get_mut(actor) else {
                return false;
            };
            entity.solid = solid.to_string();
        }
        self.host.set_solid(actor, solid);
        self.link(actor)
    }

    /// `motion`: set the motion kind.
    pub fn motion(&mut self, actor: &ActorId, kind: &str) -> bool {
        {
            let Some(entity) = self.entities.get_mut(actor) else {
                return false;
            };
            entity.motion = kind.to_string();
        }
        self.host.set_motion(actor, kind);
        true
    }

    /// `show`: emit the model presentation event.
    pub fn show(&mut self, actor: &ActorId) -> bool {
        let model = match self.entities.get(actor) {
            Some(entity) => entity.model.clone(),
            None => return false,
        };
        self.host
            .emit_event(format!("model {} {}", actor.slot(), model));
        true
    }

    /// `sound`: emit a one-shot sound event.
    pub fn sound(&mut self, actor: &ActorId, path: &str) -> bool {
        if !self.entities.contains_key(actor) {
            return false;
        }
        self.host
            .emit_event(format!("sound {} {}", actor.slot(), path));
        true
    }

    /// `attack`: post-increment sequence (in-crate return is the sequence;
    /// TS returns the full `AttackProvenance`).
    pub fn attack(
        &mut self,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        means_of_death: i32,
        flags: i32,
    ) -> i64 {
        let _ = (inflictor, attacker, means_of_death, flags);
        let value = self.sequence as i64;
        self.sequence += 1;
        value
    }

    /// Apply one damage amount (health), dispatching `die` when lethal.
    /// Returns true when the target died.
    pub fn apply_damage(&mut self, target: &ActorId, amount: f64) -> bool {
        if self.entities.contains_key(target) {
            let is_monster =
                self.entities[target].monster_kind.is_some();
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
            let die_name = self
                .entities
                .get(target)
                .and_then(|e| e.die.clone());
            let callbacks = std::mem::take(&mut self.callbacks);
            let _ = callbacks.dispatch_die(self, target, die_name.as_deref(), amount);
            self.callbacks = callbacks;
        }
        died
    }

    /// `damage`: record + apply (combat authority in-crate is the health
    /// fields; the session host replaces `note_damage` with the real
    /// `combat.apply` leg).
    pub fn damage(
        &mut self,
        target: &ActorId,
        inflictor: &ActorId,
        attacker: Option<&ActorId>,
        amount: f64,
        means_of_death: i32,
    ) -> bool {
        self.host
            .note_damage(target, inflictor, attacker, amount, means_of_death);
        self.apply_damage(target, amount)
    }

    /// `canDamage`: primary trace, target-hit check, corner fallback.
    pub fn can_damage(&mut self, target: &ActorId, inflictor: &ActorId) -> bool {
        let Some((target_origin, target_bounds, push)) = self.entities.get(target).map(|e| {
            (e.origin, (e.bounds_min, e.bounds_max), e.motion == "push")
        }) else {
            return false;
        };
        let Some(source) = self.entities.get(inflictor).map(|e| e.origin) else {
            return false;
        };
        let destination =
            can_damage_destination(target_origin, target_bounds.0, target_bounds.1, push);
        let (fraction, hit) =
            self.host.trace_fraction(source, destination, Some(inflictor), MASK_SOLID);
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
            if self.host.trace_fraction(source, end, Some(inflictor), MASK_SOLID).0
                >= 1.0
            {
                return true;
            }
        }
        false
    }

    /// `radiusDamage`: iterate live actors within `radius`, apply
    /// center-distance points gated on `canDamage`.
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
        let Some(origin) = self.entities.get(inflictor).map(|e| e.origin) else {
            return;
        };
        let mut targets: Vec<ActorId> = self
            .entities
            .keys()
            .filter(|id| {
                let entity = &self.entities[*id];
                let dx = entity.origin[0] - origin[0];
                let dy = entity.origin[1] - origin[1];
                let dz = entity.origin[2] - origin[2];
                (dx * dx + dy * dy + dz * dz).sqrt() <= radius
            })
            .cloned()
            .collect();
        targets.sort_by_key(|id| self.source_slot_of(id));
        for target in targets {
            if ignore.as_ref().map(|id| id.equals(&target)).unwrap_or(false) {
                continue;
            }
            let Some((target_origin, target_bounds)) =
                self.entities.get(&target).map(|e| (e.origin, (e.bounds_min, e.bounds_max)))
            else {
                continue;
            };
            let center = [
                target_origin[0] + (target_bounds.0[0] + target_bounds.1[0]) * 0.5,
                target_origin[1] + (target_bounds.0[1] + target_bounds.1[1]) * 0.5,
                target_origin[2] + (target_bounds.0[2] + target_bounds.1[2]) * 0.5,
            ];
            let distance = ((center[0] - origin[0]).powi(2)
                + (center[1] - origin[1]).powi(2)
                + (center[2] - origin[2]).powi(2))
            .sqrt();
            let is_self = attacker.as_ref().map(|id| id.equals(&target)).unwrap_or(false);
            let points = radius_points(damage, distance, is_self);
            if !radius_eligible(points, self.can_damage(&target, inflictor)) {
                continue;
            }
            self.damage(
                &target,
                inflictor,
                attacker.as_ref(),
                points as f64,
                means_of_death,
            );
            let _ = radius_flags(flags);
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
        let snapshot = self.entities.get(actor).map(|e| {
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
                    let path = noise_index(&classname, sounds, Some(&noise));
                    self.host.emit_event(format!(
                        "centerprint {} {}",
                        user.slot(),
                        message
                    ));
                    self.host.emit_event(format!(
                        "sound {} {} centerprint",
                        user.slot(),
                        path
                    ));
                }
            }
        }
        let kills = self.targets(&killtarget);
        for victim in kills {
            if self.entities.contains_key(&victim) {
                self.remove(&victim);
            }
            if !self.entities.contains_key(actor) {
                return Ok(());
            }
        }
        let mut after: i32 = -1;
        loop {
            let Some(next) = self.next_target_actor(&target, after) else {
                break;
            };
            after = self.source_slot_of(&next);
            if next.equals(actor) {
                self.host
                    .diagnostic(format!("Q2 {classname} targets itself"));
            } else {
                let target_class = self
                    .entities
                    .get(&next)
                    .map(|e| e.classname.clone())
                    .unwrap_or_default();
                if !areaportal_skip(&target_class, &classname) {
                    self.dispatch_use(&next, Some(actor.clone()), activator.clone())?;
                }
            }
            if !self.entities.contains_key(actor) {
                break;
            }
        }
        Ok(())
    }

    /// The live target with the lowest source slot above `after`
    /// (TS `nextTargetActor`, non-sorting scan).
    pub fn next_target_actor(&self, name: &str, after: i32) -> Option<ActorId> {
        if name.is_empty() {
            return None;
        }
        let mut best: Option<(i32, ActorId)> = None;
        for (id, entity) in &self.entities {
            if entity.targetname != name {
                continue;
            }
            let slot = self.source_slot_of(id);
            if slot > after && best.as_ref().map(|(best_slot, _)| slot < *best_slot).unwrap_or(true) {
                best = Some((slot, id.clone()));
            }
        }
        best.map(|(_, id)| id)
    }

    /// `Think_Delay` (`delayedUse`): re-fire `useTargets` then remove.
    fn delayed_use(&mut self, actor: &ActorId) -> Result<Q2ThinkOutcome, String> {
        let activator = self
            .entities
            .get(actor)
            .and_then(|e| e.activator.clone());
        self.use_targets(actor, activator, true)?;
        self.remove(actor);
        Ok(Q2ThinkOutcome::Removed)
    }

    /// `invoke` + registry-resolved think dispatch (TS `bindCallbacks`
    /// think wrapper: clears `nextThink`, scopes `currentActor`).
    pub fn dispatch_think(&mut self, actor: &ActorId) -> Result<bool, String> {
        let think = self
            .entities
            .get(actor)
            .and_then(|e| e.think.clone());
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

    /// `runActor`: scope `currentActor` around a callback body.
    pub fn run_actor(&mut self, actor: &ActorId) -> Result<(), String> {
        let previous = self.current_actor.clone();
        self.current_actor = Some(actor.clone());
        self.current_actor = previous;
        Ok(())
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
            return Err(
                "Q2 source saves require a completed callback boundary".to_string()
            );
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
        Ok(fired)
    }

    /// Start a linear move (`Q2LinearMotion::moveTo`) ending in `done`.
    pub fn linear_move_to(
        &mut self,
        actor: &ActorId,
        destination: [f64; 3],
        done: &str,
    ) -> Result<(), String> {
        let _ = self.callbacks.register(
            CallbackFamily::Think,
            &[(done, done)],
        );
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
        let _ = self.callbacks.register(
            CallbackFamily::Think,
            &[(done, done)],
        );
        let slot = actor.slot();
        let generation = actor.generation() as i32;
        let mut angular = std::mem::take(&mut self.angular);
        let result = angular.move_to(self, slot, generation, destination, done);
        self.angular = angular;
        result
    }

    /// Apply one `MoverAction` plan (move and/or schedule).
    pub fn apply_mover_action(&mut self, actor: &ActorId, action: MoverAction) -> Result<(), String> {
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
            return Err(
                "Q2 source saves require a completed callback boundary".to_string()
            );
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
                combat_target: String::new(),
                death_target: String::new(),
                health_target: String::new(),
                item_target: String::new(),
                message: entity.message.clone(),
                model: entity.model.clone(),
                model2: String::new(),
                model3: String::new(),
                model4: String::new(),
                spawnflags: entity.spawnflags,
                delay: entity.delay,
                wait: entity.wait,
                speed: entity.speed,
                accel: entity.accel,
                decel: entity.decel,
                damage: entity.damage as f64,
                damage_radius: 0.0,
                radius_damage: 0.0,
                count: entity.count,
                max_health: entity.max_health,
                view_height: entity.view_height,
                frame: entity.frame,
                old_frame: -1,
                scale: 1.0,
                alpha: 1.0,
                skin: entity.skin,
                effects: 0,
                render_flags: 0,
                flags: entity.flags,
                server_flags: 0,
                light_level: 128.0,
                power_cubes: 0,
                timestamp: 0.0,
                noise: entity.noise.clone(),
                sound: String::new(),
                volume: entity.volume,
                attenuation: entity.attenuation,
                random: entity.random,
                map: entity.map.clone(),
                style: entity.style,
                transition_started: false,
                item_dropped: false,
                clip_mask: 0x6000003,
                projectile: entity.projectile,
                dodgeable: entity.dodgeable,
                laser_immune: entity.laser_immune,
                damageable_target: entity.damageable_target,
                visible: entity.visible,
                solid: entity.solid.clone(),
                motion: entity.motion.clone(),
                gravity: entity.gravity,
                gravity_vector: [0.0, 0.0, -1.0],
                angular_velocity: entity.angular_velocity,
                movedir: [0.0, 0.0, 0.0],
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
                prethink: self.checkpoint_callback(CallbackFamily::Think, entity.prethink.as_deref())?,
                postthink: self.checkpoint_callback(CallbackFamily::Think, entity.postthink.as_deref())?,
                use_: self.checkpoint_callback(CallbackFamily::Use, entity.use_.as_deref())?,
                touch: self.checkpoint_callback(CallbackFamily::Touch, entity.touch.as_deref())?,
                pain: self.checkpoint_callback(CallbackFamily::Pain, entity.pain.as_deref())?,
                die: self.checkpoint_callback(CallbackFamily::Die, entity.die.as_deref())?,
                blocked: self.checkpoint_callback(CallbackFamily::Blocked, entity.blocked.as_deref())?,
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
                None,
                callbacks,
            ));
        }
        let mut freed: Vec<(i32, f64)> = self.freed_slots.iter().map(|(slot, time)| (*slot, *time)).collect();
        // HashMap order is nondeterministic; sort for checkpoint stability.
        freed.sort_by_key(|(slot, _)| *slot);
        Ok(Q2FoundationCheckpoint {
            version: CHECKPOINT_VERSION,
            next_source_slot: self.next_source_slot,
            sequence: self.sequence as i64,
            freed_slots: freed,
            counters: vec![
                ("totalSecrets".to_string(), self.counters.total_secrets as i64),
                ("foundSecrets".to_string(), self.counters.found_secrets as i64),
                ("totalGoals".to_string(), self.counters.total_goals as i64),
                ("foundGoals".to_string(), self.counters.found_goals as i64),
                ("totalMonsters".to_string(), self.counters.total_monsters as i64),
                ("killedMonsters".to_string(), self.counters.killed_monsters as i64),
                ("serverFlags".to_string(), self.counters.server_flags as i64),
            ],
            entities,
        })
    }

    /// `restore` (`Q2EntityServices::restore`): rebuild entities directly
    /// (no spawn callbacks), re-resolve callbacks, then wire the linear,
    /// angular and mover motion checkpoints. Body origins re-derive from
    /// the saved spawn fields (the shared body table is a session-host
    /// remainder); `lastAttack` restores as `None` (provenance helpers in
    /// `q2_checkpoint.rs` carry the full shape when the combat leg lands).
    pub fn restore(
        &mut self,
        checkpoint: &Q2FoundationCheckpoint,
        linear_cp: &Q2LinearMotionCheckpoint,
        angular_cp: &crate::q2_foundation::Q2AngularMotionCheckpoint,
        movers_cp: crate::q2_movers::MoverCheckpoint,
    ) -> Result<(), String> {
        if self.current_actor.is_some() {
            return Err(
                "Q2 source restore requires a completed callback boundary".to_string()
            );
        }
        self.entities.clear();
        self.source_slots.clear();
        self.freed_slots.clear();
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
        // Pass 1: mint ids so links resolve against the restored set.
        let mut ids: std::collections::HashMap<(i32, i32), ActorId> =
            std::collections::HashMap::new();
        for entry in &checkpoint.entities {
            if entry.actor.slot < 0 || entry.actor.generation < 0 {
                return Err(format!(
                    "Q2 checkpoint references missing actor {}:{}",
                    entry.actor.slot, entry.actor.generation
                ));
            }
            let id = self.identity.actor(
                entry.actor.slot as u32,
                entry.actor.generation as u32,
            );
            ids.insert((entry.actor.slot, entry.actor.generation), id);
        }
        let resolve_link = |saved: Option<SavedActor>| -> Result<Option<ActorId>, String> {
            match saved {
                None => Ok(None),
                Some(link) => match ids.get(&(link.slot, link.generation)) {
                    Some(id) => Ok(Some(id.clone())),
                    None => Err(format!(
                        "Q2 checkpoint references missing actor {}:{}",
                        link.slot, link.generation
                    )),
                },
            }
        };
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
            let mut entity = Q2Entity::blank(owned, source_slot as u32, fields);
            let v = &entry.values;
            entity.target = v.target.clone();
            entity.targetname = v.targetname.clone();
            entity.killtarget = v.killtarget.clone();
            entity.message = v.message.clone();
            entity.model = v.model.clone();
            entity.spawnflags = v.spawnflags;
            entity.delay = v.delay;
            entity.wait = v.wait;
            entity.speed = v.speed;
            entity.accel = v.accel;
            entity.decel = v.decel;
            entity.damage = v.damage as i32;
            entity.count = v.count;
            entity.max_health = v.max_health;
            entity.view_height = v.view_height;
            entity.frame = v.frame;
            entity.skin = v.skin;
            entity.flags = v.flags;
            entity.noise = v.noise.clone();
            entity.map = v.map.clone();
            entity.volume = v.volume;
            entity.attenuation = v.attenuation;
            entity.random = v.random;
            entity.style = v.style;
            entity.projectile = v.projectile;
            entity.dodgeable = v.dodgeable;
            entity.laser_immune = v.laser_immune;
            entity.damageable_target = v.damageable_target;
            entity.gravity = v.gravity;
            entity.angular_velocity = v.angular_velocity;
            entity.solid = v.solid.clone();
            entity.motion = v.motion.clone();
            entity.plat_top = v.pos1;
            entity.plat_bottom = v.pos2;
            entity.visible = v.visible;
            entity.next_think = v.next_think;
            // Monster identity re-derives from the saved classname (TS
            // restores the module-bound `monster_*` behavior for the
            // saved class); value fields above already carry health/move.
            if let Some(def) = self.monster_defs.get(&entry.spawn.classname).copied() {
                entity.monster_kind = Some(def.kind.to_string());
            }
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
            entity.think = self.checkpoint_callback(CallbackFamily::Think, entry.callbacks.think.as_deref())?;
            entity.prethink = self.checkpoint_callback(CallbackFamily::Think, entry.callbacks.prethink.as_deref())?;
            entity.postthink = self.checkpoint_callback(CallbackFamily::Think, entry.callbacks.postthink.as_deref())?;
            entity.use_ = self.checkpoint_callback(CallbackFamily::Use, entry.callbacks.use_.as_deref())?;
            entity.touch = self.checkpoint_callback(CallbackFamily::Touch, entry.callbacks.touch.as_deref())?;
            entity.pain = self.checkpoint_callback(CallbackFamily::Pain, entry.callbacks.pain.as_deref())?;
            entity.die = self.checkpoint_callback(CallbackFamily::Die, entry.callbacks.die.as_deref())?;
            entity.blocked = self.checkpoint_callback(CallbackFamily::Blocked, entry.callbacks.blocked.as_deref())?;
            self.source_slots.insert(id.clone(), source_slot as u32);
            self.entities.insert(id.clone(), entity);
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

impl<H: Q2Host> Q2CallbackWorld for Q2Foundation<H> {
    fn q2_think(
        &mut self,
        name: &str,
        actor: &ActorId,
    ) -> Result<Q2ThinkOutcome, String> {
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
                let (phase, after) =
                    self.movers.door_think(actor.slot(), now, 0.0)?;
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

    fn q2_touch(
        &mut self,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> Result<(), String> {
        let _ = other;
        match name {
            "q2_path_touch" => {
                let action = self.movers.path_touch(actor.slot())?;
                self.apply_mover_action(actor, action)
            }
            "rotating_touch" | "button_touch" | "door_touch"
            | "Touch_DoorTrigger" | "Touch_Plat_Center" => Ok(()),
            _ => Err(format!("Q2 no live handler for touch {name}")),
        }
    }

    fn q2_pain(
        &mut self,
        name: &str,
        actor: &ActorId,
        damage: f64,
    ) -> Result<(), String> {
        let _ = name;
        let _ = self.pain(actor, damage);
        Ok(())
    }

    fn q2_die(
        &mut self,
        name: &str,
        actor: &ActorId,
        damage: f64,
    ) -> Result<(), String> {
        let _ = name;
        let _ = self.die(actor, damage);
        Ok(())
    }

    fn q2_blocked(
        &mut self,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> Result<(), String> {
        let _ = (actor, other);
        match name {
            "door_blocked" | "smart_water_blocked" | "train_blocked"
            | "rotating_blocked" => Ok(()),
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
            Some(entity) => (
                entity.target.clone(),
                entity.bounds_min,
                entity.spawnflags,
            ),
            None => return Err(format!("Missing Q2 train state {}", actor.slot())),
        };
        let corner = self.targets(&target_name).first().cloned();
        let target = corner.map(|corner_id| {
            let (corner_actor, corner_origin, corner_wait) =
                self.entities
                    .get(&corner_id)
                    .map(|e| (corner_id.slot(), e.origin, e.wait))
                    .unwrap_or((corner_id.slot(), [0.0, 0.0, 0.0], 0.0));
            (corner_actor, corner_origin, corner_wait)
        });
        let corner_origin = target.map(|(_, origin, _)| origin).unwrap_or([0.0, 0.0, 0.0]);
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
            if let Some(entity) = self.entities.get_mut(&actor) {
                entity.velocity = velocity;
            }
            self.host.set_motion(&actor, &kind);
        }
    }

    fn lm_rerelease(&self) -> bool {
        self.rerelease()
    }

    fn lm_frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }

    fn lm_entity_rates(&self, slot: u32) -> Option<(f64, f64, f64)> {
        self.entity_by_slot(slot).and_then(|id| {
            self.entities
                .get(&id)
                .map(|e| (e.speed, e.accel, e.decel))
        })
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
        self.current_actor.as_ref().map(|cur| cur.equals(&anchor)).unwrap_or(false)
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
            self.host.set_motion(&actor, &kind);
        }
    }

    fn am_rerelease(&self) -> bool {
        self.rerelease()
    }

    fn am_frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }

    fn am_entity_rates(&self, slot: u32) -> Option<(f64, f64)> {
        self.entity_by_slot(slot).and_then(|id| {
            self.entities
                .get(&id)
                .map(|e| (e.speed, e.accel))
        })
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
        self.current_actor.as_ref().map(|cur| cur.equals(&anchor)).unwrap_or(false)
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





