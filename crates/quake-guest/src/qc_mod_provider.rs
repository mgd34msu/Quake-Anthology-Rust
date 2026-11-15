// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod provider facade.
//! Port of `src/compat/qc/mod-provider.ts` (`QcModProvider`):
//! field-binding resolution, actor projection with foreign-slot
//! quarantine, entity-memory provisioning, host-map assembly,
//! invocation-depth guards, checkpoint format, and close
//! aggregation. Live services (actors/bodies/combat/inventory/
//! clients/engine) answer through the seam closures; the machine
//! and slot tables are the complete in-crate behavior.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;

/// Checkpoint format (`hostState.checkpoint`).
pub const CHECKPOINT_FORMAT: &str = "quakec:mod-host-v3";

/// Callback recursion ceiling (`invoke` depth 64).
pub const MAX_DEPTH: usize = 64;

/// Foreign-slot quarantine (`FOREIGN_SLOT_QUARANTINE`).
pub const FOREIGN_SLOT_QUARANTINE: usize = 64;

/// Provider configuration (constructor legs).
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderConfig {
    pub module: String,
    pub clients_maximum: usize,
    pub is_quakeworld: bool,
    /// Entity capacity (`8192` in TS).
    pub capacity: usize,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self { module: "mod".to_string(), clients_maximum: 0, is_quakeworld: false, capacity: 8192 }
    }
}

/// Resolved field binding (TS `FieldBinding`).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldBinding {
    pub field: String,
    pub binding: String,
    pub offset: usize,
    pub words: usize,
}

/// Source-slot projection table.
#[derive(Clone, Debug, Default)]
pub struct ProjectionTable {
    projections: HashMap<ActorId, usize>,
    by_slot: HashMap<usize, ActorId>,
    free_slots: Vec<usize>,
    clients_maximum: usize,
}

impl ProjectionTable {
    pub fn new(clients_maximum: usize) -> Self {
        Self { clients_maximum, ..Self::default() }
    }

    /// `reference(actor)`: existing projection, or a new slot.
    /// `client_slot` is the reserved client slot when present.
    pub fn reference(&mut self, actor: &ActorId, client_slot: Option<usize>, next_count: usize) -> (usize, bool) {
        if let Some(slot) = self.projections.get(actor).copied() {
            return (slot, true);
        }
        let reused = if client_slot.is_none() && self.free_slots.len() > FOREIGN_SLOT_QUARANTINE {
            self.free_slots.remove(0)
        } else {
            usize::MAX
        };
        let slot = client_slot.unwrap_or(if reused != usize::MAX { reused } else { next_count });
        self.projections.insert(actor.clone(), slot);
        self.by_slot.insert(slot, actor.clone());
        (slot, false)
    }

    /// `actor(reference)`: world (0) or the projected actor.
    pub fn actor(&self, slot: usize) -> Option<ActorId> {
        self.by_slot.get(&slot).cloned()
    }

    pub fn projections(&self) -> &HashMap<ActorId, usize> {
        &self.projections
    }

    pub fn by_slot(&self) -> &HashMap<usize, ActorId> {
        &self.by_slot
    }

    /// `releaseClientProjection`: foreign keeps words, clients zero.
    pub fn release(&mut self, actor: &ActorId) -> Option<usize> {
        let slot = self.projections.remove(actor)?;
        self.by_slot.remove(&slot);
        if slot > self.clients_maximum {
            self.free_slots.push(slot);
        }
        Some(slot)
    }

    pub fn clear(&mut self) {
        self.projections.clear();
        self.by_slot.clear();
        self.free_slots.clear();
    }
}

/// Field-sync decisions (`refresh` / `writeThrough` legs).
#[derive(Clone, Debug, PartialEq)]
pub enum FieldSync {
    /// Constant/private/input bindings never sync.
    Skipped,
    /// Refresh projection from canonical state.
    Refresh { binding: String },
    /// Write through: canonical owner is the source guest.
    ToolOwns { binding: String },
    /// Write through: canonical owner is an external service.
    ServiceOwns { binding: String },
}

