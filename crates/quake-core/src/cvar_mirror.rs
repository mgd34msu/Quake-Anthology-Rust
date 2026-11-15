// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared cvar mirror.
//! Port of `src/core/cvars/mirror.ts` (`SharedCvarMirror`).

use std::collections::{HashMap, HashSet};
use quake_contracts::common::{CommandContext, CommandDialect};
use crate::cvars::CvarRegistry;

/// Mirror of selected cvars from an *owner* registry into a *mirror* registry.
/// See TS `SharedCvarMirror` header: owner and mirror must be distinct
/// registries in same session and dialect; each mirrored name must be declared
/// on the owner at construction (else error).
pub struct SharedCvarMirror {
    pub names: Vec<String>,
    pub owner_ptr: usize,
    pub mirror_ptr: usize,
    pub closed: bool,
}

impl SharedCvarMirror {
    /// Validate mirror construction like TS (distinct registries, same dialect/session).
    pub fn validate(owner: &CvarRegistry, mirror: &CvarRegistry, names: &[&str]) -> Result<(), String> {
        if std::ptr::eq(owner, mirror) { return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string()); }
        // Session/dialect check via private fields if accessible; compare via dialect and session equality
        if owner.dialect != mirror.dialect { return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string()); }
        // Compare sessions via debug string since SessionId is opaque but equality is comparable via session field clone.
        // We do a cheap equality: owner.context.session == mirror.context.session via PartialEq if available.
        // Use string debug as fallback.
        if format!("{:?}", owner.context.session) != format!("{:?}", mirror.context.session) {
            return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string());
        }
        for name in names {
            if owner.get(name).is_none() { return Err(format!("Shared engine cvar {name} is not declared")); }
        }
        Ok(())
    }

    /// Apply one name from owner to mirror (the `refresh` step for a name).
    pub fn refresh_name(owner: &CvarRegistry, mirror: &mut CvarRegistry, name: &str) {
        let value = owner.get(name).map(|r| r.value).unwrap_or_default();
        if mirror.get(name).is_none() {
            // Register with owner's reset and flags if present.
            if let Some(owner_read) = owner.get(name) {
                mirror.register(name, &owner_read.reset_value, owner_read.flags);
            }
        }
        mirror.set(name, &value);
    }

    /// Refresh all mirrored names from owner into mirror.
    pub fn refresh(owner: &CvarRegistry, mirror: &mut CvarRegistry, names: &[String]) {
        for name in names { Self::refresh_name(owner, mirror, name); }
    }
}

/// Collection tracking live mirrors per owner registry pointer.
#[derive(Default)]
pub struct MirrorRegistry {
    pub mirrors: HashMap<usize, HashMap<String, HashSet<usize>>>,
}

impl MirrorRegistry {
    pub fn new() -> Self { Self::default() }
    pub fn register_mirror(&mut self, owner_ptr: usize, names: &[String], mirror_ptr: usize) {
        let entry = self.mirrors.entry(owner_ptr).or_default();
        for name in names { entry.entry(name.clone()).or_default().insert(mirror_ptr); }
    }
    pub fn unregister_mirror(&mut self, owner_ptr: usize, names: &[String], mirror_ptr: usize) {
        if let Some(entry) = self.mirrors.get_mut(&owner_ptr) {
            for name in names {
                if let Some(clients) = entry.get_mut(name) {
                    clients.remove(&mirror_ptr);
                    if clients.is_empty() { entry.remove(name); }
                }
            }
            if entry.is_empty() { self.mirrors.remove(&owner_ptr); }
        }
    }
    pub fn clients_for(&self, owner_ptr: usize, name: &str) -> Vec<usize> {
        self.mirrors.get(&owner_ptr).and_then(|m| m.get(name)).map(|s| s.iter().copied().collect()).unwrap_or_default()
    }
    pub fn is_registered(&self, owner_ptr: usize, name: &str) -> bool { self.clients_for(owner_ptr, name).iter().next().is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::common::CommandOrigin;

    fn registries() -> (CvarRegistry, CvarRegistry) {
        let owner = create_identity_owner("test");
        let ctx = CommandContext { session: owner.session().clone(), origin: CommandOrigin::LocalConsole, producer: None };
        let mut owner_reg = CvarRegistry::new(CommandDialect::Q3, ctx.clone());
        let mut mirror_reg = CvarRegistry::new(CommandDialect::Q3, ctx);
        owner_reg.register("volume", "0.7", 0);
        (owner_reg, mirror_reg)
    }

    #[test]
    fn validate_requires_declared() {
        let (owner, mirror) = registries();
        assert!(SharedCvarMirror::validate(&owner, &mirror, &["volume"]).is_ok());
        assert!(SharedCvarMirror::validate(&owner, &mirror, &["missing"]).is_err());
    }

    #[test]
    fn validate_requires_distinct_and_same_dialect() {
        let owner = create_identity_owner("a");
        let ctx = CommandContext { session: owner.session().clone(), origin: CommandOrigin::LocalConsole, producer: None };
        let mut reg = CvarRegistry::new(CommandDialect::Q3, ctx.clone());
        reg.register("volume", "0.7", 0);
        // Distinct registries but different dialects should fail.
        let mut mirror = CvarRegistry::new(CommandDialect::Q1Netquake, CommandContext { session: owner.session().clone(), origin: CommandOrigin::LocalConsole, producer: None });
        mirror.register("volume", "0.5", 0);
        assert!(SharedCvarMirror::validate(&reg, &mirror, &["volume"]).is_err());
    }

    #[test]
    fn refresh_applies_owner_value() {
        let (owner, mut mirror) = registries();
        SharedCvarMirror::refresh_name(&owner, &mut mirror, "volume");
        assert_eq!(mirror.get("volume").unwrap().value, "0.7");
        // Mutate owner then refresh again.
        let mut owner2 = owner;
        owner2.set("volume", "0.9");
        SharedCvarMirror::refresh_name(&owner2, &mut mirror, "volume");
        assert_eq!(mirror.get("volume").unwrap().value, "0.9");
    }

    #[test]
    fn mirror_registry_tracking() {
        let mut registry = MirrorRegistry::new();
        registry.register_mirror(1, &["volume".to_string()], 2);
        assert!(registry.is_registered(1, "volume"));
        assert_eq!(registry.clients_for(1, "volume"), vec![2]);
        registry.register_mirror(1, &["volume".to_string()], 3);
        assert_eq!(registry.clients_for(1, "volume").len(), 2);
        registry.unregister_mirror(1, &["volume".to_string()], 2);
        assert_eq!(registry.clients_for(1, "volume"), vec![3]);
        registry.unregister_mirror(1, &["volume".to_string()], 3);
        assert!(!registry.is_registered(1, "volume"));
    }
}
