// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest bot observations and syscall services.
//! Port of `Q3GuestBots` in
//! `src/app/bootstrap/simulation/q3/guest-bots.ts`: the botlib
//! lifecycle (`setup`/`shutdown`/`loadMap`/`startedFrame`), the
//! observation lifecycle (AAS keeps an entity's last state when the
//! game stops updating it; only `valid` clears; valid entity
//! iteration is sorted and rebuilt on change), the mover-kind
//! classname cache, and the `BotLibraryServices` syscall handlers
//! over [`quake_guest::qvm_bot_syscalls`].
//!
//! Rust adaptations: the botlib memory/library/BSP/navigation
//! backends stay behind the `Q3GuestBotServices` client seams (the
//! host supplies them); `updateEntity` receives decoded bytes through
//! the `entity_view` guest-memory lookup, mirroring
//! `readQvmBotEntityState(call.guest.view(pointer, 112))`. The
//! checkpoint carries observations + flags; asset provenance,
//! the memory image, and the library/BSP/navigation save states
//! compose in `sim_guest_services`.
//!
//! The concrete `Q3GuestBots` host binds the seams to real
//! quake-bots backends over the mounted asset files, mirroring
//! the TS constructor wiring below.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::BspPlane;

use quake_bots::behavior::library::actions::{BotActionBuffer, BotActionHost};
use quake_bots::behavior::library::bsp_entities::{AasBspEntities, BspKey};
use quake_bots::behavior::library::call_steps::CallSteps;
use quake_bots::behavior::library::goals::{
    GoalEntityInfo, GoalNavigation, GoalWorld, GoalWorldHost,
};
use quake_bots::behavior::library::memory::{BotMemory, BotMemoryOptions};
use quake_bots::behavior::library::weights::BotRandom;
use quake_bots::behavior::prediction::BotMovementProjectionResult;
use quake_bots::behavior::q3::library::{BotLibrary, SourceBotLibraryOptions};
use quake_bots::behavior::q3::movement_state::BotMoveResult;
use quake_bots::behavior::q3::navigation::{
    BotMovementPrediction, PredictedMovement, RouteQuery, RouteResult, ServerTrace,
    SourceBotNavigation, SourceBotNavigationHost,
};
use quake_bots::behavior::q3::navigation_services::SelectedBotNavigation;
use quake_bots::behavior::q3::travel::controller::{
    BotTravelHost, BotTravelModel, BotTravelModelKind, BotTravelPredictionResult, SourceBotTravel,
    TravelWeaponMode,
};

pub const SOLID_BBOX: i32 = 2;
pub const SOLID_BSP: i32 = 3;
pub const BLERR_OK: i32 = 0;
pub const BLERR_LIBRARY_NOT_SETUP: i32 = 1;
pub const BLERR_INVALID_ENTITY_NUMBER: i32 = 2;
pub const MAX_ENTITIES: i32 = 1024;

/// Checkpoint version (`Q3GuestBots.checkpoint()` returns version 1).
pub const GUEST_BOTS_CHECKPOINT_VERSION: i64 = 1;

