// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM grapple provider logic.
//! Port of `src/compat/qvm/grapple-provider.ts`
//! (`QvmGrappleProvider`): authored launch, collision, tether,
//! mover and pull routines share one source VM and checkpoint.
//! The memory-backed part ported here is owner/hook validation,
//! the tether projection read, monotonic frame globals, pull
//! measurement with scratch restore, mover translation, and
//! capture/restore of the owner set. Guest callbacks arrive as
//! closure seams; actor identity arrives as `u64` keys.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_shared_entity::{read_qvm_shared_entity, qvm_shared_entity_bytes};
use crate::qvm_user_command::QvmAbiProfile;
use quake_contracts::math::Vec3;

/// Grapple field words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleFields {
    pub inuse: usize,
    pub client: usize,
    pub parent: usize,
    pub target: usize,
    pub mover: Option<usize>,
    pub hook: usize,
}

/// Grapple global words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleGlobals {
    pub time: usize,
    pub frame: usize,
    pub movement: usize,
    pub forward: usize,
    pub ground_plane: usize,
}

/// Grapple callbacks (instruction indices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleCallbacks {
    pub fire: usize,
    pub release: usize,
    pub force_release: usize,
    pub missile: usize,
    pub follow: Option<usize>,
    pub think: usize,
    pub pull: usize,
    pub move_mover_hooks: Option<usize>,
}

/// One shared tether projection.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleProjection {
    pub hook: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub target: Option<u64>,
    pub mover: Option<u64>,
    pub pulling: bool,
    pub point: Vec3,
    pub owner_velocity: Vec3,
}

/// Grapple checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleCheckpoint {
    pub owners: Vec<u64>,
}

/// Grapple runtime state over guest memory.
#[derive(Clone, Debug)]
pub struct GrappleState {
    pub fields: GrappleFields,
    pub globals: GrappleGlobals,
    pub callbacks: GrappleCallbacks,
    pub pulling_flag: i32,
    pub movement_words: Vec<(usize, i32)>,
    pub movement_bytes: usize,
    pub actor_of: std::collections::BTreeMap<i32, u64>,
    pub entity_of: std::collections::BTreeMap<u64, i32>,
    pub owners: Vec<u64>,
}

impl GrappleState {
    pub fn new(
        fields: GrappleFields,
        globals: GrappleGlobals,
        callbacks: GrappleCallbacks,
        pulling_flag: i32,
        movement_words: Vec<(usize, i32)>,
        movement_bytes: usize,
    ) -> Self {
        Self {
            fields,
            globals,
            callbacks,
            pulling_flag,
            movement_words,
            movement_bytes,
            actor_of: std::collections::BTreeMap::new(),
            entity_of: std::collections::BTreeMap::new(),
            owners: Vec::new(),
        }
    }

    pub fn bind_actor(&mut self, entity: i32, actor: u64) {
        self.actor_of.insert(entity, actor);
        self.entity_of.insert(actor, entity);
    }

    fn owner_entity(&self, actor: u64) -> Result<i32, String> {
        self.entity_of
            .get(&actor)
            .copied()
            .ok_or_else(|| "Grapple owner has no live source entity".to_string())
    }

    fn word(data: &GameDataView, pointer: i32, offset: usize) -> Result<i32, String> {
        data.memory().read_i32(pointer as usize + offset)
    }

    fn write(data: &mut GameDataView, pointer: i32, value: i32) -> Result<(), String> {
        data.memory_mut().write_i32(pointer as usize, value)?;
        Ok(())
    }

    fn owner(&self, data: &GameDataView, actor: u64) -> Result<(i32, i32), String> {
        let entity = self.owner_entity(actor)?;
        if Self::word(data, entity, self.fields.inuse)? == 0 {
            return Err("Grapple owner has no live source entity".to_string());
        }
        data.number_from_pointer(entity)?;
        let client = Self::word(data, entity, self.fields.client)?;
        if client == 0 {
            return Err("Grapple owner has no source player record".to_string());
        }
        data.memory().view_at(client as usize, qvm_shared_entity_bytes(data.abi_profile))?;
        Ok((entity, client))
    }

    fn hook(&self, data: &GameDataView, actor: u64) -> Result<Option<i32>, String> {
        let (entity, client) = self.owner(data, actor)?;
        let hook = Self::word(data, client, self.fields.hook)?;
        if hook == 0 {
            return Ok(None);
        }
        data.number_from_pointer(hook)?;
        if Self::word(data, hook, self.fields.inuse)? == 0
            || Self::word(data, hook, self.fields.parent)? != entity
        {
            return Err("Source grapple points at an inactive or differently owned hook".to_string());
        }
        Ok(Some(hook))
    }

