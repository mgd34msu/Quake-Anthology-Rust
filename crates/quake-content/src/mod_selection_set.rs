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

use quake_contracts::mods::{
    mod_selection_key, ModAvailability, ModDescription, ModPurpose, ModSelection,
};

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
            .filter_map(|key| {
                active
                    .get(key)
                    .map(|description| description.selection.clone())
            })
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
