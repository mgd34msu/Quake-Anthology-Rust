// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod mod_selection_set;` to lib.rs (orchestrator step).
//! Dependency-ordered mod selection set.
//! Port of `src/content/mods/selection.ts` (`ModSelectionSet`).
//!
//! A successful edit publishes one complete, dependency-ordered
//! selection. `resolve` walks `requires` depth-first (dependencies land
//! before their dependents, duplicates collapse, cycles fail) and then
//! checks the symmetric `conflicts` table. `refresh` swaps the
//! description map; enabled selections whose package vanished stay
//! visible as unavailable so the caller can disable them.

use std::collections::{HashMap, HashSet};

use quake_contracts::mods::{mod_selection_key, ModAvailability, ModDescription, ModPurpose, ModSelection};

/// `ModSelectionSet` in `src/content/mods/selection.ts`.
#[derive(Clone, Debug, Default)]
pub struct ModSelectionSet {
    descriptions: HashMap<String, ModDescription>,
    order: Vec<String>,
    selected: Vec<ModSelection>,
}

impl ModSelectionSet {
    /// `constructor(descriptions, initial)`: refresh then restore.
    pub fn new(descriptions: &[ModDescription], initial: &[ModSelection]) -> Result<Self, String> {
        let mut set = ModSelectionSet::default();
        set.refresh(descriptions)?;
        set.restore(initial)?;
        Ok(set)
    }

    /// `entries()`: the description map in insertion order.
    pub fn entries(&self) -> Vec<ModDescription> {
        self.order
            .iter()
            .filter_map(|key| self.descriptions.get(key))
            .cloned()
            .collect()
    }

    /// `enabled()`: the resolved dependency-ordered selection.
    pub fn enabled(&self) -> &[ModSelection] {
        &self.selected
    }

    /// `has(selection)`: selection-key membership.
    pub fn has(&self, selection: &ModSelection) -> bool {
        let key = match mod_selection_key(selection) {
            Ok(key) => key,
            Err(_) => return false,
        };
        self.selected.iter().any(|value| {
            mod_selection_key(value)
                .map(|candidate| candidate == key)
                .unwrap_or(false)
        })
    }

    /// `refresh(descriptions)`: swap the description map. A duplicate
    /// declaration fails before the map changes. Enabled selections
    /// whose package disappeared are kept as unavailable.
    pub fn refresh(&mut self, descriptions: &[ModDescription]) -> Result<(), String> {
        let mut next: HashMap<String, ModDescription> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for description in descriptions {
            let key = mod_selection_key(&description.selection)?;
            if next.contains_key(&key) {
                return Err(format!("Duplicate mod declaration: {key}"));
            }
            next.insert(key.clone(), description.clone());
            order.push(key);
        }
        // Missing enabled packages stay visible so users can disable them.
        for selection in &self.selected {
            let key = mod_selection_key(selection)?;
            if !next.contains_key(&key) {
                if let Some(previous) = self.descriptions.get(&key) {
                    let mut gone = previous.clone();
                    gone.availability = ModAvailability::Unavailable {
                        reason: "This enabled mod is no longer installed".to_string(),
                    };
                    next.insert(key.clone(), gone);
                    order.push(key);
                }
            }
        }
        self.descriptions = next;
        self.order = order;
        Ok(())
    }

    /// `restore(selections)`: resolve and replace the selection.
    pub fn restore(&mut self, selections: &[ModSelection]) -> Result<(), String> {
        let resolved = self.resolve(selections)?;
        self.selected = resolved;
        Ok(())
    }