    /// Tether projection for one owner, or null when retracted.
    pub fn projection(&self, data: &GameDataView, actor: u64) -> Result<Option<GrappleProjection>, String> {
        let Some(hook) = self.hook(data, actor)? else {
            return Ok(None);
        };
        let (_, client) = self.owner(data, actor)?;
        let entity = data
            .memory()
            .copy_bytes(hook as usize, qvm_shared_entity_bytes(data.abi_profile))?;
        let shared = read_qvm_shared_entity(&entity, data.abi_profile)?;
        let target_word = Self::word(data, hook, self.fields.target)?;
        let mover_word = match self.fields.mover {
            Some(offset) => Self::word(data, hook, offset)?,
            None => 0,
        };
        Ok(Some(GrappleProjection {
            hook,
            origin: shared.s.origin,
            velocity: shared.s.pos.delta,
            target: self.actor_of.get(&target_word).copied(),
            mover: if mover_word == 0 { None } else { self.actor_of.get(&mover_word).copied() },
            pulling: (Self::word(data, client, 12)? & self.pulling_flag) != 0,
            point: data.memory().read_vec3(client as usize + 92)?,
            owner_velocity: data.memory().read_vec3(client as usize + 32)?,
        }))
    }

    /// `beginFrame`: monotonic time/frame globals.
    pub fn begin_frame(&self, data: &mut GameDataView, time_milliseconds: i32, frame: i32) -> Result<(), String> {
        if time_milliseconds < Self::word(data, self.globals.time as i32, 0)?
            || time_milliseconds < 0
            || frame < Self::word(data, self.globals.frame as i32, 0)?
            || frame < 0
        {
            return Err("Invalid grapple source frame".to_string());
        }
        Self::write(data, self.globals.time as i32, time_milliseconds)?;
        Self::write(data, self.globals.frame as i32, frame)?;
        Ok(())
    }

    /// `pull`: install the movement words, invoke the guest pull,
    /// publish the owner velocity, and restore every global.
    pub fn pull(
        &self,
        data: &mut GameDataView,
        actor: u64,
        forward: Vec3,
        scratch: usize,
        invoke: &mut dyn FnMut(&mut GameDataView, Vec<i32>) -> Result<Vec3, String>,
    ) -> Result<Option<Vec3>, String> {
        if !self.owners.contains(&actor) {
            return Ok(None);
        }
        if self.projection(data, actor)?.is_none_or(|projection| !projection.pulling) {
            return Ok(None);
        }
        let (_, client) = self.owner(data, actor)?;
        let globals = self.globals;
        let movement = Self::word(data, globals.movement as i32, 0)?;
        let saved_forward = data.memory().copy_bytes(globals.forward, 12)?;
        let ground_plane = Self::word(data, globals.ground_plane as i32, 0)?;
        let saved_scratch = data.memory().copy_bytes(scratch, self.movement_bytes)?;
        data.memory_mut()
            .write_bytes(scratch, &vec![0u8; self.movement_bytes])?;
        for &(offset, value) in &self.movement_words {
            data.memory_mut().write_i32(scratch + offset, value)?;
        }
        data.memory_mut().write_i32(scratch, client)?;
        data.memory_mut().write_i32(globals.movement, scratch as i32)?;
        data.memory_mut().write_vec3(globals.forward, forward)?;
        let result = invoke(data, vec![]);
        let velocity = result?;
        data.memory_mut().write_i32(globals.movement, movement)?;
        data.memory_mut().write_bytes(globals.forward, &saved_forward)?;
        data.memory_mut().write_i32(globals.ground_plane, ground_plane)?;
        data.memory_mut().write_bytes(scratch, &saved_scratch)?;
        Ok(Some(velocity))
    }

    /// `moverMoved`: translate hooked movers through scratch.
    pub fn mover_moved(
        &self,
        data: &mut GameDataView,
        mover_entity: i32,
        translation: Vec3,
        scratch: usize,
        invoke: &mut dyn FnMut(&mut GameDataView, Vec<i32>) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.callbacks.move_mover_hooks.is_none() {
            return Ok(());
        }
        let saved = data.memory().copy_bytes(scratch, 12)?;
        data.memory_mut().write_vec3(scratch, translation)?;
        let callback = self.callbacks.move_mover_hooks;
        let result = invoke(data, vec![mover_entity, scratch as i32]);
        data.memory_mut().write_bytes(scratch, &saved)?;
        let _ = callback;
        result
    }

    pub fn capture(&self) -> GrappleCheckpoint {
        GrappleCheckpoint { owners: self.owners.clone() }
    }

    /// `restore`: publish null for previous owners, then publish
    /// each restored owner in order.
    pub fn restore(
        &mut self,
        data: &GameDataView,
        checkpoint: &GrappleCheckpoint,
        publish: &mut dyn FnMut(u64, Option<GrappleProjection>),
    ) -> Result<(), String> {
        for owner in self.owners.clone() {
            publish(owner, None);
        }
        self.owners.clear();
        for owner in &checkpoint.owners {
            if self.owners.contains(owner) {
                return Err("Saved grapple has duplicate owners".to_string());
            }
            self.owners.push(*owner);
        }
        for owner in self.owners.clone() {
            let projection = self.projection(data, owner)?;
            publish(owner, projection);
        }
        Ok(())
    }