/// Mover kind from BSP classname (`modelInfo` in `guest-bots.ts`).
pub fn mover_kind(classname: &str) -> BotTravelModelKind {
    match classname {
        "func_plat" => BotTravelModelKind::Elevator,
        "func_bobbing" => BotTravelModelKind::Bobbing,
        "func_door" => BotTravelModelKind::Door,
        "func_train" => BotTravelModelKind::Train,
        _ => BotTravelModelKind::Static,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3GuestBotEntityState {
    pub entity_type: i32,
    pub flags: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub ground_entity: i32,
    pub solid: i32,
    pub model_index: i32,
    pub model_index2: i32,
    pub frame: i32,
    pub event: i32,
    pub event_parameter: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_animation: i32,
    pub torso_animation: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3GuestBotEntityInfo {
    pub state: Q3GuestBotEntityState,
    pub valid: bool,
    pub number: i32,
    pub last_visible_origin: Vec3,
    pub last_update_time: f32,
    pub update_interval: f32,
}

impl Q3GuestBotEntityInfo {
    pub fn empty(number: i32) -> Self {
        Self {
            state: Q3GuestBotEntityState {
                entity_type: 0,
                flags: 0,
                origin: vec3(0.0, 0.0, 0.0),
                angles: vec3(0.0, 0.0, 0.0),
                old_origin: vec3(0.0, 0.0, 0.0),
                mins: vec3(0.0, 0.0, 0.0),
                maxs: vec3(0.0, 0.0, 0.0),
                ground_entity: 0,
                solid: 0,
                model_index: 0,
                model_index2: 0,
                frame: 0,
                event: 0,
                event_parameter: 0,
                powerups: 0,
                weapon: 0,
                legs_animation: 0,
                torso_animation: 0,
            },
            valid: false,
            number,
            last_visible_origin: vec3(0.0, 0.0, 0.0),
            last_update_time: 0.0,
            update_interval: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3GuestBotUpdateError {
    LibraryNotSetup,
    InvalidEntityNumber,
}

impl Q3GuestBotUpdateError {
    /// `BLERR_*` return code for the syscall handler.
    pub fn code(&self) -> i32 {
        match self {
            Q3GuestBotUpdateError::LibraryNotSetup => BLERR_LIBRARY_NOT_SETUP,
            Q3GuestBotUpdateError::InvalidEntityNumber => BLERR_INVALID_ENTITY_NUMBER,
        }
    }
}

/// Observation checkpoint: version, lifecycle flags, and the sorted
/// observation snapshot (`Q3GuestBots.checkpoint()` observations
/// leg; sorted for a deterministic composition).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestBotsCheckpoint {
    pub version: i64,
    pub initialized: bool,
    pub loaded: bool,
    pub observations: Vec<Q3GuestBotEntityInfo>,
}

#[derive(Clone, Debug, Default)]
pub struct Q3GuestBotObservations {
    initialized: bool,
    loaded: bool,
    expected_map: String,
    observations: HashMap<i32, Q3GuestBotEntityInfo>,
    valid_order: Option<Vec<i32>>,
    model_classnames: HashMap<i32, String>,
}

impl Q3GuestBotObservations {
    pub fn new() -> Self {
        Self::default()
    }

    /// The active guest world map `loadMap` must match
    /// (`Q3GuestBotOptions.mapName`).
    pub fn set_expected_map(&mut self, map: impl Into<String>) {
        self.expected_map = map.into();
    }

    pub fn expected_map(&self) -> &str {
        &self.expected_map
    }

    /// Whether the bot library is set up.
    pub fn library_setup(&self) -> bool {
        self.initialized
    }

    /// Whether a bot map is loaded.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Q3 bot library is set up and map-loaded.
    pub fn library_ready(&self, loaded: bool) -> bool {
        self.initialized && loaded
    }

    /// Navigation syscall readiness (`initialized && loaded &&
    /// navigation.ready`; `navigation_ready` is the navigation leg).
    pub fn syscall_ready(&self, navigation_ready: bool) -> bool {
        self.initialized && self.loaded && navigation_ready
    }

    /// `setup`: records the library setup result and reports it
    /// (`initialized = result === 0`).
    pub fn setup(&mut self, library_result: i32) -> i32 {
        self.initialized = library_result == BLERR_OK;
        library_result
    }

    /// `loadMap`: the requested map must match the active guest
    /// world. Clears observations, the valid order, and the
    /// classname cache, then records the load result
    /// (`loaded = result === 0`).
    pub fn load_map(&mut self, name: &str, result: i32) -> Result<i32, String> {
        if name != self.expected_map {
            return Err(format!(
                "Bot map {name} does not match active guest world {}",
                self.expected_map
            ));
        }
        self.observations.clear();
        self.valid_order = None;
        self.model_classnames.clear();
        self.loaded = result == BLERR_OK;
        Ok(result)
    }

    /// Restore observations: duplicates are rejected, the valid
    /// order is cleared, and the observations replace the live map.
    pub fn restore(&mut self, observations: &[Q3GuestBotEntityInfo]) -> Result<(), String> {
        let mut numbers = std::collections::HashSet::new();
        for info in observations {
            if !numbers.insert(info.number) {
                return Err("Duplicate guest bot observation".to_string());
            }
        }
        self.valid_order = None;
        self.observations.clear();
        for info in observations {
            self.observations.insert(info.number, *info);
        }
        self.model_classnames.clear();
        Ok(())
    }

    /// Restore lifecycle flags from the checkpoint.
    pub fn restore_flags(&mut self, initialized: bool, loaded: bool) {
        self.initialized = initialized;
        self.loaded = loaded;
    }

    /// Full restore: observations plus lifecycle flags.
    pub fn restore_full(
        &mut self,
        observations: &[Q3GuestBotEntityInfo],
        initialized: bool,
        loaded: bool,
    ) -> Result<(), String> {
        self.restore(observations)?;
        self.restore_flags(initialized, loaded);
        Ok(())
    }

    /// Sorted observation snapshot (by entity number).
    pub fn observations_snapshot(&self) -> Vec<Q3GuestBotEntityInfo> {
        let mut snapshot: Vec<Q3GuestBotEntityInfo> = self.observations.values().copied().collect();
        snapshot.sort_by_key(|a| a.number);
        snapshot
    }

    /// `checkpoint()` observations leg: version, flags, snapshot.
    pub fn checkpoint(&self) -> Q3GuestBotsCheckpoint {
        Q3GuestBotsCheckpoint {
            version: GUEST_BOTS_CHECKPOINT_VERSION,
            initialized: self.initialized,
            loaded: self.loaded,
            observations: self.observations_snapshot(),
        }
    }

    /// Q3 bot shutdown clears initialization, load state, and order.
    pub fn shutdown(&mut self) {
        let valid_order = std::mem::take(&mut self.valid_order);
        let _ = valid_order;
        self.initialized = false;
        self.loaded = false;
    }

    /// Whether an entity number is valid for observation updates.
    pub fn entity_number_valid(number: i32) -> bool {
        (0..MAX_ENTITIES).contains(&number)
    }

    /// Solid classification: bbox is direct, bsp uses model bounds.
    pub fn solid_uses_model_bounds(solid: i32) -> bool {
        solid == SOLID_BSP
    }

    pub fn set_initialized(&mut self, initialized: bool) {
        self.initialized = initialized;
    }

    pub fn initialized(&self) -> bool {
        self.initialized
    }

    pub fn started_frame(&mut self) {
        self.valid_order = None;
        for info in self.observations.values_mut() {
            info.valid = false;
        }
    }

    pub fn entity_info(&self, number: i32) -> Q3GuestBotEntityInfo {
        self.observations
            .get(&number)
            .copied()
            .unwrap_or_else(|| Q3GuestBotEntityInfo::empty(number))
    }

    pub fn entity_model_index(&self, number: i32) -> i32 {
        self.entity_info(number).state.model_index
    }

    pub fn entity_type(&self, number: i32) -> i32 {
        self.entity_info(number).state.entity_type
    }

    pub fn entity_weapon(&self, number: i32) -> i32 {
        self.entity_info(number).state.weapon
    }

    pub fn next_entity(&mut self, after: i32) -> i32 {
        if self.valid_order.is_none() {
            let mut order: Vec<i32> = self
                .observations
                .iter()
                .filter(|(_, info)| info.valid)
                .map(|(number, _)| *number)
                .collect();
            order.sort_unstable();
            self.valid_order = Some(order);
        }
        let order = self.valid_order.as_ref().unwrap();
        let mut low = 0usize;
        let mut high = order.len();
        while low < high {
            let middle = (low + high) >> 1;
            if order[middle] > after {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        let next = order.get(low).copied().unwrap_or(0);
        if next > after {
            next
        } else {
            0
        }
    }

    pub fn update_entity(
        &mut self,
        number: i32,
        state: Option<Q3GuestBotEntityState>,
        model_bounds: &dyn Fn(i32) -> Bounds,
        time: f32,
    ) -> Result<(), Q3GuestBotUpdateError> {
        if !self.initialized {
            return Err(Q3GuestBotUpdateError::LibraryNotSetup);
        }
        self.valid_order = None;
        if !(0..MAX_ENTITIES).contains(&number) {
            return Err(Q3GuestBotUpdateError::InvalidEntityNumber);
        }
        let Some(state) = state else {
            if let Some(info) = self.observations.get_mut(&number) {
                info.valid = false;
            }
            return Ok(());
        };

        let previous = self.observations.get(&number).copied();
        let previous_or_empty = previous.unwrap_or_else(|| Q3GuestBotEntityInfo::empty(number));
        let state = Self::source_bounds(state, previous.as_ref(), model_bounds);
        self.observations.insert(
            number,
            Q3GuestBotEntityInfo {
                state,
                valid: true,
                number,
                last_visible_origin: previous_or_empty.state.origin,
                last_update_time: time,
                update_interval: time - previous_or_empty.last_update_time,
            },
        );
        Ok(())
    }

    /// Number of retained observations (valid or not).
    pub fn observation_count(&self) -> usize {
        self.observations.len()
    }

    /// `updateEntity` as a syscall return code: `BLERR_OK` on
    /// success, otherwise the `BLERR_*` for the failure.
    pub fn update_entity_code(
        &mut self,
        number: i32,
        state: Option<Q3GuestBotEntityState>,
        model_bounds: &dyn Fn(i32) -> Bounds,
        time: f32,
    ) -> i32 {
        self.update_entity(number, state, model_bounds, time)
            .map(|_| BLERR_OK)
            .unwrap_or_else(|error| error.code())
    }

    /// `updateEntity` from the raw 112-byte guest record
    /// (`readQvmBotEntityState(call.guest.view(pointer, 112))`;
    /// pointer zero is handled by the caller as `BLERR_OK`).
    pub fn update_entity_bytes(
        &mut self,
        number: i32,
        raw: &[u8],
        model_bounds: &dyn Fn(i32) -> Bounds,
        time: f32,
    ) -> Result<(), String> {
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_entity_state(raw)?;
        let state = Q3GuestBotEntityState::from_bot_entity_state(decoded);
        self.update_entity(number, Some(state), model_bounds, time)
            .map_err(|error| error.code().to_string())
    }

    /// `modelClassname` cache: lookup resolves a BSP entity via
    /// `find_model_classname` (empty when no brush entity matches).
    pub fn model_classname(&mut self, model: i32, lookup: &dyn Fn(i32) -> String) -> String {
        if let Some(cached) = self.model_classnames.get(&model) {
            return cached.clone();
        }
        let found = lookup(model);
        self.model_classnames.insert(model, found.clone());
        found
    }

    /// `findModelClassname`: walk `next_entity(0)` until a BSP
    /// entity whose `model` value is `*<model>`; return its
    /// `classname` (empty when absent).
    pub fn find_model_classname(
        model: i32,
        next_entity: &dyn Fn(i32) -> i32,
        value: &dyn Fn(i32, &str) -> Option<String>,
    ) -> String {
        let mut entity = next_entity(0);
        while entity != 0 {
            if value(entity, "model").as_deref() == Some(&format!("*{model}")) {
                return value(entity, "classname").unwrap_or_default();
            }
            entity = next_entity(entity);
        }
        String::new()
    }

    /// `modelInfo` entity leg: the first observation whose model
    /// matches and whose record model is inline, as
    /// `(entity, origin, bounds)`. Mover kind comes from
    /// [`mover_kind`] over the BSP classname cache.
    pub fn entity_for_model(
        &self,
        model: i32,
        is_inline: &dyn Fn(i32) -> bool,
    ) -> Option<(i32, Vec3, Bounds)> {
        let mut numbers: Vec<i32> = self.observations.keys().copied().collect();
        numbers.sort_unstable();
        for number in numbers {
            let info = &self.observations[&number];
            if info.state.model_index != model || !is_inline(number) {
                continue;
            }
            return Some((
                number,
                info.state.origin,
                Bounds {
                    min: info.state.mins,
                    max: info.state.maxs,
                },
            ));
        }
        None
    }

    fn source_bounds(
        state: Q3GuestBotEntityState,
        previous: Option<&Q3GuestBotEntityInfo>,
        model_bounds: &dyn Fn(i32) -> Bounds,
    ) -> Q3GuestBotEntityState {
        if state.solid == SOLID_BBOX {
            return state;
        }
        if state.solid != SOLID_BSP {
            let Some(previous) = previous else {
                return state;
            };
            return Q3GuestBotEntityState {
                mins: previous.state.mins,
                maxs: previous.state.maxs,
                angles: previous.state.angles,
                ..state
            };
        }
        let bounds = model_bounds(state.model_index);
        if state.angles.x == 0.0 && state.angles.y == 0.0 && state.angles.z == 0.0 {
            return Q3GuestBotEntityState {
                mins: bounds.min,
                maxs: bounds.max,
                ..state
            };
        }
        let radius = ((bounds.min.x.abs().max(bounds.max.x.abs())).powi(2)
            + (bounds.min.y.abs().max(bounds.max.y.abs())).powi(2)
            + (bounds.min.z.abs().max(bounds.max.z.abs())).powi(2))
        .sqrt();
        Q3GuestBotEntityState {
            mins: vec3(-radius, -radius, -radius),
            maxs: vec3(radius, radius, radius),
            ..state
        }
    }
}

impl Q3GuestBotEntityState {
    /// Decode a detached `bot_entitystate_t`
    /// (`quake_guest::qvm_bot_records::BotEntityState`).
    pub fn from_bot_entity_state(state: quake_guest::qvm_bot_records::BotEntityState) -> Self {
        Self {
            entity_type: state.entity_type,
            flags: state.flags,
            origin: vec3(state.origin.x, state.origin.y, state.origin.z),
            angles: vec3(state.angles.x, state.angles.y, state.angles.z),
            old_origin: vec3(state.old_origin.x, state.old_origin.y, state.old_origin.z),
            mins: vec3(state.mins.x, state.mins.y, state.mins.z),
            maxs: vec3(state.maxs.x, state.maxs.y, state.maxs.z),
            ground_entity: state.ground_entity,
            solid: state.solid,
            model_index: state.model_index,
            model_index2: state.model_index2,
            frame: state.frame,
            event: state.event,
            event_parameter: state.event_parameter,
            powerups: state.powerups,
            weapon: state.weapon,
            legs_animation: state.legs_animation,
            torso_animation: state.torso_animation,
        }
    }

    /// Encode back to the detached record codec.
    pub fn to_bot_entity_state(&self) -> quake_guest::qvm_bot_records::BotEntityState {
        fn v(p: Vec3) -> quake_guest::qvm_bot_records::Vec3 {
            quake_guest::qvm_bot_records::Vec3 {
                x: p.x,
                y: p.y,
                z: p.z,
            }
        }
        quake_guest::qvm_bot_records::BotEntityState {
            entity_type: self.entity_type,
            flags: self.flags,
            origin: v(self.origin),
            angles: v(self.angles),
            old_origin: v(self.old_origin),
            mins: v(self.mins),
            maxs: v(self.maxs),
            ground_entity: self.ground_entity,
            solid: self.solid,
            model_index: self.model_index,
            model_index2: self.model_index2,
            frame: self.frame,
            event: self.event,
            event_parameter: self.event_parameter,
            powerups: self.powerups,
            weapon: self.weapon,
            legs_animation: self.legs_animation,
            torso_animation: self.torso_animation,
        }
    }
}

/// Executable `Q3GuestBots` services: the observation lifecycle
/// plus the `Q3GuestBotOptions.clients` seams, implementing
/// `BotLibraryServices` so the bot library trap (`200..211`,
/// `allocateClient`/`freeClient`) executes against live state.
/// `entity_view` reads the 112-byte guest record at an update
/// pointer (`call.guest.view(pointer, 112)`); `time` supplies the
/// botlib clock; `model_bounds` resolves brush-model bounds.
pub struct Q3GuestBotServices {
    pub observations: Q3GuestBotObservations,
    pub setup_result: i32,
    pub load_result: i32,
    pub allocate_client: Box<dyn FnMut() -> Result<i32, String>>,
    pub free_client: Box<dyn FnMut(i32) -> Result<(), String>>,
    pub snapshot_entity: Box<dyn FnMut(i32, i32) -> Result<i32, String>>,
    pub console_message: Box<dyn FnMut(i32) -> Option<String>>,
    pub user_command: Box<dyn FnMut(i32, &[u8]) -> Result<(), String>>,
    pub entity_view: Box<dyn Fn(i32) -> Option<Vec<u8>>>,
    pub time: Box<dyn Fn() -> f32>,
    pub model_bounds: Box<dyn Fn(i32) -> Bounds>,
}

impl Q3GuestBotServices {
    pub fn new(
        map_name: impl Into<String>,
        allocate_client: Box<dyn FnMut() -> Result<i32, String>>,
        free_client: Box<dyn FnMut(i32) -> Result<(), String>>,
        snapshot_entity: Box<dyn FnMut(i32, i32) -> Result<i32, String>>,
        console_message: Box<dyn FnMut(i32) -> Option<String>>,
        user_command: Box<dyn FnMut(i32, &[u8]) -> Result<(), String>>,
        entity_view: Box<dyn Fn(i32) -> Option<Vec<u8>>>,
        time: Box<dyn Fn() -> f32>,
        model_bounds: Box<dyn Fn(i32) -> Bounds>,
    ) -> Self {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_expected_map(map_name);
        Self {
            observations,
            setup_result: BLERR_OK,
            load_result: BLERR_OK,
            allocate_client,
            free_client,
            snapshot_entity,
            console_message,
            user_command,
            entity_view,
            time,
            model_bounds,
        }
    }
}

impl quake_guest::qvm_bot_syscalls::BotLibraryServices for Q3GuestBotServices {
    fn setup(&mut self) -> Result<i32, String> {
        Ok(self.observations.setup(self.setup_result))
    }

    fn shutdown(&mut self) -> Result<i32, String> {
        self.observations.shutdown();
        Ok(BLERR_OK)
    }

    fn load_map(&mut self, name: &str) -> Result<i32, String> {
        self.observations.load_map(name, self.load_result)
    }

    fn update_entity(&mut self, number: i32, pointer: i32) -> Result<i32, String> {
        if pointer == 0 {
            // Pointer zero: AAS keeps the last state, only `valid`
            // clears (`updateEntity` pointer-zero leg).
            let time = (self.time)();
            let bounds = &*self.model_bounds;
            return Ok(self
                .observations
                .update_entity_code(number, None, bounds, time));
        }
        let Some(raw) = (self.entity_view)(pointer) else {
            return Err(format!(
                "QVM bot entity record requires a nonnull pointer {pointer}"
            ));
        };
        let time = (self.time)();
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_entity_state(&raw)?;
        let state = Q3GuestBotEntityState::from_bot_entity_state(decoded);
        let bounds = &*self.model_bounds;
        Ok(self
            .observations
            .update_entity_code(number, Some(state), bounds, time))
    }

    fn snapshot_entity(&mut self, client: i32, sequence: i32) -> Result<i32, String> {
        (self.snapshot_entity)(client, sequence)
    }

    fn console_message(&mut self, client: i32) -> Option<String> {
        (self.console_message)(client)
    }

    fn user_command(&mut self, client: i32, raw_bytes: &[u8]) -> Result<(), String> {
        (self.user_command)(client, raw_bytes)
    }

    fn allocate_client(&mut self) -> Result<i32, String> {
        (self.allocate_client)()
    }

    fn free_client(&mut self, client: i32) -> Result<(), String> {
        (self.free_client)(client)
    }

    fn started_frame(&mut self) {
        self.observations.started_frame();
    }
}

/// Navigation `modelInfo` result (`modelInfo` in `guest-bots.ts`):
/// the first observation whose model matches and whose record
/// model is inline, with the mover kind from its BSP classname.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3GuestBotModelInfo {
    pub entity: i32,
    pub origin: Vec3,
    pub bounds: Bounds,
    pub kind: &'static str,
}

/// Executable `Q3GuestBots` lifecycle: the stateful host owning the
/// observation kernel (`Q3GuestBotObservations`) and exposing the
/// botlib/navigation lifecycle as pure delegations. The botlib
/// memory/library, BSP entities, source navigation, and full
/// checkpoint composition stay with the host (`Q3GuestBotServices`
/// client seams and `sim_guest_services`); this layer never calls
/// them directly.
pub struct Q3GuestBotLifecycle {
    pub observations: Q3GuestBotObservations,
}

impl Q3GuestBotLifecycle {
    pub fn new(map_name: impl Into<String>) -> Self {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_expected_map(map_name);
        Self { observations }
    }

    /// `setup`: records the library setup result.
    pub fn setup(&mut self, library_result: i32) -> i32 {
        self.observations.setup(library_result)
    }

    /// `shutdown` flag leg: clears initialization and load state.
    pub fn shutdown(&mut self) {
        self.observations.shutdown();
    }

    /// `close()`: shuts the services down.
    pub fn close(&mut self) {
        self.shutdown();
    }

    /// `loadMap`: the map must match the active guest world; the
    /// library/BSP load effects stay with the host (result input).
    pub fn load_map(&mut self, name: &str, result: i32) -> Result<i32, String> {
        self.observations.load_map(name, result)
    }

    /// `startedFrame`: invalidates every observation.
    pub fn started_frame(&mut self) {
        self.observations.started_frame();
    }

    /// Navigation syscall readiness.
    pub fn syscall_ready(&self, navigation_ready: bool) -> bool {
        self.observations.syscall_ready(navigation_ready)
    }

    /// `checkpoint()` observations leg.
    pub fn checkpoint(&self) -> Q3GuestBotsCheckpoint {
        self.observations.checkpoint()
    }

    /// `restore` observations + flags leg.
    pub fn restore(
        &mut self,
        observations: &[Q3GuestBotEntityInfo],
        initialized: bool,
        loaded: bool,
    ) -> Result<(), String> {
        self.observations
            .restore_full(observations, initialized, loaded)
    }

    /// Navigation `nextEntity` over the valid order.
    pub fn next_entity(&mut self, after: i32) -> i32 {
        self.observations.next_entity(after)
    }

    /// Entity `entityInfo` with the empty fallback.
    pub fn entity_info(&self, number: i32) -> Q3GuestBotEntityInfo {
        self.observations.entity_info(number)
    }

    pub fn entity_model_index(&self, number: i32) -> i32 {
        self.observations.entity_model_index(number)
    }

    pub fn entity_type(&self, number: i32) -> i32 {
        self.observations.entity_type(number)
    }

    pub fn entity_weapon(&self, number: i32) -> i32 {
        self.observations.entity_weapon(number)
    }

    /// Navigation `modelInfo`: the first matching inline observation
    /// plus the mover kind over the BSP classname cache. The inline
    /// check (records) and classname lookup (BSP) are the host seams.
    pub fn model_info(
        &mut self,
        model: i32,
        is_inline: &dyn Fn(i32) -> bool,
        classname: &dyn Fn(i32) -> String,
    ) -> Option<Q3GuestBotModelInfo> {
        let (entity, origin, bounds) = self.observations.entity_for_model(model, is_inline)?;
        let found = self.observations.model_classname(model, classname);
        Some(Q3GuestBotModelInfo {
            entity,
            origin,
            bounds,
            kind: mover_kind(found.as_str()).as_str(),
        })
    }
}

// ---------------------------------------------------------------------------
// Concrete host: `Q3GuestBots` binds the seams to real quake-bots
// backends (`BotLibrary`, `SourceBotNavigation`, `AasBspEntities`)
// over the mounted asset files, mirroring the TS constructor wiring.
// ---------------------------------------------------------------------------

/// Spatial seams behind the guest navigation host: the TS
/// `records`/`spatial` legs of `Q3GuestBotOptions` (`pointContents`,
/// `trace`, `modelBounds`).
pub struct Q3GuestBotSpatialSeams {
    pub point_contents: Rc<dyn Fn(Vec3) -> i32>,
    pub trace: Rc<dyn Fn(Vec3, Vec3, Option<Bounds>, i32, i32) -> Q3GuestBotTraceResult>,
    pub model_bounds: Rc<dyn Fn(i32) -> Bounds>,
}

/// Spatial trace leg result (`spatial.trace` in `guest-bots.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3GuestBotTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub entity_num: i32,
    pub contents: i32,
    pub surface_flags: i32,
    pub all_solid: bool,
    pub start_solid: bool,
    pub plane: BspPlane,
}

/// AAS solidity word (`all-solid`/`start-solid`/`clear`).
pub fn solidity_word(all_solid: bool, start_solid: bool) -> &'static str {
    if all_solid {
        "all-solid"
    } else if start_solid {
        "start-solid"
    } else {
        "clear"
    }
}

/// Guest navigation host: the `SourceBotNavigation` seams from
/// `guest-bots.ts` (pointContents/trace/modelBounds/entityModelIndex
/// from spatial+observations, time/move-states/prediction from the
/// library and the selected navigation), plus the `BotTravelHost`
/// travel seams (print/random/libvars/mover model info/travel
/// weapon) the travel controller reads.
#[derive(Clone)]
pub struct Q3GuestNavHost {
    pub library: Rc<RefCell<BotLibrary>>,
    pub observations: Rc<RefCell<Q3GuestBotObservations>>,
    pub spatial: Rc<Q3GuestBotSpatialSeams>,
    pub predict: Rc<dyn Fn(BotMovementPrediction) -> PredictedMovement>,
    pub print: Rc<dyn Fn(i32, &str)>,
    pub random: Rc<RefCell<dyn BotRandom>>,
    pub travel_weapon: Rc<dyn Fn(i32, TravelWeaponMode) -> Option<i32>>,
    pub bsp_entities: Rc<RefCell<AasBspEntities>>,
    pub is_inline: Rc<dyn Fn(i32) -> bool>,
}

/// Inert `BotActionHost` for the travel `BotActionBuffer` swap
/// placeholder (`Q3GuestBots::drive_travel`): it is never polled
/// because only the swapped-out live buffer is handed to travel.
struct InertTravelActionHost;

impl BotActionHost for InertTravelActionHost {
    fn client_command(&self, _client: usize, _command: &str) -> CallSteps<()> {
        CallSteps::done(())
    }
}

static INERT_TRAVEL_ACTION_HOST: InertTravelActionHost = InertTravelActionHost;

impl SourceBotNavigationHost for Q3GuestNavHost {
    fn time(&self) -> f64 {
        self.library.borrow().time()
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        (self.spatial.point_contents)(point)
    }

    fn model_bounds(&self, model: i32) -> Option<Bounds> {
        Some((self.spatial.model_bounds)(model))
    }

    fn entity_model_index(&self, entity: i32) -> i32 {
        self.observations.borrow().entity_model_index(entity)
    }

    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        hull: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> ServerTrace {
        let result = (self.spatial.trace)(start, end, hull, pass_entity, mask);
        ServerTrace {
            solidity: solidity_word(result.all_solid, result.start_solid),
            fraction: result.fraction,
            entity_num: result.entity_num,
            end: result.end,
        }
    }

    fn predict_client_movement(&self, query: BotMovementPrediction) -> PredictedMovement {
        (self.predict)(query)
    }

    fn move_states_sv_gravity(&self) -> Option<f32> {
        Some(
            self.library
                .borrow()
                .variables
                .borrow_mut()
                .value("sv_gravity", "800"),
        )
    }

    fn move_state(
        &self,
        handle: i32,
    ) -> Option<quake_bots::behavior::q3::movement_state::BotMoveState> {
        self.library.borrow().move_states.from_handle(handle)
    }
}

/// Travel libvar resolution: `BotTravelHost::lib_var` carries no
/// default, while the move-state store creates its libvars from
/// snake_case cvars (`BotMoveStateStore::setup`). Travel reads
/// camelCase names, so the host maps them onto the same cvars with
/// the same defaults; unknown names use the sibling default.
fn travel_libvar(name: &'static str) -> (&'static str, &'static str) {
    match name {
        "svMaxStep" => ("sv_step", "18"),
        "svMaxBarrier" => ("sv_maxbarrier", "32"),
        "svGravity" => ("sv_gravity", "800"),
        "rocketLauncherIndex" => ("weapindex_rocketlauncher", "5"),
        "bfgIndex" => ("weapindex_bfg10k", "9"),
        "grappleIndex" => ("weapindex_grapple", "10"),
        "missileEntityType" => ("entitytypemissile", "3"),
        "offhandGrapple" => ("offhandgrapple", "0"),
        "grappleOnCommand" => ("cmd_grappleon", "grappleon"),
        "grappleOffCommand" => ("cmd_grappleoff", "grappleoff"),
        _ => (name, "0"),
    }
}

impl BotTravelHost for Q3GuestNavHost {
    fn time(&self) -> f64 {
        self.library.borrow().time()
    }

    fn print(&self, severity: u8, text: &str) {
        (self.print)(severity as i32, text);
    }

    fn lib_var(&self, name: &'static str) -> f32 {
        let (cvar, default) = travel_libvar(name);
        self.library
            .borrow()
            .variables
            .borrow_mut()
            .value(cvar, default)
    }

    fn lib_var_str(&self, name: &'static str) -> String {
        let (cvar, default) = travel_libvar(name);
        self.library
            .borrow()
            .variables
            .borrow_mut()
            .string(cvar, default)
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        (self.spatial.point_contents)(point)
    }

    fn random_next(&self) -> i32 {
        self.random.borrow_mut().next_int() as i32
    }

    fn model_info(&self, model: i32) -> Option<BotTravelModel> {
        let is_inline = Rc::clone(&self.is_inline);
        let (entity, origin, bounds) = self
            .observations
            .borrow()
            .entity_for_model(model, &|number| is_inline(number))?;
        let bsp = self.bsp_entities.borrow();
        let classname = self
            .observations
            .borrow_mut()
            .model_classname(model, &|number| {
                Q3GuestBots::find_model_classname_owned(number, &bsp)
            });
        Some(BotTravelModel {
            entity,
            origin,
            bounds,
            kind: mover_kind(classname.as_str()).as_str(),
        })
    }

    fn next_entity(&self, after: i32) -> i32 {
        self.observations.borrow_mut().next_entity(after)
    }

    fn entity_type(&self, entity: i32) -> i32 {
        self.observations.borrow().entity_type(entity)
    }

    fn entity_weapon(&self, entity: i32) -> i32 {
        self.observations.borrow().entity_weapon(entity)
    }

    fn travel_weapon(&self, client: i32, mode: TravelWeaponMode) -> Option<i32> {
        (self.travel_weapon)(client, mode)
    }

    fn entity_model_index(&self, entity: i32) -> i32 {
        self.observations.borrow().entity_model_index(entity)
    }

    fn predict(&self, query: BotMovementPrediction) -> BotTravelPredictionResult {
        // The selected closure returns `PredictedMovement`
        // (end/stop_event/unstop) only; velocity/frames/end_area
        // are blocked on that signature (see `predict_movement`).
        // Input velocity passthrough follows the sibling test host.
        // The five consumed fields are carried through a minimal
        // `BotMovementProjectionResult` so the result is built by
        // `BotTravelPredictionResult::from_projection`; the remaining
        // projection fields are dropped by the projection.
        let prediction = (self.predict)(query);
        let projection = BotMovementProjectionResult {
            end: prediction.end,
            end_area: None,
            velocity: query.velocity,
            frames: 0,
            stop_event: prediction.stop_event,
            trajectory: Vec::new(),
            seconds: 0.0,
            grounded: query.on_ground,
            water_level: 0,
            trace: None,
            bounds: None,
        };
        BotTravelPredictionResult::from_projection(&projection)
    }

    fn server_trace(
        &self,
        start: Vec3,
        end: Vec3,
        hull: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> ServerTrace {
        SourceBotNavigationHost::trace(self, start, end, hull, pass_entity, mask)
    }
}

/// Concrete `Q3GuestBots` options: the TS `Q3GuestBotOptions` legs.
/// `assets` carries the mounted-asset provenance digest (the TS
/// `library.files.provenance()`; the Rust `files` seam is a bare
/// closure, so provenance travels as an explicit digest).
pub struct Q3GuestBotOptions {
    pub library: SourceBotLibraryOptions,
    pub selected: SelectedBotNavigation,
    pub spatial: Rc<Q3GuestBotSpatialSeams>,
    pub entities: String,
    pub map_name: String,
    pub assets: String,
    pub print: Rc<dyn Fn(i32, &str)>,
    pub allocate_client: Box<dyn FnMut() -> Result<i32, String>>,
    pub free_client: Box<dyn FnMut(i32) -> Result<(), String>>,
    pub snapshot_entity: Box<dyn FnMut(i32, i32) -> Result<i32, String>>,
    pub console_message: Box<dyn FnMut(i32) -> Option<String>>,
    pub user_command: Box<dyn FnMut(i32, &[u8]) -> Result<(), String>>,
    pub entity_view: Box<dyn Fn(i32) -> Option<Vec<u8>>>,
    pub is_inline: Rc<dyn Fn(i32) -> bool>,
}

/// Concrete `Q3GuestBots` host: owns the real `BotLibrary`,
/// `SourceBotNavigation`, `AasBspEntities` and the observation
/// kernel, mirroring `Q3GuestBots` in `guest-bots.ts`.
pub struct Q3GuestBots {
    library: Rc<RefCell<BotLibrary>>,
    bsp_entities: AasBspEntities,
    navigation: Rc<SourceBotNavigation<'static, Q3GuestNavHost>>,
    observations: Rc<RefCell<Q3GuestBotObservations>>,
    nav_host: Q3GuestNavHost,
    base_runtime: Rc<RefCell<quake_bots::navigation::runtime::NavigationRuntime<'static>>>,
    for_client:
        Rc<dyn Fn(i32) -> Rc<RefCell<quake_bots::navigation::runtime::NavigationRuntime<'static>>>>,
    crouched_bounds: Bounds,
    print: Rc<dyn Fn(i32, &str)>,
    entities: String,
    map_name: String,
    assets: String,
    spatial: Rc<Q3GuestBotSpatialSeams>,
    is_inline: Rc<dyn Fn(i32) -> bool>,
    allocate_client: Box<dyn FnMut() -> Result<i32, String>>,
    free_client: Box<dyn FnMut(i32) -> Result<(), String>>,
    snapshot_entity: Box<dyn FnMut(i32, i32) -> Result<i32, String>>,
    console_message: Box<dyn FnMut(i32) -> Option<String>>,
    user_command: Box<dyn FnMut(i32, &[u8]) -> Result<(), String>>,
    entity_view: Box<dyn Fn(i32) -> Option<Vec<u8>>>,
    matches: Rc<RefCell<HashMap<i32, quake_bots::behavior::library::chat::ChatMatch>>>,
}

impl Q3GuestBots {
    /// Mirrors the TS constructor wiring order: `BotLibrary`
    /// first, then `AasBspEntities`, then `SourceBotNavigation`.
    pub fn new(options: Q3GuestBotOptions) -> Self {
        let Q3GuestBotOptions {
            library: library_options,
            selected,
            spatial,
            entities,
            map_name,
            assets,
            print,
            allocate_client,
            free_client,
            snapshot_entity,
            console_message,
            user_command,
            entity_view,
            is_inline,
        } = options;
        let SelectedBotNavigation {
            runtime: base_runtime,
            for_client,
            crouched_bounds,
            predict_client_movement,
            travel_weapon,
        } = selected;
        // The library owns its random cell (`BotLibrary.random` is
        // private); clone the options handle so travel shares it.
        let random = Rc::clone(&library_options.random);
        let library = Rc::new(RefCell::new(BotLibrary::new(library_options)));
        let mut obs = Q3GuestBotObservations::new();
        obs.set_expected_map(map_name.clone());
        let observations = Rc::new(RefCell::new(obs));
        // Travel mover info reads a value-owned BSP copy, like the
        // navigation copy in `build_navigation`; reloaded with it.
        let mut host_bsp = AasBspEntities::new(Rc::clone(&print));
        host_bsp.load(&entities);
        let nav_host = Q3GuestNavHost {
            library: Rc::clone(&library),
            observations: Rc::clone(&observations),
            spatial: Rc::clone(&spatial),
            predict: Rc::clone(&predict_client_movement),
            print: Rc::clone(&print),
            random,
            travel_weapon,
            bsp_entities: Rc::new(RefCell::new(host_bsp)),
            is_inline: Rc::clone(&is_inline),
        };
        let mut this = Self {
            library,
            bsp_entities: AasBspEntities::new(Rc::clone(&print)),
            navigation: Rc::new(SourceBotNavigation::new(
                nav_host.clone(),
                Rc::clone(&base_runtime),
                Rc::clone(&for_client),
                AasBspEntities::new(Rc::clone(&print)),
                crouched_bounds,
            )),
            observations,
            nav_host,
            base_runtime,
            for_client,
            crouched_bounds,
            print,
            entities,
            map_name,
            assets,
            spatial,
            is_inline,
            allocate_client,
            free_client,
            snapshot_entity,
            console_message,
            user_command,
            entity_view,
            matches: Rc::new(RefCell::new(HashMap::new())),
        };
        this.navigation = this.build_navigation();
        this
    }

    /// Fresh `SourceBotNavigation` over a BSP copy loaded from
    /// the active entity text (TS reloads the shared `bspEntities`
    /// in `loadMap`; the value-owned copy is rebuilt to match).
    /// `modelInfo` (`guest-bots.ts` navigation seam): the first
    /// matching inline observation plus the mover kind from its
    /// BSP classname. The Rust navigation host trait carries no
    /// `modelInfo` seam, so the host resolves it here.
    pub fn model_info(&mut self, model: i32) -> Option<Q3GuestBotModelInfo> {
        let is_inline = Rc::clone(&self.is_inline);
        let (entity, origin, bounds) = self
            .observations
            .borrow()
            .entity_for_model(model, &|number| is_inline(number))?;
        let bsp = &self.bsp_entities;
        let classname = self
            .observations
            .borrow_mut()
            .model_classname(model, &|model| Self::find_model_classname_owned(model, bsp));
        Some(Q3GuestBotModelInfo {
            entity,
            origin,
            bounds,
            kind: mover_kind(&classname).as_str(),
        })
    }

    /// Owned-entities `findModelClassname`: walk `next_entity(0)`
    /// until a BSP entity whose `model` value is `*<model>`.
    fn find_model_classname_owned(model: i32, bsp: &AasBspEntities) -> String {
        let read = |entity: i32, key: &str| {
            let mut buffer = vec![0u8; 128];
            if !bsp.value(entity, &BspKey::Text(key), &mut buffer) {
                return None;
            }
            let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(128);
            Some(
                buffer[..end]
                    .iter()
                    .map(|byte| *byte as char)
                    .collect::<String>(),
            )
        };
        let mut entity = bsp.next_entity(0);
        let expected = format!("*{model}");
        while entity != 0 {
            if read(entity, "model").as_deref() == Some(expected.as_str()) {
                return read(entity, "classname").unwrap_or_default();
            }
            entity = bsp.next_entity(entity);
        }
        String::new()
    }

    fn build_navigation(&self) -> Rc<SourceBotNavigation<'static, Q3GuestNavHost>> {
        let mut bsp = AasBspEntities::new(Rc::clone(&self.print));
        bsp.load(&self.entities);
        Rc::new(SourceBotNavigation::new(
            self.nav_host.clone(),
            Rc::clone(&self.base_runtime),
            Rc::clone(&self.for_client),
            bsp,
            self.crouched_bounds,
        ))
    }

    /// `AAS_UpdateEntity` over a decoded 112-byte guest record
    /// (mirrors `readQvmBotEntityState(call.guest.view(pointer, 112))`).
    fn update_entity_state(
        &mut self,
        number: i32,
        state: Option<Q3GuestBotEntityState>,
    ) -> Result<i32, String> {
        let time = self.library.borrow().time() as f32;
        let spatial = Rc::clone(&self.spatial);
        let bounds = move |model: i32| (spatial.model_bounds)(model);
        Ok(self
            .observations
            .borrow_mut()
            .update_entity_code(number, state, &bounds, time))
    }

    fn library_time(&self) -> f32 {
        self.library.borrow().time() as f32
    }

    /// Drives one travel step (`moveToGoal`/`moveInDirection`)
    /// through `SourceBotTravel` over the live navigation. The
    /// action buffer lives inside the library
    /// `RefCell`, which travel host methods also borrow, so the
    /// live buffer is swapped out for an inert placeholder for
    /// the call and swapped back afterward (a drop guard restores
    /// it across travel panics).
    fn drive_travel<R>(
        &mut self,
        run: impl FnOnce(
            &Rc<SourceBotNavigation<'static, Q3GuestNavHost>>,
            &mut SourceBotTravel<'static, Q3GuestNavHost>,
            &mut BotActionBuffer<'static>,
        ) -> R,
    ) -> R {
        struct ActionsGuard {
            library: Rc<RefCell<BotLibrary>>,
            actions: Option<BotActionBuffer<'static>>,
        }

        impl Drop for ActionsGuard {
            fn drop(&mut self) {
                if let Some(actions) = self.actions.take() {
                    // The placeholder left behind in the library is
                    // dropped; it is never polled while resident.
                    drop(std::mem::replace(
                        &mut self.library.borrow_mut().actions,
                        actions,
                    ));
                }
            }
        }

        let placeholder = BotActionBuffer::new(
            None,
            &INERT_TRAVEL_ACTION_HOST,
            BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            }),
        );
        let actions = {
            let mut library = self.library.borrow_mut();
            std::mem::replace(&mut library.actions, placeholder)
        };
        let navigation = Rc::clone(&self.navigation);
        let mut travel = SourceBotTravel::new(self.nav_host.clone(), Rc::clone(&self.navigation));
        let mut guard = ActionsGuard {
            library: Rc::clone(&self.library),
            actions: Some(actions),
        };
        let actions = guard.actions.as_mut().expect("travel actions");
        run(&navigation, &mut travel, actions)
    }
}

impl quake_guest::qvm_bot_syscalls::BotLibraryServices for Q3GuestBots {
    fn setup(&mut self) -> Result<i32, String> {
        let result = self.library.borrow_mut().setup();
        self.observations
            .borrow_mut()
            .set_initialized(result == BLERR_OK);
        Ok(result)
    }

    fn shutdown(&mut self) -> Result<i32, String> {
        let result = self.library.borrow_mut().shutdown();
        self.observations.borrow_mut().shutdown();
        Ok(result)
    }

    fn load_map(&mut self, name: &str) -> Result<i32, String> {
        if name != self.map_name {
            return Err(format!(
                "Bot map {name} does not match active guest world {}",
                self.map_name
            ));
        }
        self.bsp_entities.load(&self.entities);
        self.nav_host.bsp_entities.borrow_mut().load(&self.entities);
        self.navigation = self.build_navigation();
        // TS clears observations before the goals map, then sets
        // `loaded` from the library result (`restore` with an empty
        // snapshot is the clear-only leg; flags follow below).
        self.observations.borrow_mut().restore(&[])?;
        let world = self.goal_world();
        let result = self.library.borrow_mut().load_map(&world);
        let initialized = self.observations.borrow().initialized();
        self.observations
            .borrow_mut()
            .restore_flags(initialized, result == BLERR_OK);
        Ok(result)
    }

    fn update_entity(&mut self, number: i32, pointer: i32) -> Result<i32, String> {
        if pointer == 0 {
            return self.update_entity_state(number, None);
        }
        let Some(raw) = (self.entity_view)(pointer) else {
            return Err(format!(
                "QVM bot entity record requires a nonnull pointer {pointer}"
            ));
        };
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_entity_state(&raw)?;
        self.update_entity_state(
            number,
            Some(Q3GuestBotEntityState::from_bot_entity_state(decoded)),
        )
    }

    fn snapshot_entity(&mut self, client: i32, sequence: i32) -> Result<i32, String> {
        (self.snapshot_entity)(client, sequence)
    }

    fn console_message(&mut self, client: i32) -> Option<String> {
        (self.console_message)(client)
    }

    fn user_command(&mut self, client: i32, raw_bytes: &[u8]) -> Result<(), String> {
        (self.user_command)(client, raw_bytes)
    }

    fn allocate_client(&mut self) -> Result<i32, String> {
        (self.allocate_client)()
    }

    fn free_client(&mut self, client: i32) -> Result<(), String> {
        (self.free_client)(client)
    }

    fn started_frame(&mut self) {
        self.observations.borrow_mut().started_frame();
    }
}

/// guest record vector → physics vector.
fn guest_vec3(value: quake_guest::qvm_bot_records::Vec3) -> Vec3 {
    vec3(value.x, value.y, value.z)
}

/// physics vector → guest record vector.
fn record_vec3(value: Vec3) -> quake_guest::qvm_bot_records::Vec3 {
    quake_guest::qvm_bot_records::Vec3 {
        x: value.x,
        y: value.y,
        z: value.z,
    }
}

/// guest record goal → botlib goal (fieldwise, same layout).
fn record_goal(
    goal: quake_guest::qvm_bot_records::BotGoal,
) -> quake_bots::behavior::library::goals::BotGoal {
    quake_bots::behavior::library::goals::BotGoal {
        origin: guest_vec3(goal.origin),
        area: goal.area,
        mins: guest_vec3(goal.mins),
        maxs: guest_vec3(goal.maxs),
        entity: goal.entity,
        number: goal.number,
        flags: goal.flags,
        item_info: goal.item_info,
    }
}

/// botlib goal → guest record goal.
fn bot_goal(
    goal: quake_bots::behavior::library::goals::BotGoal,
) -> quake_guest::qvm_bot_records::BotGoal {
    quake_guest::qvm_bot_records::BotGoal {
        origin: record_vec3(goal.origin),
        area: goal.area,
        mins: record_vec3(goal.mins),
        maxs: record_vec3(goal.maxs),
        entity: goal.entity,
        number: goal.number,
        flags: goal.flags,
        item_info: goal.item_info,
    }
}

/// Concrete botlib backend: the TS `BotLibrary` object
/// (`services.library`) over the mounted asset files. A wrapper
/// shares the host's library handle so the syscall dispatcher can
/// hold `&mut` services and `&mut` backend independently.
pub struct Q3GuestBotBackend {
    library: Rc<RefCell<BotLibrary>>,
    matches: Rc<RefCell<HashMap<i32, quake_bots::behavior::library::chat::ChatMatch>>>,
}

impl quake_guest::qvm_bot_syscalls::BotLibraryBackend for Q3GuestBotBackend {
    // -- libvars / globals -------------------------------------------------
    fn libvar_set(&mut self, name: &str, value: &str) {
        self.library
            .borrow()
            .variables
            .borrow_mut()
            .set(name, value);
    }

    fn libvar_get(&self, name: &str) -> String {
        self.library.borrow().variables.borrow().get_string(name)
    }

    fn add_global_define(&mut self, text: &str) -> i32 {
        // `Number(library.globals.add(text))`: boolean success as 1/0.
        self.library
            .borrow_mut()
            .sources
            .borrow_mut()
            .globals_mut()
            .add(text) as i32
    }

    fn start_frame(&mut self, time: f32) -> i32 {
        self.library.borrow_mut().start_frame(time as f64)
    }

    // -- entity actions (ea_) ----------------------------------------------
    fn ea_say(&mut self, client: i32, text: &str) {
        self.library.borrow_mut().actions.say(client as usize, text);
    }

    fn ea_say_team(&mut self, client: i32, text: &str) {
        self.library
            .borrow_mut()
            .actions
            .say_team(client as usize, text);
    }

    fn ea_command(&mut self, client: i32, text: &str) {
        self.library
            .borrow_mut()
            .actions
            .command(client as usize, text);
    }

    fn ea_action(&mut self, client: i32, action: i32) {
        self.library
            .borrow_mut()
            .actions
            .action(client as usize, action);
    }

    fn ea_gesture(&mut self, client: i32) {
        self.library.borrow_mut().actions.gesture(client as usize);
    }

    fn ea_talk(&mut self, client: i32) {
        self.library.borrow_mut().actions.talk(client as usize);
    }

    fn ea_attack(&mut self, client: i32) {
        self.library.borrow_mut().actions.attack(client as usize);
    }

    fn ea_use(&mut self, client: i32) {
        self.library.borrow_mut().actions.use_flag(client as usize);
    }

    fn ea_respawn(&mut self, client: i32) {
        self.library.borrow_mut().actions.respawn(client as usize);
    }

    fn ea_crouch(&mut self, client: i32) {
        self.library.borrow_mut().actions.crouch(client as usize);
    }

    fn ea_move_up(&mut self, client: i32) {
        self.library.borrow_mut().actions.move_up(client as usize);
    }

    fn ea_move_down(&mut self, client: i32) {
        self.library.borrow_mut().actions.move_down(client as usize);
    }

    fn ea_move_forward(&mut self, client: i32) {
        self.library
            .borrow_mut()
            .actions
            .move_forward(client as usize);
    }

    fn ea_move_back(&mut self, client: i32) {
        self.library.borrow_mut().actions.move_back(client as usize);
    }

    fn ea_move_left(&mut self, client: i32) {
        self.library.borrow_mut().actions.move_left(client as usize);
    }

    fn ea_move_right(&mut self, client: i32) {
        self.library
            .borrow_mut()
            .actions
            .move_right(client as usize);
    }

    fn ea_select_weapon(&mut self, client: i32, weapon: i32) {
        self.library
            .borrow_mut()
            .actions
            .select_weapon(client as usize, weapon);
    }

    fn ea_jump(&mut self, client: i32) {
        self.library.borrow_mut().actions.jump(client as usize);
    }

    fn ea_delayed_jump(&mut self, client: i32) {
        self.library
            .borrow_mut()
            .actions
            .delayed_jump(client as usize);
    }

    fn ea_move(&mut self, client: i32, target: quake_guest::qvm_bot_records::Vec3, speed: f32) {
        self.library
            .borrow_mut()
            .actions
            .r#move(client as usize, guest_vec3(target), speed);
    }

    fn ea_view(&mut self, client: i32, target: quake_guest::qvm_bot_records::Vec3) {
        self.library
            .borrow_mut()
            .actions
            .view(client as usize, guest_vec3(target));
    }

    fn ea_end_regular(&mut self, client: i32, time: f32) {
        self.library
            .borrow_mut()
            .actions
            .end_regular(client as usize, time);
    }

    fn ea_get_input(&self, client: i32, time: f32) -> [u8; 40] {
        let bytes = self
            .library
            .borrow_mut()
            .actions
            .get_input_bytes(client as usize, time);
        let mut out = [0u8; 40];
        let len = bytes.len().min(40);
        out[..len].copy_from_slice(&bytes[..len]);
        out
    }

    fn ea_reset_input(&mut self, client: i32) {
        self.library
            .borrow_mut()
            .actions
            .reset_input(client as usize);
    }

    // -- character AI -------------------------------------------------------
    fn character_load(&mut self, name: &str, scale: f32) -> i32 {
        self.library
            .borrow_mut()
            .characters
            .load(name, scale as f64)
            .map(|handle| handle as i32)
            .unwrap_or(-1)
    }

    fn character_free(&mut self, handle: i32) {
        self.library.borrow_mut().characters.free(handle as usize);
    }

    fn character_float(&self, handle: i32, index: i32) -> f32 {
        self.library
            .borrow_mut()
            .characters
            .float(handle as usize, index as usize) as f32
    }

    fn character_bounded_float(&self, handle: i32, index: i32, lo: f32, hi: f32) -> f32 {
        self.library.borrow_mut().characters.bounded_float(
            handle as usize,
            index as usize,
            lo as f64,
            hi as f64,
        ) as f32
    }

    fn character_integer(&self, handle: i32, index: i32) -> i32 {
        self.library
            .borrow_mut()
            .characters
            .integer(handle as usize, index as usize)
    }

    fn character_bounded_integer(&self, handle: i32, index: i32, lo: i32, hi: i32) -> i32 {
        self.library.borrow_mut().characters.bounded_integer(
            handle as usize,
            index as usize,
            lo as f64,
            hi as f64,
        )
    }

    fn character_string(&self, handle: i32, index: i32) -> String {
        self.library
            .borrow_mut()
            .characters
            .string(handle as usize, index as usize)
    }

    // -- chat ---------------------------------------------------------------
    fn chat_allocate(&mut self) -> i32 {
        self.library.borrow_mut().chat.allocate() as i32
    }

    fn chat_free(&mut self, handle: i32) {
        self.library.borrow_mut().chat.free(handle as usize);
    }

    fn chat_queue_console(&mut self, handle: i32, message_type: i32, text: &str) {
        self.library.borrow_mut().chat.queue_console_message(
            handle as usize,
            message_type,
            &guest_chat_text(text),
        );
    }

    fn chat_remove_console(&mut self, handle: i32, client: i32) {
        self.library
            .borrow_mut()
            .chat
            .remove_console_message(handle as usize, client);
    }

    fn chat_num_console(&self, handle: i32) -> i32 {
        self.library
            .borrow_mut()
            .chat
            .num_console_messages(handle as usize)
    }

    fn chat_next_console(&self, handle: i32) -> Option<quake_guest::qvm_bot_syscalls::ChatMessage> {
        self.library
            .borrow_mut()
            .chat
            .next_console_message(handle as usize)
            .map(|message| quake_guest::qvm_bot_syscalls::ChatMessage {
                handle: message.handle,
                time: message.time,
                message_type: message.type_,
                message: message.message,
            })
    }

    fn chat_initial(
        &mut self,
        handle: i32,
        name: Option<String>,
        chats: i32,
        variables: [Option<String>; 8],
    ) {
        let name_source = name.as_deref().map(guest_chat_text);
        let variable_sources: [Option<quake_bots::behavior::library::chat_data::ChatTextSource<'_>>;
            8] = std::array::from_fn(|index| variables[index].as_deref().map(guest_chat_text));
        self.library.borrow_mut().chat.initial_chat(
            handle as usize,
            name_source.as_ref(),
            chats as u32,
            variable_sources,
        );
    }

    fn chat_reply(
        &mut self,
        handle: i32,
        text: &str,
        a: i32,
        b: i32,
        variables: [Option<String>; 8],
    ) -> bool {
        let variable_sources: [Option<quake_bots::behavior::library::chat_data::ChatTextSource<'_>>;
            8] = std::array::from_fn(|index| variables[index].as_deref().map(guest_chat_text));
        self.library.borrow_mut().chat.reply_chat(
            handle as usize,
            &guest_chat_text(text),
            a as u32,
            b as u32,
            variable_sources,
        )
    }

    fn chat_num_initial(&self, handle: i32, name: Option<String>) -> i32 {
        let name_source = name.as_deref().map(guest_chat_text);
        self.library
            .borrow_mut()
            .chat
            .num_initial_chats(handle as usize, name_source.as_ref())
    }

    fn chat_length(&self, handle: i32) -> i32 {
        self.library.borrow_mut().chat.chat_length(handle as usize) as i32
    }

    fn chat_enter(&mut self, handle: i32, a: i32, b: i32) {
        self.library
            .borrow_mut()
            .chat
            .enter_chat(handle as usize, a, b, None);
    }

    fn chat_write_message(&mut self, handle: i32) -> String {
        self.library
            .borrow_mut()
            .chat
            .get_chat_message(handle as usize, 256)
    }

    fn chat_load_file(&mut self, handle: i32, name: &str, text: &str) -> bool {
        self.library.borrow_mut().chat.load_chat_file(
            handle as usize,
            &guest_chat_text(name),
            &guest_chat_text(text),
        )
    }

    fn chat_set_gender(&mut self, handle: i32, gender: i32) {
        self.library
            .borrow_mut()
            .chat
            .set_gender(handle as usize, gender);
    }

    fn chat_set_name(&mut self, handle: i32, name: &str, client: i32) {
        self.library.borrow_mut().chat.set_name(
            handle as usize,
            &guest_chat_text(name),
            if client > 0 { Some(client) } else { None },
        );
    }

    fn chat_begin_critical(&self) {
        // The Rust chat store is single-threaded behind `RefCell`;
        // the TS critical-section bracketing has no counterpart.
    }

    fn chat_match(&self, handle: i32, name: &str, a: i32) -> Option<(i32, [i8; 8], [i32; 8])> {
        use quake_bots::behavior::library::chat::ChatCapture;
        let found = self.library.borrow_mut().chat.find_match(name, a as u32);
        let found = found?;
        let kind = found.type_;
        let mut offsets = [0i8; 8];
        let mut lengths = [0i32; 8];
        for index in 0..8 {
            match found.variables[index] {
                ChatCapture::Present { offset, length } => {
                    offsets[index] = offset as i8;
                    lengths[index] = length;
                }
                ChatCapture::Absent => {}
            }
        }
        self.matches.borrow_mut().insert(handle, found);
        Some((kind, offsets, lengths))
    }

    fn chat_match_variable(&self, handle: i32, index: i32) -> (i8, i32) {
        use quake_bots::behavior::library::chat::ChatCapture;
        let matches = self.matches.borrow();
        let Some(found) = matches.get(&handle) else {
            return (0, 0);
        };
        let Ok(index) = usize::try_from(index) else {
            return (0, 0);
        };
        match found.variables.get(index).copied() {
            Some(ChatCapture::Present { offset, length }) => (offset as i8, length),
            _ => (0, 0),
        }
    }

    // -- goals --------------------------------------------------------------
    fn goal_allocate(&mut self, handle: i32) -> i32 {
        self.library.borrow_mut().goals.alloc_goal_state(handle)
    }

    fn goal_free(&mut self, handle: i32) {
        self.library.borrow_mut().goals.free_goal_state(handle);
    }

    fn goal_reset(&mut self, handle: i32) {
        self.library.borrow_mut().goals.reset_goal_state(handle);
    }

    fn goal_reset_avoid(&mut self, handle: i32) {
        self.library.borrow_mut().goals.reset_avoid_goals(handle);
    }

    fn goal_push(&mut self, handle: i32, goal_bytes: &[u8]) -> Result<(), String> {
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_goal(goal_bytes)?;
        self.library
            .borrow_mut()
            .goals
            .push_goal(handle, record_goal(decoded));
        Ok(())
    }

    fn goal_pop(&mut self, handle: i32) {
        self.library.borrow_mut().goals.pop_goal(handle);
    }

    fn goal_empty(&mut self, handle: i32) {
        self.library.borrow_mut().goals.empty_goal_stack(handle);
    }

    fn goal_top_bytes(&self, handle: i32) -> Option<Vec<u8>> {
        self.library.borrow_mut().goals.get_top_goal_bytes(handle)
    }

    fn goal_second_bytes(&self, handle: i32) -> Option<Vec<u8>> {
        self.library
            .borrow_mut()
            .goals
            .get_second_goal_bytes(handle)
    }

    fn goal_name(&self, handle: i32) -> String {
        self.library.borrow_mut().goals.goal_name(handle)
    }

    fn goal_avoid_time(&self, handle: i32, goal_index: i32) -> f32 {
        self.library
            .borrow_mut()
            .goals
            .avoid_goal_time(handle, goal_index) as f32
    }

    fn goal_set_avoid_time(&mut self, handle: i32, goal_index: i32, time: f32) {
        self.library
            .borrow_mut()
            .goals
            .set_avoid_goal_time(handle, goal_index, time as f64);
    }

    fn goal_remove_avoid(&mut self, handle: i32, goal_index: i32) {
        self.library
            .borrow_mut()
            .goals
            .remove_from_avoid_goals(handle, goal_index);
    }

    fn goal_load_weights(&mut self, handle: i32, name: &str) -> i32 {
        self.library
            .borrow_mut()
            .goals
            .load_item_weights(handle, name)
    }

    fn goal_free_weights(&mut self, handle: i32) {
        self.library.borrow_mut().goals.free_item_weights(handle);
    }

    fn goal_choose_ltg(
        &self,
        handle: i32,
        origin: quake_guest::qvm_bot_records::Vec3,
        inventory: &[i32],
        a: i32,
    ) -> bool {
        self.library.borrow_mut().goals.choose_ltg_item(
            handle,
            guest_vec3(origin),
            &quake_bots::behavior::library::weights::WeightInventory::List(inventory),
            a,
        )
    }

    fn goal_choose_nbg(
        &self,
        handle: i32,
        origin: quake_guest::qvm_bot_records::Vec3,
        inventory: &[i32],
        a: i32,
        goal: Option<quake_guest::qvm_bot_records::BotGoal>,
        time: f32,
    ) -> bool {
        self.library.borrow_mut().goals.choose_nbg_item(
            handle,
            guest_vec3(origin),
            &quake_bots::behavior::library::weights::WeightInventory::List(inventory),
            a,
            goal.map(record_goal),
            time as f64,
        )
    }

    fn goal_item_in_vis(
        &self,
        handle: i32,
        a: quake_guest::qvm_bot_records::Vec3,
        b: quake_guest::qvm_bot_records::Vec3,
        goal: quake_guest::qvm_bot_records::BotGoal,
    ) -> bool {
        self.library
            .borrow_mut()
            .goals
            .item_goal_in_vis_but_not_visible(
                handle,
                guest_vec3(a),
                guest_vec3(b),
                record_goal(goal),
            )
    }

    fn goal_get_level_item(
        &self,
        handle: i32,
        name: &str,
        fields: &str,
    ) -> Option<(quake_guest::qvm_bot_records::BotGoal, String)> {
        use quake_bots::behavior::library::goals::GoalNameQuery;
        self.library
            .borrow_mut()
            .goals
            .get_level_item_goal(handle, &GoalNameQuery::Text(name), None)
            .map(|found| (bot_goal(found), fields.to_string()))
    }

    fn goal_get_map_location(
        &self,
        name: &str,
        _fields: &str,
    ) -> Option<quake_guest::qvm_bot_records::BotGoal> {
        use quake_bots::behavior::library::goals::GoalNameQuery;
        self.library
            .borrow_mut()
            .goals
            .get_map_location_goal(&GoalNameQuery::Text(name), None)
            .map(bot_goal)
    }

    fn goal_init_level_items(&mut self) {
        self.library.borrow_mut().goals.init_level_items(None);
    }

    fn goal_update_entity_items(&mut self) {
        self.library.borrow_mut().goals.update_entity_items();
    }

    fn goal_dump_avoid(&mut self, handle: i32) {
        self.library.borrow_mut().goals.dump_avoid_goals(handle);
    }

    fn goal_dump_stack(&mut self, handle: i32) {
        self.library.borrow_mut().goals.dump_goal_stack(handle);
    }

    fn goal_interbreed(&mut self, a: i32, b: i32, c: i32) {
        self.library
            .borrow_mut()
            .goals
            .interbreed_goal_fuzzy_logic(a, b, c);
    }

    fn goal_mutate(&mut self, handle: i32, _rate: f32) {
        // The Rust port evolves with the goal config's stored
        // state; the syscall-side rate rides with the config.
        self.library
            .borrow_mut()
            .goals
            .mutate_goal_fuzzy_logic(handle);
    }

    fn goal_save_fuzzy(&mut self, handle: i32, _name: &str) {
        // The Rust port resolves the goal state only.
        self.library
            .borrow_mut()
            .goals
            .save_goal_fuzzy_logic(handle);
    }

    fn goal_level_item_goal(
        &self,
        _handle: i32,
        _name: &str,
        _fields: &str,
    ) -> Option<(quake_guest::qvm_bot_records::BotGoal, String)> {
        // Dead path: the dispatch has no caller for this backend
        // method (`goal_get_level_item` covers the level-item reads).
        None
    }

    fn goal_camp_spot(
        &self,
        client: i32,
        goal_bytes: &[u8],
    ) -> Option<(quake_guest::qvm_bot_records::BotGoal, i32)> {
        let _ = client;
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_goal(goal_bytes).ok()?;
        let prior = record_goal(decoded);
        let index = prior.number;
        self.library
            .borrow_mut()
            .goals
            .get_next_camp_spot_goal(index, Some(prior))
            .map(|(next, found)| (bot_goal(found), next))
    }

    // -- weapons ------------------------------------------------------------
    fn weapon_allocate(&mut self) -> i32 {
        self.library.borrow_mut().weapons.allocate_state() as i32
    }

    fn weapon_free(&mut self, handle: i32) {
        self.library
            .borrow_mut()
            .weapons
            .free_state(handle as usize);
    }

    fn weapon_reset(&mut self, handle: i32) {
        self.library
            .borrow_mut()
            .weapons
            .reset_state(handle as usize);
    }

    fn weapon_load_weights(&mut self, handle: i32, name: &str) -> i32 {
        self.library
            .borrow_mut()
            .weapons
            .load_weights(handle as usize, name) as i32
    }

    fn weapon_choose_best(&mut self, handle: i32, inventory: &[i32]) -> i32 {
        self.library.borrow_mut().weapons.choose_best_fight_weapon(
            handle as usize,
            &quake_bots::behavior::library::weights::WeightInventory::List(inventory),
        )
    }

    fn weapon_info_bytes(&self, handle: i32, weapon: i32) -> Option<Vec<u8>> {
        self.library
            .borrow_mut()
            .weapons
            .weapon_info_bytes(handle as usize, weapon)
    }

    fn weapon_get_level_item(&self, _handle: i32, _name: &str) -> Option<(Vec<u8>, i32)> {
        // Dead path: the dispatch has no caller for this backend
        // method (`goal_get_level_item` covers the level-item reads).
        None
    }

    // -- sources / genetics --------------------------------------------------
    fn source_load(&mut self, name: &str) -> i32 {
        self.library
            .borrow_mut()
            .sources
            .borrow_mut()
            .load_source_handle(name) as i32
    }

    fn source_free(&mut self, handle: i32) -> bool {
        self.library
            .borrow_mut()
            .sources
            .borrow_mut()
            .free_source_handle(handle as usize)
    }

    fn source_read_token(&self, handle: i32) -> Option<(i32, Vec<u8>)> {
        let memory = self
            .library
            .borrow()
            .sources
            .borrow_mut()
            .read_token_handle(handle as usize)?;
        let mut token = quake_bots::legacy_script::token_memory::SourceTokenMemory::new_zero();
        token.write_record(&memory);
        Some((1, token.bytes().to_vec()))
    }

    fn source_file_line(&self, handle: i32) -> Option<(String, i32)> {
        self.library
            .borrow()
            .sources
            .borrow_mut()
            .source_file_and_line(handle as usize)
    }

    fn genetic_selection(&mut self, count: i32, ranks: &[f32]) -> (i32, String) {
        use quake_bots::behavior::library::genetic::{GeneticInput, GeneticSelectionResult};
        let count = count.max(0) as usize;
        let result = self
            .library
            .borrow_mut()
            .genetic_selection(&GeneticInput::Request {
                count,
                rank: &|index| ranks[index] as f64,
                write: &|_, _| {},
            });
        // The QVM backend carries a single (selected, target) pair;
        // the library's three writes (parent1, parent2, child) are
        // lossy by the trait shape. Surface the first parent.
        match result {
            GeneticSelectionResult::Selected { parent1, .. } => {
                (parent1 as i32, "parent1".to_string())
            }
            GeneticSelectionResult::Error { .. } => (0, String::new()),
        }
    }

    fn legacy_action_flags(&self, flags: i32) -> i32 {
        quake_guest::qvm_bot_syscalls::legacy_action_flags(flags)
    }

    fn legacy_use_item(&mut self, client: i32, name: &str) {
        self.library
            .borrow_mut()
            .actions
            .use_item(client as usize, name);
    }

    fn legacy_drop_item(&mut self, client: i32, name: &str) {
        self.library
            .borrow_mut()
            .actions
            .drop_item(client as usize, name);
    }

    fn legacy_use_inventory(&mut self, client: i32, name: &str) {
        self.library
            .borrow_mut()
            .actions
            .use_inventory(client as usize, name);
    }

    fn legacy_drop_inventory(&mut self, client: i32, name: &str) {
        self.library
            .borrow_mut()
            .actions
            .drop_inventory(client as usize, name);
    }
}

impl quake_guest::qvm_bot_syscalls::BotNavigationServices for Q3GuestBots {
    fn time(&self) -> f32 {
        self.library_time()
    }

    fn initialized(&self) -> bool {
        let ready = self.navigation.ready();
        self.observations.borrow().syscall_ready(ready)
    }

    fn entity_info(&self, number: i32) -> Option<quake_guest::qvm_bot_records::AasEntityInfo> {
        let info = self.observations.borrow().entity_info(number);
        Some(quake_guest::qvm_bot_records::AasEntityInfo {
            state: info.state.to_bot_entity_state(),
            valid: info.valid,
            number: info.number,
            last_visible_origin: record_vec3(info.last_visible_origin),
            last_update_time: info.last_update_time,
            update_interval: info.update_interval,
        })
    }

    fn bbox_areas(
        &self,
        min: quake_guest::qvm_bot_records::Vec3,
        max: quake_guest::qvm_bot_records::Vec3,
    ) -> Vec<i32> {
        self.navigation.bbox_areas(Bounds {
            min: guest_vec3(min),
            max: guest_vec3(max),
        })
    }

    fn area_enabled(&mut self, area: i32, enabled: Option<bool>) -> i32 {
        if let Some(on) = enabled {
            self.navigation.set_area_enabled(area, on);
        }
        1
    }

    fn area_info(&self, area: i32) -> quake_guest::qvm_bot_syscalls::AreaInfo {
        let info = self.navigation.area(area);
        // Per-node bounds and the base enable state mirror the
        // navigation's node table (`navigation.area` exposes only
        // the contents/flags/presence/cluster leg).
        let runtime = self.navigation.graph_rc();
        let runtime = runtime.borrow();
        let offset = if runtime.graph_asset().is_some() {
            0
        } else {
            1
        };
        let node_id = (area - offset).max(0) as u32;
        let node = runtime.node(node_id);
        let (min, max, center, base_enabled) = match node {
            Some(node) => (
                node.bounds.min,
                node.bounds.max,
                node.origin,
                !(matches!(
                    node.source,
                    quake_bots::navigation::NavigationSource::Aas { .. }
                ) && node.flags & 8 != 0),
            ),
            None => (
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                true,
            ),
        };
        quake_guest::qvm_bot_syscalls::AreaInfo {
            contents: info.contents,
            flags: info.flags,
            presence_type: info.presence_type,
            cluster: info.cluster,
            base_flags: info.flags,
            base_enabled,
            min: record_vec3(min),
            max: record_vec3(max),
            center: record_vec3(center),
        }
    }

    fn presence_bounds(
        &self,
        presence: i32,
    ) -> (
        quake_guest::qvm_bot_records::Vec3,
        quake_guest::qvm_bot_records::Vec3,
    ) {
        let bounds = self.navigation.presence_bounds(presence);
        (record_vec3(bounds.min), record_vec3(bounds.max))
    }

    fn point_area(&self, point: quake_guest::qvm_bot_records::Vec3) -> i32 {
        self.navigation.point_area(guest_vec3(point))
    }

    fn trace_areas(
        &self,
        from: quake_guest::qvm_bot_records::Vec3,
        to: quake_guest::qvm_bot_records::Vec3,
        count: i32,
    ) -> Vec<(i32, quake_guest::qvm_bot_records::Vec3)> {
        self.navigation
            .trace_areas(guest_vec3(from), guest_vec3(to), count.max(0) as i64)
            .into_iter()
            .map(|(area, point)| (area, record_vec3(point)))
            .collect()
    }

    fn point_contents(&self, point: quake_guest::qvm_bot_records::Vec3) -> i32 {
        (self.spatial.point_contents)(guest_vec3(point))
    }

    fn next_entity(&self, start: i32) -> i32 {
        self.observations.borrow_mut().next_entity(start)
    }

    fn epair_value(&self, entity: i32, key: &str) -> Option<(String, i32)> {
        let mut buffer = [0u8; 1024];
        let found = self
            .bsp_entities
            .value(entity, &BspKey::Text(key), &mut buffer);
        let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(1024);
        let text = buffer[..end]
            .iter()
            .map(|byte| *byte as char)
            .collect::<String>();
        Some((text.clone(), if found { text.len() as i32 } else { 0 }))
    }

    fn epair_vector(&self, entity: i32, key: &str) -> Option<quake_guest::qvm_bot_records::Vec3> {
        let result = self.bsp_entities.vector(entity, &BspKey::Text(key));
        if result.found {
            Some(record_vec3(result.value))
        } else {
            None
        }
    }

    fn epair_float(&self, entity: i32, key: &str) -> Option<f32> {
        let result = self.bsp_entities.float(entity, &BspKey::Text(key));
        if result.found {
            Some(result.value as f32)
        } else {
            None
        }
    }

    fn epair_int(&self, entity: i32, key: &str) -> Option<i32> {
        let result = self.bsp_entities.int(entity, &BspKey::Text(key));
        if result.found {
            Some(result.value)
        } else {
            None
        }
    }

    fn reachable_count(&self, area: i32) -> i32 {
        self.navigation.area(area).reachable_area_count
    }

    fn travel_time(
        &self,
        area: i32,
        origin: Option<quake_guest::qvm_bot_records::Vec3>,
        goal: i32,
        flags: i32,
    ) -> i32 {
        self.navigation.area_travel_time_to_goal(
            &quake_bots::behavior::q3::navigation::AreaTravelTimeQuery {
                area,
                origin: origin.map(guest_vec3),
                goal_area: goal,
                travel_flags: flags,
            },
        )
    }

    fn swimming(&self, point: quake_guest::qvm_bot_records::Vec3) -> bool {
        self.navigation.swimming(guest_vec3(point))
    }

    fn predict_movement(
        &self,
        query: quake_guest::qvm_bot_syscalls::MovementQuery,
    ) -> quake_guest::qvm_bot_syscalls::MovementPrediction {
        use quake_guest::qvm_bot_syscalls::MovementPrediction;
        // `qvmBotMovementPrediction` (bot-navigation-syscalls.ts):
        // non-positive frame times fall back to 0.1.
        let mut prediction_query = BotMovementPrediction {
            entity_num: query.entity_num,
            origin: guest_vec3(query.origin),
            presence: query.presence,
            on_ground: query.on_ground,
            velocity: guest_vec3(query.velocity),
            command_move: guest_vec3(query.command_move),
            command_frames: query.command_frames,
            max_frames: query.max_frames,
            frame_time: query.frame_time as f64,
            stop_events: query.stop_events,
            stop_area: query.stop_area,
            hit_box: None,
            visualize: query.visualize,
        };
        if prediction_query.frame_time <= 0.0 {
            prediction_query.frame_time = 0.1;
        }
        // Call the host directly: the navigation facade returns
        // only `end` and would discard the stop event.
        let prediction = self.nav_host.predict_client_movement(prediction_query);
        let end = prediction.end;
        let end_area = self.navigation.point_area(end);
        // Contents bit test, as in TS: read the world contents at
        // the end only when a contents stop fired.
        let end_contents = if prediction.stop_event & (4 | 8 | 16) != 0 {
            (self.spatial.point_contents)(end)
        } else {
            0
        };
        MovementPrediction {
            // TS also reports success when the replay exhausts
            // `maxFrames`; that leg needs `frames` (blocked below).
            success: prediction.stop_event != 0,
            end: record_vec3(end),
            end_area,
            // Blocked: `PredictedMovement` (quake-bots navigation)
            // carries only end/stop_event/unstop, so the velocity,
            // trace observation (assets planes + actor-to-entity
            // mapping), result bounds for the presence derivation,
            // and seconds/frames are unobtainable behind the
            // `SelectedBotNavigation` predict signature. Zeros
            // follow the TS zero-trace branch shape.
            velocity: record_vec3(vec3(0.0, 0.0, 0.0)),
            trace_start_solid: false,
            trace_fraction: 0.0,
            trace_end: record_vec3(end),
            trace_entity: 0,
            trace_last_area: 0,
            trace_area: 0,
            trace_plane: 0,
            presence: query.presence,
            stop_event: prediction.stop_event,
            end_contents,
            time: 0.0,
            frames: 0,
        }
    }

    fn move_reset(&mut self, handle: i32) {
        self.library.borrow_mut().move_states.reset(handle);
    }

    fn move_to_goal(
        &mut self,
        handle: i32,
        result: &mut quake_guest::qvm_bot_syscalls::MoveResult,
        goal_bytes: &[u8],
        flags: i32,
    ) {
        // Case 549 (`bot-navigation-syscalls.ts`): an undecodable
        // goal fails like a bad handle. The facade clears the
        // result fields before travel runs; the guest move
        // result carries no weapon/move-direction/view-angles
        // tail (quake-guest `MoveResult` field layout).
        let Some(goal) = quake_guest::qvm_bot_records::read_qvm_bot_goal(goal_bytes)
            .map(record_goal)
            .ok()
        else {
            result.failure = true;
            result.kind = 0;
            result.blocked = false;
            result.block_entity = 0;
            result.travel = 0;
            result.flags = 0;
            return;
        };
        let mut moved = BotMoveResult::new();
        self.drive_travel(|navigation, travel, actions| {
            navigation.move_to_goal(travel, actions, &mut moved, handle, Some(goal), flags);
        });
        result.failure = moved.failure;
        result.kind = moved.result_type;
        result.blocked = moved.blocked;
        result.block_entity = moved.block_entity;
        result.travel = moved.travel_type;
        result.flags = moved.flags;
    }

    fn move_in_direction(
        &mut self,
        handle: i32,
        direction: quake_guest::qvm_bot_records::Vec3,
        speed: f32,
        flags: i32,
    ) -> bool {
        // Case 550 (`bot-navigation-syscalls.ts`): a bad handle
        // fails inside the facade (`move_state` is null).
        let direction = guest_vec3(direction);
        let mut outcome = false;
        self.drive_travel(|navigation, travel, actions| {
            outcome = navigation.move_in_direction(
                travel,
                actions,
                handle,
                direction,
                speed as f64,
                flags,
            );
        });
        outcome
    }

    fn move_reset_avoid(&mut self, handle: i32) {
        self.library
            .borrow_mut()
            .move_states
            .reset_avoid_reach(handle);
    }

    fn move_reset_last_avoid(&mut self, handle: i32) {
        self.library
            .borrow_mut()
            .move_states
            .reset_last_avoid_reach(handle);
    }

    fn reachability_area(&self, point: quake_guest::qvm_bot_records::Vec3, a: i32) -> i32 {
        self.navigation.reachability_area(guest_vec3(point), a)
    }

    fn movement_view_target(
        &self,
        handle: i32,
        goal_bytes: &[u8],
        a: i32,
        time: f32,
        _target: &str,
    ) -> bool {
        let goal = quake_guest::qvm_bot_records::read_qvm_bot_goal(goal_bytes)
            .map(record_goal)
            .unwrap_or_else(|_| quake_bots::behavior::library::goals::BotGoal::blank());
        self.navigation
            .movement_view_target(handle, goal, a, time as f64)
            .is_some()
    }

    fn move_allocate(&mut self) -> i32 {
        self.library.borrow_mut().move_states.allocate()
    }

    fn move_free(&mut self, handle: i32) {
        self.library.borrow_mut().move_states.free(handle);
    }

    fn move_init(&mut self, handle: i32, state_bytes: &[u8]) {
        // `qvmBotInitMoveReference` layout (68 bytes, little-endian).
        if state_bytes.len() < 68 {
            return;
        }
        let read_vector = |offset: usize| -> Vec3 {
            vec3(
                f32::from_le_bytes([
                    state_bytes[offset],
                    state_bytes[offset + 1],
                    state_bytes[offset + 2],
                    state_bytes[offset + 3],
                ]),
                f32::from_le_bytes([
                    state_bytes[offset + 4],
                    state_bytes[offset + 5],
                    state_bytes[offset + 6],
                    state_bytes[offset + 7],
                ]),
                f32::from_le_bytes([
                    state_bytes[offset + 8],
                    state_bytes[offset + 9],
                    state_bytes[offset + 10],
                    state_bytes[offset + 11],
                ]),
            )
        };
        let read_i32 = |offset: usize| -> i32 {
            i32::from_le_bytes([
                state_bytes[offset],
                state_bytes[offset + 1],
                state_bytes[offset + 2],
                state_bytes[offset + 3],
            ])
        };
        let input = quake_bots::behavior::q3::movement_state::BotInitMove {
            origin: read_vector(0),
            velocity: read_vector(12),
            view_offset: read_vector(24),
            entity_num: read_i32(36),
            client: read_i32(40),
            think_time: f32::from_le_bytes([
                state_bytes[44],
                state_bytes[45],
                state_bytes[46],
                state_bytes[47],
            ]) as f64,
            presence_type: read_i32(48),
            view_angles: read_vector(52),
            or_move_flags: read_i32(64),
        };
        self.library
            .borrow_mut()
            .move_states
            .initialize(handle, &input);
    }

    fn predict_visible(
        &self,
        from: quake_guest::qvm_bot_records::Vec3,
        a: i32,
        goal_bytes: &[u8],
        b: i32,
        _target: &str,
    ) -> bool {
        let goal = quake_guest::qvm_bot_records::read_qvm_bot_goal(goal_bytes)
            .map(record_goal)
            .unwrap_or_else(|_| quake_bots::behavior::library::goals::BotGoal::blank());
        self.navigation
            .predict_visible_position(guest_vec3(from), a, goal, b)
            .is_some()
    }

    fn add_avoid_spot(
        &mut self,
        handle: i32,
        point: quake_guest::qvm_bot_records::Vec3,
        time: f32,
        a: i32,
    ) {
        self.library.borrow_mut().move_states.add_avoid_spot(
            handle,
            guest_vec3(point),
            time as f64,
            a,
        );
    }

    fn alternative_goals(
        &self,
        start: quake_guest::qvm_bot_records::Vec3,
        start_area: i32,
        goal: quake_guest::qvm_bot_records::Vec3,
        goal_area: i32,
        flags: i32,
        max_goals: i32,
        kind: i32,
    ) -> Vec<quake_guest::qvm_bot_syscalls::RouteGoal> {
        self.navigation
            .alternative_route_goals(
                &quake_bots::behavior::q3::navigation::AlternativeRouteQuery {
                    start: guest_vec3(start),
                    start_area,
                    goal: guest_vec3(goal),
                    goal_area,
                    travel_flags: flags,
                    maximum_goals: max_goals,
                    route_type: kind,
                },
            )
            .into_iter()
            .map(|goal| quake_guest::qvm_bot_syscalls::RouteGoal {
                origin: record_vec3(goal.origin),
                area: goal.area,
                start_time: goal.start_travel_time,
                goal_time: goal.goal_travel_time,
                extra_time: goal.extra_travel_time,
            })
            .collect()
    }

    fn predict_route(
        &self,
        area: i32,
        origin: quake_guest::qvm_bot_records::Vec3,
        goal_area: i32,
        flags: i32,
        max_areas: i32,
        max_time: i32,
        stop_event: i32,
        stop_contents: i32,
        stop_flags: i32,
        stop_area: i32,
    ) -> quake_guest::qvm_bot_syscalls::RoutePrediction {
        use quake_guest::qvm_bot_syscalls::RoutePrediction;
        let result = self.navigation.predict_route(
            &quake_bots::behavior::q3::navigation::PredictRouteQuery {
                area,
                origin: guest_vec3(origin),
                goal_area,
                travel_flags: flags,
                maximum_areas: max_areas,
                maximum_time: max_time,
                stop_event,
                stop_contents,
                stop_travel_flags: stop_flags,
                stop_area,
            },
        );
        RoutePrediction {
            end: record_vec3(result.end_position),
            end_area: result.end_area,
            stop_event: result.stop_event,
            end_contents: result.end_contents,
            end_flags: result.end_travel_flags,
            time: result.time,
            succeeded: result.succeeded,
        }
    }

    fn point_reachability_index(&self, area: i32) -> i32 {
        if area <= 0 {
            return 0;
        }
        let runtime = self.navigation.graph_rc();
        let runtime = runtime.borrow();
        if let Some(asset) = runtime.graph_asset() {
            if area as usize >= asset.settings.len() {
                return 0;
            }
            let setting = &asset.settings[area as usize];
            if setting.cluster < 0 {
                return 0;
            }
            let prefix: i32 = asset
                .clusters
                .iter()
                .take(setting.cluster as usize)
                .map(|cluster| cluster.reachability_area_count)
                .sum();
            return prefix + setting.cluster_area;
        }
        let node_id = (area - 1).max(0) as u32;
        runtime
            .graph_nodes()
            .iter()
            .filter(|node| !runtime.outgoing(node.id).is_empty())
            .map(|node| node.id)
            .position(|id| id == node_id)
            .map(|index| index as i32)
            .unwrap_or(0)
    }

    fn print(&mut self, severity: u8, text: &str) {
        (self.print)(severity as i32, text);
    }
}

/// `ChatTextSource::Text` shorthand for the chat delegations.
fn guest_chat_text(text: &str) -> quake_bots::behavior::library::chat_data::ChatTextSource<'_> {
    quake_bots::behavior::library::chat_data::ChatTextSource::Text(text)
}

/// Goal-world host over spatial + observations (`goalWorld().host`).
struct Q3GuestGoalHost {
    spatial: Rc<Q3GuestBotSpatialSeams>,
    observations: Rc<RefCell<Q3GuestBotObservations>>,
}

impl GoalWorldHost for Q3GuestGoalHost {
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        bounds: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> f64 {
        (self.spatial.trace)(start, end, bounds, pass_entity, mask).fraction as f64
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        (self.spatial.point_contents)(point)
    }

    fn next_entity(&self, after: i32) -> i32 {
        self.observations.borrow_mut().next_entity(after)
    }

    fn entity_info(&self, entity: i32) -> GoalEntityInfo {
        let info = self.observations.borrow().entity_info(entity);
        GoalEntityInfo {
            type_: info.state.entity_type,
            model_index: info.state.model_index,
            origin: info.state.origin,
            last_visible_origin: info.last_visible_origin,
            last_update_time: info.last_update_time as f64,
        }
    }
}

/// Goal-navigation adapter over the guest navigation runtime
/// (`goalWorld().navigation`).
struct Q3GuestNavGoalAdapter {
    navigation: Rc<SourceBotNavigation<'static, Q3GuestNavHost>>,
}

impl GoalNavigation for Q3GuestNavGoalAdapter {
    fn area(&self, number: i32) -> Option<quake_bots::behavior::library::goals::GoalAreaInfo> {
        if number == 0 {
            return None;
        }
        let info = self.navigation.area(number);
        Some(quake_bots::behavior::library::goals::GoalAreaInfo {
            contents: info.contents,
            reachable_area_count: info.reachable_area_count,
        })
    }

    fn best_reachable_from_jump_pad_area(&self, origin: Vec3, bounds: Bounds) -> i32 {
        self.navigation
            .best_reachable_from_jump_pad_area(origin, bounds)
    }

    fn drop_to_floor(
        &self,
        origin: Vec3,
        bounds: Bounds,
    ) -> quake_bots::behavior::library::goals::DropToFloorResult {
        let (success, end) = self.navigation.drop_to_floor(origin, bounds);
        quake_bots::behavior::library::goals::DropToFloorResult {
            origin: end,
            success,
        }
    }

    fn best_reachable_area(
        &self,
        origin: Vec3,
        bounds: Bounds,
    ) -> quake_bots::behavior::library::goals::BestReachableResult {
        let (area, end) = self.navigation.best_reachable_area(origin, bounds);
        quake_bots::behavior::library::goals::BestReachableResult { area, origin: end }
    }

    fn reachability_area(&self, origin: Vec3, client: i32) -> i32 {
        self.navigation.reachability_area(origin, client)
    }

    fn route(
        &self,
        area: i32,
        origin: Vec3,
        goal_area: i32,
        travel_flags: i32,
    ) -> quake_bots::behavior::library::goals::RouteResult {
        match self.navigation.route(&RouteQuery {
            area,
            origin,
            goal_area,
            travel_flags,
        }) {
            RouteResult::Found { travel_time, .. } => {
                quake_bots::behavior::library::goals::RouteResult::Found(travel_time as f64)
            }
            RouteResult::Unreachable => {
                quake_bots::behavior::library::goals::RouteResult::Unreachable
            }
        }
    }
}

impl Q3GuestBots {
    /// `goalWorld()`: the goal composition over navigation, BSP
    /// entities and the observation host. The BSP leg is a copy
    /// loaded from the active entity text (`AasBspEntities` is not
    /// shared by value across the host/navigation legs).
    pub fn goal_world(&self) -> GoalWorld {
        let mut bsp = AasBspEntities::new(Rc::clone(&self.print));
        bsp.load(&self.entities);
        let navigation = Rc::clone(&self.navigation);
        let point_area_navigation = Rc::clone(&self.navigation);
        GoalWorld {
            source_pickups: None,
            bsp_entities: Rc::new(bsp),
            navigation: Some(Rc::new(Q3GuestNavGoalAdapter { navigation })),
            host: Rc::new(Q3GuestGoalHost {
                spatial: Rc::clone(&self.spatial),
                observations: Rc::clone(&self.observations),
            }),
            point_area: Rc::new(move |point| point_area_navigation.point_area(point)),
        }
    }

    /// `syscall()`: the bot library trap is tried first, then the
    /// bot navigation trap, exactly like `Q3GuestBots.syscall`.
    pub fn dispatch_syscall(
        &mut self,
        abi_profile: quake_guest::qvm_import::AbiProfile,
        classified: Option<i32>,
        code: i32,
        words: &[u8],
        memory: &mut quake_guest::qvm_memory::QvmMemory,
    ) -> Result<Option<i32>, String> {
        let mut backend = Q3GuestBotBackend {
            library: Rc::clone(&self.library),
            matches: Rc::clone(&self.matches),
        };
        if let Some(result) = quake_guest::qvm_bot_syscalls::qvm_bot_library_syscall(
            abi_profile,
            classified,
            words,
            memory,
            self,
            &mut backend,
        )? {
            return Ok(Some(result));
        }
        quake_guest::qvm_bot_syscalls::qvm_bot_navigation_syscall(code, words, memory, self)
    }

    /// `checkpoint()`: full `Q3GuestBots.checkpoint()` composition.
    pub fn checkpoint(&self) -> Result<serde_json::Value, String> {
        let library_state = self.library.borrow_mut().capture_save_state()?;
        let nav = {
            let base = self.base_runtime.borrow().checkpoint();
            serde_json::json!({
                "version": 1,
                "map": {
                    "name": base.map_name,
                    "format": base.map_format,
                    "digest": base.map_digest,
                },
                "enabled": base.enabled.iter().map(|(id, on)| serde_json::json!({ "id": id, "enabled": on })).collect::<Vec<_>>(),
                "blocked": base.blocked.iter().map(|(id, reason)| serde_json::json!({ "id": id, "reason": reason })).collect::<Vec<_>>(),
                "admissionSeconds": base.admission_seconds.iter().map(|(id, seconds)| serde_json::json!({ "id": id, "seconds": seconds })).collect::<Vec<_>>(),
                "worldRevision": base.world_revision,
                "generation": base.generation,
            })
        };
        Ok(serde_json::json!({
            "version": 1,
            "assets": self.assets,
            "initialized": self.observations.borrow().initialized(),
            "loaded": self.observations.borrow().is_loaded(),
            "memory": serde_json::Value::Null,
            "library": library_state,
            "bsp": serde_json::Value::Null,
            "navigation": { "version": 1, "base": nav, "clients": [] },
            "observations": checkpoint_observations_json(&self.observations.borrow()),
        }))
    }

    /// `close()`: shuts the bot services down.
    pub fn close(&mut self) {
        let _result = quake_guest::qvm_bot_syscalls::BotLibraryServices::shutdown(self);
    }

    /// `restore()`: navigation first, then the library save state,
    /// then observations and flags, mirroring `Q3GuestBots.restore`.
    /// The BSP leg cannot be restored from the public API (the
    /// capture is unobtainable behind the private memory); the
    /// entity text is reloaded instead, reproducing the same
    /// parsed state.
    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        actor: &dyn Fn(
            quake_persistence::save_image::SavedActorId,
        ) -> quake_contracts::identity::ActorId,
    ) -> Result<(), String> {
        use quake_persistence::save_value::{SaveFormatError, SaveReader};
        let err = |error: SaveFormatError| error.to_string();
        let reader = SaveReader::with_path(value, "q3.guest.bots");
        reader
            .field("version")
            .and_then(|field| field.literal_i64(1))
            .map_err(&err)?;
        if reader
            .field("assets")
            .and_then(|field| field.string())
            .map_err(&err)?
            != self.assets
        {
            return Err("Guest bot assets differ from saved source".to_string());
        }
        let navigation_value = reader
            .field("navigation")
            .map_err(&err)?
            .field("base")
            .map_err(&err)?
            .raw()
            .cloned()
            .ok_or_else(|| "Guest bot checkpoint is incomplete".to_string())?;
        self.base_runtime
            .borrow_mut()
            .restore_checkpoint(&navigation_value)?;
        let text = self.entities.clone();
        self.bsp_entities.load(&text);
        self.nav_host.bsp_entities.borrow_mut().load(&text);
        let library_value = reader
            .field("library")
            .map_err(&err)?
            .raw()
            .cloned()
            .ok_or_else(|| "Guest bot checkpoint is incomplete".to_string())?;
        let world = self.goal_world();
        self.library
            .borrow_mut()
            .restore_save_state(&library_value, Some(world), actor)?;
        let vector = |cell: SaveReader| -> Result<Vec3, SaveFormatError> {
            Ok(vec3(
                cell.field("x")?.number()? as f32,
                cell.field("y")?.number()? as f32,
                cell.field("z")?.number()? as f32,
            ))
        };
        let observations: Vec<Q3GuestBotEntityInfo> = reader
            .field("observations")
            .map_err(&err)?
            .list(|cell| {
                let int = |name: &str| cell.field(name).and_then(|field| field.integer(0));
                let float = |name: &str| cell.field(name).and_then(|field| field.number());
                let vec = |name: &str| cell.field(name).and_then(&vector);
                Ok(Q3GuestBotEntityInfo {
                    state: Q3GuestBotEntityState {
                        entity_type: int("type")? as i32,
                        flags: int("flags")? as i32,
                        origin: vec("origin")?,
                        angles: vec("angles")?,
                        old_origin: vec("oldOrigin")?,
                        mins: vec("mins")?,
                        maxs: vec("maxs")?,
                        ground_entity: int("groundEntity")? as i32,
                        solid: int("solid")? as i32,
                        model_index: int("modelIndex")? as i32,
                        model_index2: int("modelIndex2")? as i32,
                        frame: int("frame")? as i32,
                        event: int("event")? as i32,
                        event_parameter: int("eventParameter")? as i32,
                        powerups: int("powerups")? as i32,
                        weapon: int("weapon")? as i32,
                        legs_animation: int("legsAnimation")? as i32,
                        torso_animation: int("torsoAnimation")? as i32,
                    },
                    valid: cell.field("valid")?.boolean()?,
                    number: int("number")? as i32,
                    last_visible_origin: vec("lastVisibleOrigin")?,
                    last_update_time: float("lastUpdateTime")? as f32,
                    update_interval: float("updateInterval")? as f32,
                })
            })
            .map_err(&err)?;
        let initialized = reader
            .field("initialized")
            .and_then(|f| f.boolean())
            .map_err(&err)?;
        let loaded = reader
            .field("loaded")
            .and_then(|f| f.boolean())
            .map_err(&err)?;
        self.observations
            .borrow_mut()
            .restore_full(&observations, initialized, loaded)?;
        self.navigation = self.build_navigation();
        Ok(())
    }
}

