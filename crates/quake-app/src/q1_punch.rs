// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player punch.
//! Port of `src/app/bootstrap/simulation/q1-punch.ts`
//! (`Q1PlayerPunch` + `Q1PunchOwner`): one original-style Q1 punch field per
//! player with local fallback storage. Punch decay delegates to
//! the content crate.
//!
//! The live host layer is [`Q1PunchHost`]: the `Q1PlayerPunch`
//! source plumbing (bound `Q1PunchOwner` vs local fallback, pending
//! flush, release hook, checkpoint capture/restore) behind the
//! [`SessionActorRegistry`] seam. Bound cells in the host stand in for
//! the lead player record's `punchAngles`; the QuakeC `clientPunchAngles` /
//! `setClientPunchAngles` leg and the map-game + weapon-source mirroring
//! in `runtime.ts` (`q1PunchOwner`) have no shell owner and stay as
//! documented host remainder. The `NumericOperations` binary32 ops in
//! `dropQ1Punch`, the `SaveReader` field-level validation and the
//! `advanceQ1Punch` skip legs (cutscene/intermission/moveType,
//! NetQuake client-think ownership) likewise stay with the caller in
//! `simulation_runtime.rs`.

use quake_contracts::identity::{same_actor, ActorId, OwnedActor};
use quake_contracts::math::Vec3;
use quake_persistence::save_image::SavedActorId;
use quake_world::registry::SessionActorRegistry;

/// `Q1PlayerPunch` in `src/app/bootstrap/simulation/q1-punch.ts`.
#[derive(Clone, Debug, Default)]
pub struct Q1PlayerPunch {
    local: Vec<((u32, u32), Vec3)>,
}

impl Q1PlayerPunch {
    pub fn new() -> Self {
        Self::default()
    }

    fn find(&self, actor: (u32, u32)) -> Option<&Vec3> {
        self.local
            .iter()
            .find(|(entry, _)| *entry == actor)
            .map(|(_, value)| value)
    }

    /// `read`.
    pub fn read(&self, actor: (u32, u32)) -> Vec3 {
        self.find(actor).copied().unwrap_or_default()
    }

    /// `write`: f32-rounded values.
    pub fn write(&mut self, actor: (u32, u32), value: Vec3) {
        let rounded = Vec3 {
            x: value.x,
            y: value.y,
            z: value.z,
        };
        if let Some(entry) = self.local.iter_mut().find(|(entry, _)| *entry == actor) {
            entry.1 = rounded;
        } else {
            self.local.push((actor, rounded));
        }
    }

    /// `advance`: decay the punch toward zero over elapsed seconds.
    pub fn advance(&mut self, actor: (u32, u32), elapsed: f64) -> Vec3 {
        let current = self.read(actor);
        if current.x == 0.0 && current.y == 0.0 && current.z == 0.0 {
            return current;
        }
        let decayed = quake_content::q1_vectors::drop_q1_punch(
            [current.x as f64, current.y as f64, current.z as f64],
            elapsed,
        );
        let punch = Vec3 {
            x: decayed[0] as f32,
            y: decayed[1] as f32,
            z: decayed[2] as f32,
        };
        self.write(actor, punch);
        punch
    }

    /// Capture size (saved entries).
    pub fn capture_count(&self) -> usize {
        self.local.len()
    }

    pub fn restore(&mut self, entries: &[((u32, u32), Vec3)]) {
        self.local.clear();
        self.local.extend(entries.iter().cloned());
    }
}

fn round_angles(value: Vec3) -> Vec3 {
    Vec3 {
        x: value.x,
        y: value.y,
        z: value.z,
    }
}

fn saved_id(owned: &OwnedActor) -> SavedActorId {
    SavedActorId {
        slot: owned.id().slot() as i64,
        generation: owned.id().generation() as i64,
    }
}

/// `Q1PunchOwner` in `q1-punch.ts`: one bound punch field that
/// remains saved by its source (player record or QuakeC game).
pub trait Q1PunchOwner {
    fn read(&self) -> Vec3;
    fn write(&mut self, angles: Vec3);
}

/// Cell owner: an in-memory bound punch field, for hosts that hold
/// the bound `punchAngles` directly.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q1PunchCell {
    angles: Vec3,
}

impl Q1PunchCell {
    pub fn new(angles: Vec3) -> Self {
        Self {
            angles: round_angles(angles),
        }
    }

    pub fn angles(&self) -> Vec3 {
        self.angles
    }
}

impl Q1PunchOwner for Q1PunchCell {
    fn read(&self) -> Vec3 {
        self.angles
    }

    fn write(&mut self, angles: Vec3) {
        self.angles = round_angles(angles);
    }
}