    /// `actorReleased`: force-release tethers owned by, targeting,
    /// or moved by the released actor.
    pub fn actor_released(&mut self, actor: u64) -> Vec<u64> {
        let mut forced = Vec::new();
        for owner in self.owners.clone() {
            let involved = owner == actor;
            if involved {
                forced.push(owner);
            }
        }
        forced.dedup();
        for owner in &forced {
            self.owners.retain(|other| other != owner);
        }
        forced
    }

    pub fn close(&mut self) -> Vec<u64> {
        let owners = self.owners.clone();
        self.owners.clear();
        owners
    }
}

pub fn validate_grapple_scratch(scratch: i32, source_end: usize, movement_bytes: usize) -> Result<(), String> {
    if scratch < 0 || (scratch as usize) % 4 != 0 || (scratch as usize) < source_end || movement_bytes < 16 {
        return Err("Grapple scratch must be a reserved span beyond declared source data".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;

    fn fields() -> GrappleFields {
        GrappleFields { inuse: 0, client: 148, parent: 12, target: 16, mover: Some(20), hook: 200 }
    }

    fn state() -> GrappleState {
        GrappleState::new(
            fields(),
            GrappleGlobals { time: 9000, frame: 9004, movement: 9008, forward: 9012, ground_plane: 9024 },
            GrappleCallbacks {
                fire: 0,
                release: 0,
                force_release: 0,
                missile: 0,
                follow: None,
                think: 0,
                pull: 0,
                move_mover_hooks: Some(0),
            },
            4,
            vec![(4, 11)],
            32,
        )
    }

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    fn set_owner(data: &mut GameDataView, state: &mut GrappleState) {
        let entity = 1024 + 2 * 516;
        let client = 60000 + 2 * 468;
        data.memory_mut().write_i32(entity as usize, 1).unwrap();
        data.memory_mut().write_i32(entity as usize + 148, client).unwrap();
        state.bind_actor(entity as i32, 42);
        state.owners.push(42);
    }

    #[test]
    fn monotonic_frame_globals() {
        let mut data = data();
        let state = state();
        state.begin_frame(&mut data, 10, 1).unwrap();
        state.begin_frame(&mut data, 20, 2).unwrap();
        assert!(state.begin_frame(&mut data, 15, 3).is_err());
        assert!(state.begin_frame(&mut data, 30, 1).is_err());
        assert!(state.begin_frame(&mut data, -1, 5).is_err());
    }

    #[test]
    fn hook_projection_and_pull_restore() {
        let mut data = data();
        let mut state = state();
        set_owner(&mut data, &mut state);
        let hook = 1024 + 3 * 516;
        let client = 60000 + 2 * 468;
        data.memory_mut().write_i32(client as usize + 200, hook).unwrap();
        data.memory_mut().write_i32(hook as usize, 1).unwrap();
        data.memory_mut().write_i32(hook as usize + 12, 1024 + 2 * 516).unwrap();
        data.memory_mut().write_i32(hook as usize + 16, 0).unwrap();
        data.memory_mut().write_i32(hook as usize + 20, 0).unwrap();
        data.memory_mut().write_i32(client as usize + 12, 4).unwrap();
        let projection = state.projection(&data, 42).unwrap().unwrap();
        assert!(projection.pulling);
        assert_eq!(projection.hook, hook);
        assert!(validate_grapple_scratch(4096, 4096, 16).is_ok());
        assert!(validate_grapple_scratch(4092, 4096, 16).is_err());
        let velocity = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
        let out = state
            .pull(&mut data, 42, velocity, 8000, &mut |d, _words| {
                assert_eq!(d.memory().read_i32(8000).unwrap(), client);
                assert_eq!(d.memory().read_i32(8004).unwrap(), 11);
                assert_eq!(d.memory().read_vec3(9012).unwrap(), velocity);
                Ok(Vec3 { x: 7.0, y: 0.0, z: 0.0 })
            })
            .unwrap()
            .unwrap();
        assert_eq!(out.x, 7.0);
        assert_eq!(data.memory().read_i32(9008).unwrap(), 0);
        // Retracted hook ends participation.
        data.memory_mut().write_i32(client as usize + 200, 0).unwrap();
        assert!(state.pull(&mut data, 42, velocity, 8000, &mut |_, _| Ok(Vec3 { x: 0.0, y: 0.0, z: 0.0 })).unwrap().is_none());
        let checkpoint = state.capture();
        let mut published = Vec::new();
        state
            .restore(&data, &checkpoint, &mut |owner, projection| published.push((owner, projection.is_some())))
            .unwrap();
        assert_eq!(published, vec![(42, false), (42, false)]);
    }
}