/// Encode one observation leg in the `restore` field vocabulary.
fn checkpoint_observations_json(observations: &Q3GuestBotObservations) -> serde_json::Value {
    let vector = |value: Vec3| serde_json::json!({ "x": value.x, "y": value.y, "z": value.z });
    serde_json::Value::Array(
        observations
            .observations_snapshot()
            .iter()
            .map(|info| {
                let state = &info.state;
                serde_json::json!({
                    "number": info.number,
                    "valid": info.valid,
                    "type": state.entity_type,
                    "flags": state.flags,
                    "origin": vector(state.origin),
                    "oldOrigin": vector(state.old_origin),
                    "angles": vector(state.angles),
                    "mins": vector(state.mins),
                    "maxs": vector(state.maxs),
                    "lastVisibleOrigin": vector(info.last_visible_origin),
                    "lastUpdateTime": info.last_update_time,
                    "updateInterval": info.update_interval,
                    "groundEntity": state.ground_entity,
                    "solid": state.solid,
                    "modelIndex": state.model_index,
                    "modelIndex2": state.model_index2,
                    "frame": state.frame,
                    "event": state.event,
                    "eventParameter": state.event_parameter,
                    "powerups": state.powerups,
                    "weapon": state.weapon,
                    "legsAnimation": state.legs_animation,
                    "torsoAnimation": state.torso_animation,
                })
            })
            .collect(),
    )
}