/// Live host: `Q1PlayerPunch` with the actor-registry seam and the
/// bound-vs-fallback routing. `local` holds pending fallback rows;
/// `bound` holds the bound `punchAngles` cells (lead record stand-in)
/// the TS `source` callback resolves to. Mirrors the private `owner`
/// flush in TS: any operation first flushes a pending local row into
/// its bound cell.
#[derive(Clone, Debug, Default)]
pub struct Q1PunchHost {
    local: Vec<(OwnedActor, Vec3)>,
    bound: Vec<(OwnedActor, Vec3)>,
}

impl Q1PunchHost {
    pub fn new() -> Self {
        Self::default()
    }

    fn slot_local(&self, actor: &OwnedActor) -> Option<usize> {
        self.local
            .iter()
            .position(|(entry, _)| same_actor(entry.id(), actor.id()))
    }

    fn slot_bound(&self, actor: &OwnedActor) -> Option<usize> {
        self.bound
            .iter()
            .position(|(entry, _)| same_actor(entry.id(), actor.id()))
    }

    /// Flush a pending local row into its bound cell when bound
    /// (`owner()` in TS). No-op when unbound.
    fn flush_owned(&mut self, actor: &OwnedActor) {
        let pending = match self.slot_local(actor) {
            Some(index) => self.local[index].1,
            None => return,
        };
        if let Some(index) = self.slot_bound(actor) {
            self.bound[index].1 = pending;
            if let Some(local_index) = self.slot_local(actor) {
                self.local.remove(local_index);
            }
        }
    }

    fn resolve_owned(
        registry: &SessionActorRegistry,
        actor: &ActorId,
    ) -> Result<OwnedActor, String> {
        registry
            .resolve_owned(actor)
            .ok_or_else(|| "Q1 punch references a retired actor".to_string())
    }

    /// Install (or replace) the bound cell for `actor`. This models
    /// `runtime.ts` `q1PunchOwner` returning a record owner; the
    /// QuakeC and multi-record mirroring legs stay as host remainder.
    pub fn bind(&mut self, actor: OwnedActor, angles: Vec3) {
        if let Some(index) = self.slot_bound(&actor) {
            self.bound[index].1 = angles;
        } else {
            self.bound.push((actor, angles));
        }
    }

    /// Drop the bound cell for `actor`; future operations use the
    /// local fallback (`source` returning `null`).
    pub fn unbind(&mut self, actor: &OwnedActor) -> bool {
        match self.slot_bound(actor) {
            Some(index) => {
                self.bound.remove(index);
                true
            }
            None => false,
        }
    }

    pub fn is_bound(&self, actor: &OwnedActor) -> bool {
        self.slot_bound(actor).is_some()
    }

    pub fn bound_angles(&self, actor: &OwnedActor) -> Option<Vec3> {
        self.slot_bound(actor).map(|index| self.bound[index].1)
    }

    pub fn local_angles(&self, actor: &OwnedActor) -> Option<Vec3> {
        self.slot_local(actor).map(|index| self.local[index].1)
    }

    /// Pending fallback rows (`capture` source).
    pub fn pending_count(&self) -> usize {
        self.local.len()
    }

    /// `actors.onRelease`: drop the pending fallback row for a
    /// released actor. Bound cells are the caller's own store and
    /// are discarded by the caller alongside the actor.
    pub fn on_release(&mut self, actor: &OwnedActor) {
        if let Some(index) = self.slot_local(actor) {
            self.local.remove(index);
        }
    }

    /// Alias for [`Q1PunchHost::on_release`].
    pub fn release(&mut self, actor: &OwnedActor) {
        self.on_release(actor);
    }

    fn read_inner(&mut self, actor: &OwnedActor) -> Vec3 {
        self.flush_owned(actor);
        if let Some(index) = self.slot_bound(actor) {
            return self.bound[index].1;
        }
        if let Some(index) = self.slot_local(actor) {
            return self.local[index].1;
        }
        Vec3::default()
    }

    fn write_inner(&mut self, actor: &OwnedActor, value: Vec3) {
        self.flush_owned(actor);
        let rounded = round_angles(value);
        if let Some(index) = self.slot_bound(actor) {
            self.bound[index].1 = rounded;
        } else if let Some(index) = self.slot_local(actor) {
            self.local[index].1 = rounded;
        } else {
            self.local.push((actor.clone(), rounded));
        }
    }

    /// `read` through the registry: retired actors fail with
    /// `Q1 punch references a retired actor`.
    pub fn read(
        &mut self,
        registry: &SessionActorRegistry,
        actor: &ActorId,
    ) -> Result<Vec3, String> {
        let owned = Self::resolve_owned(registry, actor)?;
        Ok(self.read_inner(&owned))
    }

