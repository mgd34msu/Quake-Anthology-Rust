
// ---------------------------------------------------------------------------
// Mod selection set
// ---------------------------------------------------------------------------
//
// Port of `ModSelectionSet` (`content/mods/selection.ts`): a dependency-
// ordered enabled set with cycle, conflict, availability, and purpose
// checks.

use std::collections::HashMap;

/// Mod availability.
#[derive(Clone, Debug, PartialEq)]
pub enum ModAvailability {
    Available,
    Unavailable(String),
}

/// Mod description (subset of `ModDescription`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModDescription {
    pub key: String,
    pub selection: String,
    pub title: String,
    pub purpose: String,
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
    pub availability: ModAvailability,
}

/// Dependency-ordered enabled set.
#[derive(Clone, Debug, Default)]
pub struct ModSelectionSet {
    descriptions: HashMap<String, ModDescription>,
    selected: Vec<String>,
}

impl ModSelectionSet {
    pub fn new(descriptions: Vec<ModDescription>, initial: Vec<String>) -> Result<Self, String> {
        let mut set = ModSelectionSet::default();
        set.refresh(descriptions)?;
        set.restore(initial)?;
        Ok(set)
    }

    pub fn entries(&self) -> Vec<ModDescription> {
        self.descriptions.values().cloned().collect()
    }

    pub fn enabled(&self) -> Vec<String> {
        self.selected.clone()
    }

    pub fn has(&self, key: &str) -> bool {
        self.selected.iter().any(|value| value == key)
    }

    /// `refresh`: duplicate keys fail; missing enabled packages stay
    /// visible as unavailable.
    pub fn refresh(&mut self, descriptions: Vec<ModDescription>) -> Result<(), String> {
        let mut next: HashMap<String, ModDescription> = HashMap::new();
        for description in descriptions {
            if next.contains_key(&description.key) {
                return Err(format!("Duplicate mod declaration: {}", description.key));
            }
            next.insert(description.key.clone(), description);
        }
        for selection in &self.selected {
            if !next.contains_key(selection) {
                if let Some(previous) = self.descriptions.get(selection) {
                    let mut gone = previous.clone();
                    gone.availability = ModAvailability::Unavailable(
                        "This enabled mod is no longer installed".to_string(),
                    );
                    next.insert(selection.clone(), gone);
                }
            }
        }
        self.descriptions = next;
        Ok(())
    }

    pub fn restore(&mut self, selections: Vec<String>) -> Result<(), String> {
        self.selected = self.resolve(&selections)?;
        Ok(())
    }

    /// `setEnabled`: enabling resolves dependencies; disabling cascades to
    /// dependent actives.
    pub fn set_enabled(&mut self, key: &str, enabled: bool) -> Result<(), String> {
        if enabled {
            let mut next = self.selected.clone();
            next.push(key.to_string());
            self.selected = self.resolve(&next)?;
            return Ok(());
        }
        let mut removed = vec![key.to_string()];
        let mut changed = true;
        while changed {
            changed = false;
            for active in self.selected.clone() {
                let description = self.descriptions.get(&active);
                if !removed.contains(&active)
                    && description
                        .map(|description| description.requires.iter().any(|dependency| removed.contains(dependency)))
                        .unwrap_or(false)
                {
                    removed.push(active);
                    changed = true;
                }
            }
        }
        self.selected.retain(|active| !removed.contains(active));
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        self.resolve(&self.selected.clone())?;
        Ok(())
    }

    fn resolve(&self, selections: &[String]) -> Result<Vec<String>, String> {
        let mut active: Vec<String> = Vec::new();
        let mut visiting: Vec<String> = Vec::new();
        fn visit(
            set: &ModSelectionSet,
            key: &str,
            active: &mut Vec<String>,
            visiting: &mut Vec<String>,
        ) -> Result<(), String> {
            if active.contains(&key.to_string()) {
                return Ok(());
            }
            if visiting.contains(&key.to_string()) {
                return Err(format!("Mod dependency cycle: {}", visiting.join(" -> ")));
            }
            let Some(description) = set.descriptions.get(key) else {
                return Err(format!("Required mod is not installed: {key}"));
            };
            if description.purpose != "addition" {
                return Err(format!("{} defines a game type; select it as the game's rules", description.title));
            }
            if let ModAvailability::Unavailable(reason) = &description.availability {
                return Err(format!("{}: {}", description.title, reason));
            }
            visiting.push(key.to_string());
            for dependency in description.requires.clone() {
                visit(set, &dependency, active, visiting)?;
            }
            visiting.retain(|value| value != key);
            active.push(key.to_string());
            Ok(())
        }
        for selection in selections {
            visit(self, selection, &mut active, &mut visiting)?;
        }
        for key in active.clone() {
            if let Some(description) = self.descriptions.get(&key) {
                for conflict in &description.conflicts {
                    if let Some(other) = self.descriptions.get(conflict) {
                        if active.contains(conflict) {
                            return Err(format!("{} conflicts with {}", description.title, other.title));
                        }
                    }
                }
            }
        }
        Ok(active)
    }
}

#[cfg(test)]
mod tests_msel {
    use super::*;

    fn desc(key: &str, requires: &[&str], conflicts: &[&str], purpose: &str) -> ModDescription {
        ModDescription {
            key: key.to_string(),
            selection: key.to_string(),
            title: key.to_string(),
            purpose: purpose.to_string(),
            requires: requires.iter().map(|value| value.to_string()).collect(),
            conflicts: conflicts.iter().map(|value| value.to_string()).collect(),
            availability: ModAvailability::Available,
        }
    }

    #[test]
    fn dependency_order() {
        let set = ModSelectionSet::new(
            vec![desc("a", &["b"], &[], "addition"), desc("b", &[], &[], "addition")],
            vec!["a".to_string()],
        )
        .unwrap();
        assert_eq!(set.enabled(), vec!["b".to_string(), "a".to_string()]);
        assert!(set.has("a"));
        assert!(!set.has("b") == false);
    }

    #[test]
    fn cycle_and_conflict() {
        let cyclic = ModSelectionSet::new(
            vec![desc("a", &["b"], &[], "addition"), desc("b", &["a"], &[], "addition")],
            vec![],
        )
        .unwrap();
        assert!(cyclic.resolve(&["a".to_string()]).is_err());
        let conflict = ModSelectionSet::new(
            vec![desc("a", &[], &["b"], "addition"), desc("b", &[], &[], "addition")],
            vec![],
        )
        .unwrap();
        assert!(conflict.resolve(&["a".to_string(), "b".to_string()]).is_err());
    }

    #[test]
    fn disable_cascades() {
        let mut set = ModSelectionSet::new(
            vec![desc("a", &["b"], &[], "addition"), desc("b", &[], &[], "addition")],
            vec!["a".to_string()],
        )
        .unwrap();
        set.set_enabled("b", false).unwrap();
        assert!(set.enabled().is_empty());
    }

    #[test]
    fn refresh_keeps_missing() {
        let mut set = ModSelectionSet::new(vec![desc("a", &[], &[], "addition")], vec!["a".to_string()]).unwrap();
        set.refresh(vec![]).unwrap();
        let entries = set.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].availability, ModAvailability::Unavailable("This enabled mod is no longer installed".to_string()));
        assert!(set.validate().is_err());
    }
}
