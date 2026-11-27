// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior runtime.
//! Port of `src/app/bootstrap/simulation/weapon-behavior-runtime.ts`.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;
use quake_world::body::BodyState;
use quake_world::gameplay::{
    WeaponBehaviorAttachments, WeaponBehaviorCheckpoint, WeaponTrajectoryUpdate,
};
use quake_world::registry::SessionActorRegistry;

/// Prepared behavior entry (subset).
#[derive(Clone, Debug)]
pub struct PreparedWeaponBehavior {
    pub id: String,
    pub role: String,
    pub kind: String,
    pub definition: String,
}

/// `SimulationWeaponBehaviors` shell.
pub struct SimulationWeaponBehaviors {
    definitions: HashMap<String, String>,
    sources: HashMap<String, String>,
    deferred: Vec<String>,
    ready: bool,
    attachments: WeaponBehaviorAttachments,
    pending_restore: Option<String>,
}

impl SimulationWeaponBehaviors {
    pub fn new(prepared: &[PreparedWeaponBehavior]) -> Result<Self, String> {
        let mut roles = HashSet::new();
        let mut definitions = HashMap::new();
        let mut sources = HashMap::new();
        let mut deferred = Vec::new();
        for entry in prepared {
            if !roles.insert(entry.role.clone()) {
                return Err(format!(
                    "Multiple selected trajectory behaviors for {}",
                    entry.role
                ));
            }
            definitions.insert(entry.id.clone(), entry.definition.clone());
            if entry.kind != "quakec" {
                deferred.push(entry.id.clone());
                continue;
            }
            sources.insert(entry.id.clone(), entry.kind.clone());
        }
        // The TS host creates `new WeaponBehaviorAttachments(host.actors)` here.
        let attachments = WeaponBehaviorAttachments::new(SessionActorRegistry::new(64));
        let ready = deferred.is_empty();
        Ok(Self {
            definitions,
            sources,
            deferred,
            ready,
            attachments,
            pending_restore: None,
        })
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Mark deferred entries loaded (host resolves QVM/native).
    pub fn initialize(&mut self, loaded: &[String]) -> Result<(), String> {
        for id in loaded {
            if !self.deferred.contains(id) {
                return Err(format!("Unknown deferred behavior: {id}"));
            }
            self.sources.insert(id.clone(), "loaded".to_string());
        }
        self.deferred.retain(|id| !loaded.contains(id));
        self.ready = self.deferred.is_empty();
        // If a restore was queued while loading, it is now ready to apply.
        Ok(())
    }

    /// Queue a checkpoint restore while still loading (TS `pendingRestore`).
    pub fn queue_restore(&mut self, payload: String) -> Result<(), String> {
        if self.pending_restore.is_some() {
            return Err("Weapon component restore is already queued".to_string());
        }
        self.pending_restore = Some(payload);
        Ok(())
    }

    pub fn has_pending_restore(&self) -> bool {
        self.pending_restore.is_some()
    }

    /// `launch`: route by role; requires completed loading.
    pub fn launch(&self, role: &str) -> Result<Option<String>, String> {
        if !self.ready {
            return Err("Weapon components require completed asynchronous loading".to_string());
        }
        for (id, definition) in &self.definitions {
            if definition == role {
                return Ok(Some(id.clone()));
            }
        }
        Ok(None)
    }

    /// `controlsTrajectory`: real attachment table lookup.
    pub fn controls_trajectory(&self, projectile: &ActorId) -> bool {
        self.attachments.controls_trajectory(projectile)
    }

    /// `step`: delegate to the attachment table for the projectile's trajectory.
    pub fn step(
        &mut self,
        projectile: &quake_contracts::identity::OwnedActor,
        body: &BodyState,
        time_seconds: f64,
    ) -> Result<Option<WeaponTrajectoryUpdate>, String> {
        self.attachments.step(projectile, body, time_seconds)
    }

    /// Attachments checkpoint (TS `attachments.checkpoint()`).
    pub fn attachments_checkpoint(&self) -> WeaponBehaviorCheckpoint {
        self.attachments.checkpoint()
    }

    /// Restore an attachments checkpoint (TS `attachments.restore`).
    pub fn restore_attachments(
        &mut self,
        checkpoint: &WeaponBehaviorCheckpoint,
    ) -> Result<(), String> {
        if !self.ready {
            return Err("Weapon components have not finished loading".to_string());
        }
        self.attachments.restore(checkpoint)
    }

    /// Checkpoint version gate (rerelease-native requires async capture).
    pub fn checkpoint(&self) -> Result<i64, String> {
        if !self.ready || self.sources.values().any(|kind| kind == "rerelease-native") {
            return Err(
                "Native weapon components require asynchronous checkpoint capture".to_string(),
            );
        }
        Ok(1)
    }

    /// Asynchronous native path is gated; sync callers must not checkpoint natives.
    pub fn checkpoint_loading(&self) -> Result<i64, String> {
        if !self.ready {
            return Err("Weapon components have not finished loading".to_string());
        }
        self.checkpoint()
    }

    /// Close all attached trajectory instances and sources (TS `close`).
    pub fn close(&mut self) {
        self.attachments.close();
        self.sources.clear();
        self.definitions.clear();
        self.pending_restore = None;
        self.ready = false;
    }
}