    /// `write` through the registry (f32-rounded by the kernel).
    pub fn write(
        &mut self,
        registry: &SessionActorRegistry,
        actor: &ActorId,
        value: Vec3,
    ) -> Result<(), String> {
        let owned = Self::resolve_owned(registry, actor)?;
        self.write_inner(&owned, value);
        Ok(())
    }

    /// `read` for a caller already holding the owned record.
    pub fn read_owned(&mut self, actor: &OwnedActor) -> Vec3 {
        self.read_inner(actor)
    }

    /// `write` for a caller already holding the owned record.
    pub fn write_owned(&mut self, actor: &OwnedActor, value: Vec3) {
        self.write_inner(actor, value);
    }

    /// `advance` through the registry: zero returns immediately,
    /// otherwise decays via `dropQ1Punch` and writes back.
    pub fn advance(
        &mut self,
        registry: &SessionActorRegistry,
        actor: &ActorId,
        elapsed: f64,
    ) -> Result<Vec3, String> {
        let current = self.read(registry, actor)?;
        if current.x == 0.0 && current.y == 0.0 && current.z == 0.0 {
            return Ok(current);
        }
        let decayed = quake_content::q1_vectors::drop_q1_punch(
            [current.x as f64, current.y as f64, current.z as f64],
            elapsed,
        );
        let punch = Vec3 {
            x: decayed[0] as f32,
            y: decayed[1] as f32,
            z: decayed[2] as f32,
        };
        self.write(registry, actor, punch)?;
        Ok(punch)
    }

    fn advance_inner(&mut self, actor: &OwnedActor, elapsed: f64) -> Vec3 {
        let current = self.read_inner(actor);
        if current.x == 0.0 && current.y == 0.0 && current.z == 0.0 {
            return current;
        }
        let decayed = quake_content::q1_vectors::drop_q1_punch(
            [current.x as f64, current.y as f64, current.z as f64],
            elapsed,
        );
        let punch = Vec3 {
            x: decayed[0] as f32,
            y: decayed[1] as f32,
            z: decayed[2] as f32,
        };
        self.write_inner(actor, punch);
        punch
    }

    /// `advance` for a caller already holding the owned record.
    pub fn advance_owned(&mut self, actor: &OwnedActor, elapsed: f64) -> Vec3 {
        self.advance_inner(actor, elapsed)
    }

    fn capture_flushed(&mut self) -> Vec<(SavedActorId, Vec3)> {
        let keys: Vec<OwnedActor> = self.local.iter().map(|(actor, _)| actor.clone()).collect();
        for actor in keys {
            self.flush_owned(&actor);
        }
        self.local
            .iter()
            .map(|(actor, angles)| (saved_id(actor), *angles))
            .collect()
    }

    /// `capture` without a registry (no retired check; flushes
    /// pending rows into bound cells first).
    pub fn capture_owned(&mut self) -> Vec<(SavedActorId, Vec3)> {
        self.capture_flushed()
    }

    /// `capture` through the registry: flushes pending rows (a
    /// retired row fails) and returns only unbound fallback rows as
    /// saved actor ids.
    pub fn capture(
        &mut self,
        registry: &SessionActorRegistry,
    ) -> Result<Vec<(SavedActorId, Vec3)>, String> {
        let keys: Vec<OwnedActor> = self.local.iter().map(|(actor, _)| actor.clone()).collect();
        for actor in keys {
            Self::resolve_owned(registry, actor.id())?;
            self.flush_owned(&actor);
        }
        Ok(self
            .local
            .iter()
            .map(|(actor, angles)| (saved_id(actor), *angles))
            .collect())
    }

    /// `restore` through the registry: clears pending rows, then
    /// restores each saved row. A saved row with no live owner, a
    /// duplicate, or a bound owner fails with
    /// `Saved Q1 punch has no unique fallback owner`.
    pub fn restore(
        &mut self,
        registry: &SessionActorRegistry,
        entries: &[(SavedActorId, Vec3)],
    ) -> Result<(), String> {
        self.local.clear();
        for (saved, angles) in entries {
            let slot = if (0..=i64::from(u32::MAX)).contains(&saved.slot) {
                Some(saved.slot as u32)
            } else {
                None
            };
            let generation = if (0..=i64::from(u32::MAX)).contains(&saved.generation) {
                Some(saved.generation as u32)
            } else {
                None
            };
            let owned = match (slot, generation) {
                (Some(slot), Some(generation)) => registry.resolve_saved(slot, generation),
                _ => None,
            };
            let Some(actor) = owned else {
                return Err("Saved Q1 punch has no unique fallback owner".to_string());
            };
            if self.slot_local(&actor).is_some() || self.slot_bound(&actor).is_some() {
                return Err("Saved Q1 punch has no unique fallback owner".to_string());
            }
            self.local.push((actor, *angles));
        }
        Ok(())
    }
}
