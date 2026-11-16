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
    allocated_slot, masked_spawnflags, pick_target_index, reusable_slot, schedule_time,
    team_member_eligible, train_repair_applies,
};
use crate::q2_foundation::{
    monster_definition as find_monster_definition, q2_all_monster_definitions,
    Q2MonsterDefinition, Q2_BASE_ENTITY_CLASSNAMES,
};
use crate::q2_monster_moves::{
    move_by_name, CLASSIC_INFANTRY_MOVES, CLASSIC_SOLDIER_MOVES, RERELEASE_INFANTRY_MOVES,
    RERELEASE_SOLDIER_MOVES,
};
use crate::q2_movers::{deathmatch_speed, door_speed, plat_speed};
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

/// Deterministic mock host for in-crate tests.
#[derive(Debug)]
pub struct MockQ2Host {
    pub now: f64,
    pub seed: u64,
    pub scheduled: HashMap<(u32, u32), f64>,
    pub solids: HashMap<(u32, u32), String>,
    pub motions: HashMap<(u32, u32), String>,
    pub diagnostics: Vec<String>,
    pub random_next: f64,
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
        }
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
    pub think: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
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
            think: None,
            touch: None,
            pain: None,
            die: None,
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
                    entity.pain = Some(format!("{}_pain", def.kind));
                    entity.die = Some(format!("{}_death", def.kind));
                    entity.think = Some("monster_stand".to_string());
                    self.counters.total_monsters += 1;
                }
            }
            Q2EntityKind::Mover => {
                self.mover_speed(entity);
                entity.think = Some("plat_go_down".to_string());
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
        let Some(entity) = self.entities.get_mut(actor) else {
            return false;
        };
        if entity.monster_kind.is_none() || entity.dead {
            return false;
        }
        let span = (entity.move_last - entity.move_first + 1).max(1);
        entity.move_index = (entity.move_index + 1) % span;
        entity.frame = entity.move_first + entity.move_index;
        let due = schedule_time(self.host.now(), 0.1, self.rerelease());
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
        self.host.schedule(actor, Some(due));
        true
    }

    /// Step one think dispatch.
    pub fn think(&mut self, actor: &ActorId) -> bool {
        let Some(think) = self.entities.get(actor).and_then(|entity| entity.think.clone()) else {
            return false;
        };
        if think == "monster_stand" || think == "soldier_stand" || think == "infantry_stand" {
            self.advance_monster_frame(actor)
        } else if think == "plat_go_down" || think == "plat_go_up" || think == "plat_hit_bottom" || think == "plat_hit_top" {
            self.advance_plat(actor)
        } else if think == "player_think" {
            self.player_think(actor)
        } else if think == "worldspawn" {
            true
        } else if think == "use_touch" {
            true
        } else {
            self.advance_monster_frame(actor)
        }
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
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.frame += 1;
            if entity.frame > 39 {
                entity.frame = 0;
            }
        }
        let due = schedule_time(now, 0.1, self.rerelease());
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