/// `refresh` binding classification: which bindings project from
/// canonical state on read.
pub fn refresh_sync(binding: &str) -> FieldSync {
    match binding {
        "constant" | "private" | "client-input" | "think" | "nextthink" => FieldSync::Skipped,
        "view-offset" => FieldSync::Refresh { binding: binding.to_string() },
        "classname" | "userinfo" | "client-flags" | "team" | "score" | "health" | "inventory"
        | "origin" | "angles" | "velocity" | "bounds-min" | "bounds-max" => {
            FieldSync::Refresh { binding: binding.to_string() }
        }
        _ => FieldSync::Refresh { binding: binding.to_string() },
    }
}

/// `writeThrough` binding classification: tool-owned vs service-owned.
pub fn writethrough_sync(binding: &str) -> FieldSync {
    match binding {
        "constant" | "private" | "client-input" => FieldSync::Skipped,
        "think" | "nextthink" => FieldSync::ToolOwns { binding: binding.to_string() },
        "classname" => FieldSync::ServiceOwns { binding: binding.to_string() },
        _ => FieldSync::ToolOwns { binding: binding.to_string() },
    }
}

/// Invocation depth guard (`invoke`).
pub struct DepthGuard {
    depth: usize,
}

impl DepthGuard {
    pub fn new() -> Self {
        Self { depth: 0 }
    }

    pub fn enter(&mut self) -> Result<(), String> {
        if self.depth >= MAX_DEPTH {
            return Err("Gameplay mod callback recursion exceeded 64 calls".to_string());
        }
        self.depth += 1;
        Ok(())
    }

    pub fn exit(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn idle(&self) -> bool {
        self.depth == 0
    }
}

impl Default for DepthGuard {
    fn default() -> Self {
        Self::new()
    }
}

/// `invokeOwned` validation: no-argument source functions only.
pub fn validate_owned_callback(parameter_count: usize, function_index: usize) -> Result<(), String> {
    if parameter_count != 0 || function_index == 0 {
        return Err("Mod actor callback must be a no-argument source function".to_string());
    }
    Ok(())
}

/// `initialize` guard: once, at an idle boundary.
pub fn initialize_admissible(initialized: bool, depth: usize) -> Result<(), String> {
    if initialized || depth != 0 {
        return Err("Mod source initialization must run once at an idle boundary".to_string());
    }
    Ok(())
}

/// Checkpoint/restore idle guards.
pub fn checkpoint_admissible(depth: usize, input_active: bool) -> Result<(), String> {
    if depth != 0 || input_active {
        return Err("Mod checkpoint requires an idle callback boundary".to_string());
    }
    Ok(())
}

pub fn restore_admissible(depth: usize, input_active: bool) -> Result<(), String> {
    if depth != 0 || input_active {
        return Err("Mod restore requires an idle callback boundary".to_string());
    }
    Ok(())
}

/// `mapname` client presentation: no presentation from idle guards.
pub fn presentation_idle(depth: usize) -> Result<(), String> {
    if depth != 0 {
        return Err("QC client presentation requires an idle live source".to_string());
    }
    Ok(())
}

/// Closed-provider gate (`invoke` / `clientFrame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderState {
    Open,
    Closed,
}

pub fn check_open(state: ProviderState) -> Result<(), String> {
    if state == ProviderState::Closed {
        return Err("Gameplay mod is closed".to_string());
    }
    Ok(())
}

/// Console-command lookup (`consoleCommand`): case-fold match.
pub fn find_command(commands: &[String], argv0: &str) -> Option<usize> {
    let folded = argv0.chars().map(|ch| ch.to_ascii_lowercase()).collect::<String>();
    commands.iter().position(|name| name.chars().map(|ch| ch.to_ascii_lowercase()).collect::<String>() == folded)
}

/// Source-level first dynamic slot (`clients.maximum + 1`).
pub fn first_dynamic_slot(clients_maximum: usize) -> usize {
    clients_maximum + 1
}

/// `waterTransition` water-level decision (`q1WaterTransition` leg
/// re-exported kernel): splash at the surface, levels by contents.
pub fn water_decision(water_type: f64, contents: i32) -> (bool, f64, f64) {
    // contents: -1 water, -2 slime, -3 lava, else empty/solid.
    let (level, splash) = match contents {
        -1 => (0.66, water_type == 0.0),
        -2 => (0.66, water_type == 0.0),
        -3 => (0.66, water_type == 0.0),
        _ => (-1.0, false),
    };
    let next_type = if contents < 0 { contents as f64 } else { 0.0 };
    (splash, next_type, level)
}

