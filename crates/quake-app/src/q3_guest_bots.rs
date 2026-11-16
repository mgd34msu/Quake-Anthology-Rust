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

use std::collections::HashMap;

use quake_contracts::math::{vec3, Bounds, Vec3};

pub const SOLID_BBOX: i32 = 2;
pub const SOLID_BSP: i32 = 3;
pub const BLERR_OK: i32 = 0;
pub const BLERR_LIBRARY_NOT_SETUP: i32 = 1;
pub const BLERR_INVALID_ENTITY_NUMBER: i32 = 2;
pub const MAX_ENTITIES: i32 = 1024;

/// Checkpoint version (`Q3GuestBots.checkpoint()` returns version 1).
pub const GUEST_BOTS_CHECKPOINT_VERSION: i64 = 1;

/// Mover kind from BSP classname (`modelInfo` in `guest-bots.ts`).
pub fn mover_kind(classname: &str) -> &'static str {
    match classname {
        "func_plat" => "elevator",
        "func_bobbing" => "bobbing",
        "func_door" => "door",
        "func_train" => "train",
        _ => "static",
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
        let mut snapshot: Vec<Q3GuestBotEntityInfo> =
            self.observations.values().copied().collect();
        snapshot.sort_by(|a, b| a.number.cmp(&b.number));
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
        number >= 0 && number < MAX_ENTITIES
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
        if number < 0 || number >= MAX_ENTITIES {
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
        let decoded =
            quake_guest::qvm_bot_records::read_qvm_bot_entity_state(raw)
                .map_err(|error| error)?;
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
            return Ok(self.observations.update_entity_code(number, None, bounds, time));
        }
        let Some(raw) = (self.entity_view)(pointer) else {
            return Err(format!("QVM bot entity record requires a nonnull pointer {pointer}"));
        };
        let time = (self.time)();
        let decoded = quake_guest::qvm_bot_records::read_qvm_bot_entity_state(&raw)?;
        let state = Q3GuestBotEntityState::from_bot_entity_state(decoded);
        let bounds = &*self.model_bounds;
        Ok(self.observations.update_entity_code(number, Some(state), bounds, time))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn state(solid: i32) -> Q3GuestBotEntityState {
        Q3GuestBotEntityState {
            entity_type: 1,
            flags: 0,
            origin: vec3(1.0, 2.0, 3.0),
            angles: vec3(0.0, 0.0, 0.0),
            old_origin: vec3(0.0, 0.0, 0.0),
            mins: vec3(-8.0, -8.0, -24.0),
            maxs: vec3(8.0, 8.0, 24.0),
            ground_entity: 0,
            solid,
            model_index: 7,
            model_index2: 0,
            frame: 0,
            event: 0,
            event_parameter: 0,
            powerups: 0,
            weapon: 5,
            legs_animation: 0,
            torso_animation: 0,
        }
    }

    fn model_bounds(_model: i32) -> Bounds {
        Bounds {
            min: vec3(-16.0, -16.0, -32.0),
            max: vec3(16.0, 16.0, 32.0),
        }
    }

    #[test]
    fn valid_order_and_update_interval() {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_initialized(true);
        observations.update_entity(8, Some(state(SOLID_BBOX)), &model_bounds, 1.0).unwrap();
        observations.update_entity(3, Some(state(SOLID_BBOX)), &model_bounds, 2.0).unwrap();
        assert_eq!(observations.next_entity(0), 3);
        assert_eq!(observations.next_entity(3), 8);
        assert_eq!(observations.next_entity(8), 0);
        let info = observations.entity_info(8);
        assert!(info.valid);
        assert_eq!(info.last_visible_origin, vec3(0.0, 0.0, 0.0));
        assert_eq!(info.last_update_time, 1.0);
        assert_eq!(info.update_interval, 1.0);
    }

    #[test]
    fn pointer_zero_only_clears_valid() {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_initialized(true);
        observations.update_entity(4, Some(state(SOLID_BBOX)), &model_bounds, 1.0).unwrap();
        observations.update_entity(4, None, &model_bounds, 2.0).unwrap();
        let info = observations.entity_info(4);
        assert!(!info.valid);
        assert_eq!(info.state.origin, vec3(1.0, 2.0, 3.0));
    }

    #[test]
    fn started_frame_invalidate_all() {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_initialized(true);
        observations.update_entity(4, Some(state(SOLID_BBOX)), &model_bounds, 1.0).unwrap();
        observations.started_frame();
        assert!(!observations.entity_info(4).valid);
        assert_eq!(observations.next_entity(0), 0);
    }

    #[test]
    fn non_bsp_keeps_previous_bounds() {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_initialized(true);
        observations.update_entity(2, Some(state(SOLID_BBOX)), &model_bounds, 1.0).unwrap();
        let mut next = state(1);
        next.mins = vec3(-1.0, -1.0, -1.0);
        next.maxs = vec3(1.0, 1.0, 1.0);
        next.angles = vec3(2.0, 3.0, 4.0);
        observations.update_entity(2, Some(next), &model_bounds, 2.0).unwrap();
        let info = observations.entity_info(2);
        assert_eq!(info.state.mins, vec3(-8.0, -8.0, -24.0));
        assert_eq!(info.state.maxs, vec3(8.0, 8.0, 24.0));
        assert_eq!(info.state.angles, vec3(0.0, 0.0, 0.0));
    }

    #[test]
    fn unrotated_bsp_uses_model_bounds() {
        let mut observations = Q3GuestBotObservations::new();
        observations.set_initialized(true);
        observations.update_entity(2, Some(state(SOLID_BSP)), &model_bounds, 1.0).unwrap();
        let info = observations.entity_info(2);
        assert_eq!(info.state.mins, vec3(-16.0, -16.0, -32.0));
        assert_eq!(info.state.maxs, vec3(16.0, 16.0, 32.0));
    }

    #[test]
    fn validity_helpers() {
        let mut observations = Q3GuestBotObservations::new();
        assert!(!observations.library_setup());
        observations.set_initialized(true);
        assert!(observations.library_setup());
        assert!(!observations.library_ready(false));
        assert!(observations.library_ready(true));
        observations.shutdown();
        assert!(!observations.library_setup());
        assert!(Q3GuestBotObservations::entity_number_valid(0));
        assert!(Q3GuestBotObservations::entity_number_valid(1023));
        assert!(!Q3GuestBotObservations::entity_number_valid(1024));
        assert!(!Q3GuestBotObservations::entity_number_valid(-1));
        assert!(Q3GuestBotObservations::solid_uses_model_bounds(SOLID_BSP));
        assert!(!Q3GuestBotObservations::solid_uses_model_bounds(SOLID_BBOX));
        let mut observations = Q3GuestBotObservations::new();
        let infos = vec![Q3GuestBotEntityInfo::empty(1), Q3GuestBotEntityInfo::empty(2)];
        assert!(observations.restore(&infos).is_ok());
        let duplicates = vec![Q3GuestBotEntityInfo::empty(1), Q3GuestBotEntityInfo::empty(1)];
        assert!(observations.restore(&duplicates).is_err());
    }
}
