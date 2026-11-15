// SPDX-License-Identifier: GPL-2.0-or-later
//! Client command bindings.
//! Port of `src/input/client-commands.ts`
//! (`ClientCommandBindings`): owner-scoped command claims with
//! activate/deactivate install state.

/// Owner registration.
#[derive(Clone, Debug, Default)]
pub struct ClientCommandOwner {
    pub seat: u32,
    pub names: Vec<String>,
    pub with_handler: bool,
}

/// `ClientCommandBindings` claim state.
#[derive(Clone, Debug, Default)]
pub struct ClientCommandBindings {
    owners: Vec<ClientCommandOwner>,
    installed: Vec<String>,
    active: bool,
}

impl ClientCommandBindings {
    pub fn new() -> Self {
        Self::default()
    }

    /// `createOwner`.
    pub fn create_owner(&mut self, seat: u32, handler: Option<String>, valid_seat: bool) -> Result<usize, String> {
        if !valid_seat {
            return Err("Client commands require a local seat".to_string());
        }
        self.owners.push(ClientCommandOwner {
            seat,
            names: Vec::new(),
            with_handler: handler.is_some(),
        });
        Ok(self.owners.len() - 1)
    }

    pub fn register(&mut self, owner: usize, name: &str) -> Result<(), String> {
        let Some(entry) = self.owners.get_mut(owner) else {
            return Err("Client command owner is retired".to_string());
        };
        let key = name.to_lowercase();
        if !entry.names.contains(&key) {
            entry.names.push(key.clone());
        }
        if self.active && !self.installed.contains(&key) {
            self.installed.push(key);
        }
        Ok(())
    }

    pub fn remove(&mut self, owner: usize, name: &str) {
        let key = name.to_lowercase();
        if let Some(entry) = self.owners.get_mut(owner) {
            entry.names.retain(|existing| existing != &key);
        }
        if !self.owners.iter().any(|entry| entry.names.contains(&key)) {
            self.installed.retain(|existing| existing != &key);
        }
    }

    /// `publishSeats`: retire owners whose seat vanished.
    pub fn publish_seats(&mut self, seats: &[u32]) {
        self.owners.retain(|owner| seats.contains(&owner.seat));
        let used: Vec<String> = self
            .owners
            .iter()
            .flat_map(|owner| owner.names.clone())
            .collect();
        self.installed.retain(|installed| used.contains(installed));
    }

    pub fn activate(&mut self) {
        if self.active {
            return;
        }
        self.active = true;
        for owner in self.owners.clone() {
            for name in owner.names {
                if !self.installed.contains(&name) {
                    self.installed.push(name);
                }
            }
        }
    }

    pub fn deactivate(&mut self) {
        self.active = false;
        self.installed.clear();
    }

    pub fn installed(&self) -> &[String] {
        &self.installed
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_bindings() {
        let mut bindings = ClientCommandBindings::new();
        assert!(bindings.create_owner(1, Some("h".to_string()), false).is_err());
        let owner = bindings.create_owner(1, None, true).unwrap();
        bindings.register(owner, "Kill").unwrap();
        bindings.activate();
        assert!(bindings.is_active());
        assert_eq!(bindings.installed().to_vec(), vec!["kill"]);
        bindings.publish_seats(&[]);
        assert!(bindings.installed().is_empty());
        bindings.deactivate();
        assert!(!bindings.is_active());
    }
}
