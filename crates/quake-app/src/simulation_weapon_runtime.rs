// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior runtime.
//! Port of `src/app/bootstrap/simulation/weapon-behavior-runtime.ts`.

use std::collections::{HashMap, HashSet};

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
}

impl SimulationWeaponBehaviors {
    pub fn new(prepared: &[PreparedWeaponBehavior]) -> Result<Self, String> {
        let mut roles = HashSet::new();
        let mut definitions = HashMap::new();
        let mut sources = HashMap::new();
        let mut deferred = Vec::new();
        for entry in prepared {
            if !roles.insert(entry.role.clone()) {
                return Err(format!("Multiple selected trajectory behaviors for {}", entry.role));
            }
            definitions.insert(entry.id.clone(), entry.definition.clone());
            if entry.kind != "quakec" {
                deferred.push(entry.id.clone());
                continue;
            }
            sources.insert(entry.id.clone(), entry.kind.clone());
        }
        let ready = deferred.is_empty();
        Ok(Self {
            definitions,
            sources,
            deferred,
            ready,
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
        Ok(())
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

    /// Checkpoint version gate (rerelease-native requires async capture).
    pub fn checkpoint(&self) -> Result<i64, String> {
        if !self.ready || self.sources.values().any(|kind| kind == "rerelease-native") {
            return Err("Native weapon components require asynchronous checkpoint capture".to_string());
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_uniqueness_and_ready_gate() {
        let first = PreparedWeaponBehavior {
            id: "a".to_string(),
            role: "rocket".to_string(),
            kind: "quakec".to_string(),
            definition: "rocket".to_string(),
        };
        let duplicate = PreparedWeaponBehavior {
            id: "b".to_string(),
            role: "rocket".to_string(),
            kind: "quakec".to_string(),
            definition: "rocket".to_string(),
        };
        assert!(SimulationWeaponBehaviors::new(&[first.clone(), duplicate]).is_err());
        let mut runtime = SimulationWeaponBehaviors::new(&[first]).unwrap();
        assert!(runtime.ready());
        assert_eq!(runtime.launch("rocket").unwrap(), Some("a".to_string()));
        assert_eq!(runtime.launch("plasma").unwrap(), None);
        assert_eq!(runtime.checkpoint().unwrap(), 1);
    }
}