    /// `setEnabled(selection, enabled)`: resolving append on enable;
    /// transitive removal on disable (every active entry whose
    /// `requires` chain reaches the removed selection goes with it).
    pub fn set_enabled(&mut self, selection: &ModSelection, enabled: bool) -> Result<(), String> {
        if enabled {
            let mut next = self.selected.clone();
            next.push(selection.clone());
            let resolved = self.resolve(&next)?;
            self.selected = resolved;
            return Ok(());
        }
        let mut removed: HashSet<String> = HashSet::new();
        removed.insert(mod_selection_key(selection)?);
        let mut changed = true;
        while changed {
            changed = false;
            for active in &self.selected {
                let key = mod_selection_key(active)?;
                if removed.contains(&key) {
                    continue;
                }
                let requires = self
                    .descriptions
                    .get(&key)
                    .map(|description| description.requires.clone())
                    .unwrap_or_default();
                let mut hits = false;
                for dependency in &requires {
                    if removed.contains(&mod_selection_key(dependency)?) {
                        hits = true;
                        break;
                    }
                }
                if hits {
                    removed.insert(key);
                    changed = true;
                }
            }
        }
        self.selected = self
            .selected
            .iter()
            .filter(|active| {
                mod_selection_key(active)
                    .map(|key| !removed.contains(&key))
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        Ok(())
    }

    /// `validate()`: re-resolve the current selection.
    pub fn validate(&self) -> Result<(), String> {
        self.resolve(&self.selected)?;
        Ok(())
    }

    /// `resolve(selections)`: dependency closure in post-order, then
    /// the conflict check.
    fn resolve(&self, selections: &[ModSelection]) -> Result<Vec<ModSelection>, String> {
        let mut active: HashMap<String, ModDescription> = HashMap::new();
        let mut active_order: Vec<String> = Vec::new();
        let mut visiting: Vec<String> = Vec::new();
        for selection in selections {
            self.visit(selection, &mut active, &mut active_order, &mut visiting)?;
        }
        for key in &active_order {
            let description = active
                .get(key)
                .ok_or_else(|| format!("Required mod is not installed: {key}"))?;
            for conflict in &description.conflicts {
                let other_key = mod_selection_key(conflict)?;
                if let Some(other) = active.get(&other_key) {
                    return Err(format!(
                        "{} conflicts with {}",
                        description.title, other.title
                    ));
                }
            }
        }
        Ok(active_order
            .iter()
            .filter_map(|key| active.get(key).map(|description| description.selection.clone()))
            .collect())
    }

    fn visit(
        &self,
        selection: &ModSelection,
        active: &mut HashMap<String, ModDescription>,
        active_order: &mut Vec<String>,
        visiting: &mut Vec<String>,
    ) -> Result<(), String> {
        let key = mod_selection_key(selection)?;
        if active.contains_key(&key) {
            return Ok(());
        }
        if visiting.contains(&key) {
            let mut chain = visiting.clone();
            chain.push(key);
            return Err(format!("Mod dependency cycle: {}", chain.join(" -> ")));
        }
        let description = self
            .descriptions
            .get(&key)
            .ok_or_else(|| format!("Required mod is not installed: {key}"))?;
        if description.purpose != ModPurpose::Addition {
            return Err(format!(
                "{} defines a game type; select it as the game's rules",
                description.title
            ));
        }
        if let ModAvailability::Unavailable { reason } = &description.availability {
            return Err(format!("{}: {}", description.title, reason));
        }
        visiting.push(key.clone());
        let requires = description.requires.clone();
        for dependency in &requires {
            if let Err(error) = self.visit(dependency, active, active_order, visiting) {
                visiting.pop();
                return Err(error);
            }
        }
        visiting.pop();
        active.insert(key.clone(), description.clone());
        active_order.push(key);
        Ok(())
    }
}

#[cfg(test)]
mod mod_selection_set_tests {
    use super::*;
    use quake_contracts::content::ProviderReference;

    fn desc(product: &str, id: &str, requires: &[&str], conflicts: &[&str]) -> ModDescription {
        ModDescription {
            selection: ModSelection {
                product: product.to_string(),
                id: id.to_string(),
            },
            source: ProviderReference {
                provider: "provider".to_string(),
                content: "content".to_string(),
            },
            title: format!("{id} title"),
            source_title: format!("{id} source"),
            purpose: ModPurpose::Addition,
            requires: requires
                .iter()
                .map(|key| {
                    let at = key.find('/').unwrap();
                    ModSelection {
                        product: key[..at].to_string(),
                        id: key[at + 1..].to_string(),
                    }
                })
                .collect(),
            conflicts: conflicts
                .iter()
                .map(|key| {
                    let at = key.find('/').unwrap();
                    ModSelection {
                        product: key[..at].to_string(),
                        id: key[at + 1..].to_string(),
                    }
                })
                .collect(),
            availability: ModAvailability::Available,
        }
    }

    fn sel(key: &str) -> ModSelection {
        let at = key.find('/').unwrap();
        ModSelection {
            product: key[..at].to_string(),
            id: key[at + 1..].to_string(),
        }
    }

    #[test]
    fn dependencies_land_first() {
        let descriptions = vec![
            desc("base", "a", &["base/b"], &[]),
            desc("base", "b", &["base/c"], &[]),
            desc("base", "c", &[], &[]),
        ];
        // Shuffled input order: resolve still emits c, b, a.
        let set = ModSelectionSet::new(&descriptions, &[sel("base/a")]).unwrap();
        let keys: Vec<String> = set
            .enabled()
            .iter()
            .map(|selection| mod_selection_key(selection).unwrap())
            .collect();
        assert_eq!(keys, vec!["base/c", "base/b", "base/a"]);
        assert!(set.has(&sel("base/b")));
        assert!(!set.has(&sel("base/z")));
        assert_eq!(set.entries().len(), 3);
        set.validate().unwrap();
    }

    #[test]
    fn cycle_missing_gametype_unavailable_fail() {
        let cycle = vec![desc("base", "a", &["base/b"], &[]), desc("base", "b", &["base/a"], &[])];
        let error = ModSelectionSet::new(&cycle, &[sel("base/a")]).unwrap_err();
        assert!(error.starts_with("Mod dependency cycle: "), "{error}");

        let single = vec![desc("base", "a", &[], &[])];
        let error = ModSelectionSet::new(&single, &[sel("base/nope")]).unwrap_err();
        assert_eq!(error, "Required mod is not installed: base/nope");

        let gametype = vec![ModDescription {
            purpose: ModPurpose::GameType,
            ..desc("base", "a", &[], &[])
        }];
        let error = ModSelectionSet::new(&gametype, &[sel("base/a")]).unwrap_err();
        assert!(error.contains("defines a game type"), "{error}");

        let gone = vec![ModDescription {
            availability: ModAvailability::Unavailable {
                reason: "disk missing".to_string(),
            },
            ..desc("base", "a", &[], &[])
        }];
        let error = ModSelectionSet::new(&gone, &[sel("base/a")]).unwrap_err();
        assert_eq!(error, "a title: disk missing");
    }

    #[test]
    fn conflicts_and_disable_cascade() {
        let descriptions = vec![
            desc("base", "a", &["base/b"], &[]),
            desc("base", "b", &[], &[]),
            desc("base", "x", &[], &["base/y"]),
            desc("base", "y", &[], &[]),
        ];
        let error = ModSelectionSet::new(&descriptions, &[sel("base/x"), sel("base/y")]).unwrap_err();
        assert!(error.contains("conflicts with"), "{error}");

        let mut set = ModSelectionSet::new(&descriptions, &[sel("base/a")]).unwrap();
        assert_eq!(set.enabled().len(), 2);
        set.set_enabled(&sel("base/b"), false).unwrap();
        assert!(set.enabled().is_empty());
        set.set_enabled(&sel("base/b"), true).unwrap();
        assert_eq!(set.enabled().len(), 1);
        set.set_enabled(&sel("base/a"), true).unwrap();
        assert_eq!(set.enabled().len(), 2);
    }

    #[test]
    fn refresh_keeps_missing_enabled_visible() {
        let both = vec![desc("base", "a", &[], &[]), desc("base", "b", &[], &[])];
        let mut set = ModSelectionSet::new(&both, &[sel("base/a"), sel("base/b")]).unwrap();
        let only_b = vec![desc("base", "b", &[], &[])];
        set.refresh(&only_b).unwrap();
        let entries = set.entries();
        assert_eq!(entries.len(), 2);
        let gone = entries
            .iter()
            .find(|entry| mod_selection_key(&entry.selection).unwrap() == "base/a")
            .unwrap();
        match &gone.availability {
            ModAvailability::Unavailable { reason } => {
                assert_eq!(reason, "This enabled mod is no longer installed")
            }
            ModAvailability::Available => panic!("missing package must stay visible"),
        }
        let error = set.validate().unwrap_err();
        assert!(error.contains("This enabled mod is no longer installed"), "{error}");
        // Duplicate declaration fails without swapping the map.
        let dup = vec![desc("base", "b", &[], &[]), desc("base", "b", &[], &[])];
        let error = set.refresh(&dup).unwrap_err();
        assert_eq!(error, "Duplicate mod declaration: base/b");
        assert_eq!(set.entries().len(), 2);
        // Disabling the vanished package succeeds (it is already resolved).
        set.set_enabled(&sel("base/a"), false).unwrap();
        assert_eq!(set.enabled(), &[sel("base/b")]);
        assert!(mod_selection_key(&set.enabled()[0]).unwrap() == "base/b");
    }
}