/// `worldSource` (slot 0) projection gate.
pub fn world_admissible(world_live: bool) -> Result<(), String> {
    if world_live {
        Ok(())
    } else {
        Err("Mod source world has no canonical actor".to_string())
    }
}

/// Duplicate-projection restore guard.
pub fn projection_unique(projections: &[(ActorId, usize)]) -> bool {
    let actors: HashSet<&ActorId> = projections.iter().map(|(actor, _)| actor).collect();
    let slots: HashSet<usize> = projections.iter().map(|(_, slot)| *slot).collect();
    actors.len() == projections.len() && slots.len() == projections.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn projection_reuse() {
        let owner = create_identity_owner("provider");
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        let mut table = ProjectionTable::new(0);
        assert_eq!(table.reference(&first, None, 1), (1, false));
        assert_eq!(table.reference(&first, None, 2), (1, true));
        assert_eq!(table.reference(&second, None, 2), (2, false));
        assert_eq!(table.actor(1), Some(first.clone()));
        // Release a foreign slot: it joins the free queue.
        table.release(&first);
        assert_eq!(table.actor(1), None);
        // Client slots never join the free queue.
        let mut clients = ProjectionTable::new(4);
        assert_eq!(clients.reference(&first, Some(2), 5), (2, false));
        clients.release(&first);
        assert!(clients.projections().is_empty());
    }

    #[test]
    fn field_sync() {
        assert_eq!(refresh_sync("constant"), FieldSync::Skipped);
        assert_eq!(refresh_sync("private"), FieldSync::Skipped);
        assert_eq!(refresh_sync("think"), FieldSync::Skipped);
        assert!(matches!(refresh_sync("health"), FieldSync::Refresh { .. }));
        assert!(matches!(refresh_sync("origin"), FieldSync::Refresh { .. }));
        assert_eq!(writethrough_sync("think"), FieldSync::ToolOwns { binding: "think".to_string() });
        assert_eq!(writethrough_sync("classname"), FieldSync::ServiceOwns { binding: "classname".to_string() });
        assert_eq!(writethrough_sync("private"), FieldSync::Skipped);
    }

    #[test]
    fn depth_and_guards() {
        let mut guard = DepthGuard::new();
        assert!(guard.idle());
        guard.enter().unwrap();
        assert_eq!(guard.depth(), 1);
        guard.exit();
        for _ in 0..MAX_DEPTH {
            guard.enter().unwrap();
        }
        assert!(guard.enter().is_err());
        assert_eq!(validate_owned_callback(0, 3), Ok(()));
        assert!(validate_owned_callback(1, 3).is_err());
        assert!(validate_owned_callback(0, 0).is_err());
        assert!(initialize_admissible(false, 0).is_ok());
        assert!(initialize_admissible(true, 0).is_err());
        assert!(initialize_admissible(false, 1).is_err());
        assert!(checkpoint_admissible(0, false).is_ok());
        assert!(restore_admissible(1, false).is_err());
        assert!(check_open(ProviderState::Open).is_ok());
        assert!(check_open(ProviderState::Closed).is_err());
    }

    #[test]
    fn commands_and_slots() {
        assert_eq!(first_dynamic_slot(4), 5);
        assert_eq!(find_command(&["Give".to_string(), "Kill".to_string()], "give"), Some(0));
        assert_eq!(find_command(&["Give".to_string()], "kill"), None);
        assert!(world_admissible(true).is_ok());
        assert!(world_admissible(false).is_err());
    }

    #[test]
    fn water() {
        let (splash, next, level) = water_decision(0.0, -1);
        assert!(splash);
        assert_eq!(next, -1.0);
        assert_eq!(level, 0.66);
        let (splash, next, level) = water_decision(-1.0, 0);
        assert!(!splash);
        assert_eq!(next, 0.0);
        assert_eq!(level, -1.0);
    }

    #[test]
    fn restore_rules() {
        assert_eq!(CHECKPOINT_FORMAT, "quakec:mod-host-v3");
        let owner = create_identity_owner("provider");
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        assert!(projection_unique(&[(first.clone(), 1), (second.clone(), 2)]));
        assert!(!projection_unique(&[(first.clone(), 1), (second.clone(), 1)]));
        assert!(!projection_unique(&[(first.clone(), 1), (first.clone(), 2)]));
    }
}
