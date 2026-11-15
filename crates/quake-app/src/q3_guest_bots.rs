// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest bot observations.
//! Port of the observation lifecycle in
//! `src/app/bootstrap/simulation/q3/guest-bots.ts`: AAS keeps an
//! entity's last state when the game stops updating it; only `valid`
//! clears. Valid entity iteration is sorted and rebuilt on change.

use std::collections::HashMap;

use quake_contracts::math::{vec3, Bounds, Vec3};

pub const SOLID_BBOX: i32 = 2;
pub const SOLID_BSP: i32 = 3;
pub const BLERR_LIBRARY_NOT_SETUP: i32 = 1;
pub const BLERR_INVALID_ENTITY_NUMBER: i32 = 2;
pub const MAX_ENTITIES: i32 = 1024;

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

#[derive(Clone, Debug, Default)]
pub struct Q3GuestBotObservations {
    initialized: bool,
    observations: HashMap<i32, Q3GuestBotEntityInfo>,
    valid_order: Option<Vec<i32>>,
}

impl Q3GuestBotObservations {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the bot library is set up.
    pub fn library_setup(&self) -> bool {
        self.initialized
    }

    /// Q3 bot library is set up and map-loaded.
    pub fn library_ready(&self, loaded: bool) -> bool {
        self.initialized && loaded
    }

    /// Restore observations: duplicates are rejected and the
    /// valid order is cleared.
    pub fn restore(&mut self, observations: &[Q3GuestBotEntityInfo]) -> Result<(), String> {
        let mut numbers = std::collections::HashSet::new();
        for info in observations {
            if !numbers.insert(info.number) {
                return Err("Duplicate guest bot observation".to_string());
            }
        }
        self.valid_order = None;
        Ok(())
    }

    /// Q3 bot shutdown clears initialization and order.
    pub fn shutdown(&mut self) {
        let valid_order = std::mem::take(&mut self.valid_order);
        let _ = valid_order;
        self.initialized = false;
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
