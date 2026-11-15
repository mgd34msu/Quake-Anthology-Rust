// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod client bindings.
//! Port of `src/compat/qvm/mod-clients.ts` (`QvmModClientBindings`):
//! source slots belong to this component; every use resolves the
//! live destination identity. The memory-backed part ported here is
//! the slot registry (lowest free slot, capacity bound), the
//! liveness/identity checks, the admitted set, frame iteration in
//! slot order, and checkpoint/restore/forget. Destination services
//! (userinfo, commands, player state) arrive as closure seams.

use std::collections::BTreeMap;

/// One source client slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientSlot {
    pub actor: u64,
    pub slot: usize,
    pub admitted: bool,
}

/// Registry over destination client identity checks.
#[derive(Clone, Debug, Default)]
pub struct ModClientBindings {
    entries: BTreeMap<u64, ClientSlot>,
    client_of: BTreeMap<u64, Option<u64>>,
    maximum: usize,
}

impl ModClientBindings {
    pub fn new(maximum: usize) -> Self {
        Self { entries: BTreeMap::new(), client_of: BTreeMap::new(), maximum }
    }

    /// Record the destination client for an actor.
    pub fn track(&mut self, actor: u64, client: Option<u64>) {
        self.client_of.insert(actor, client);
    }

    pub fn has(&self, actor: u64) -> bool {
        self.entries.contains_key(&actor)
    }

    /// Live requires the destination identity to round-trip.
    pub fn live(&self, actor: u64, actor_of_client: &dyn Fn(u64) -> Option<u64>) -> bool {
        let Some(entry) = self.entries.get(&actor) else {
            return false;
        };
        let client = self.client_of.get(&actor).copied().flatten();
        let _ = entry;
        match client {
            None => false,
            Some(client) => actor_of_client(client) == Some(actor),
        }
    }

    pub fn admitted(&self, actor: u64) -> bool {
        self.entries.get(&actor).map_or(false, |entry| entry.admitted)
    }

    /// Lowest free source slot, respecting reserved slots.
    pub fn slot(&mut self, actor: u64, reserved: &[usize]) -> Result<usize, String> {
        if let Some(entry) = self.entries.get(&actor) {
            return self.require(actor).map(|entry| entry.slot);
        }
        let mut used: Vec<usize> = self.entries.values().map(|entry| entry.slot).collect();
        used.extend(reserved.iter().copied());
        let mut slot = 0usize;
        while used.contains(&slot) {
            slot += 1;
        }
        if slot >= self.maximum {
            return Err("QVM component source client capacity exceeded".to_string());
        }
        self.entries.insert(actor, ClientSlot { actor, slot, admitted: false });
        Ok(slot)
    }

    /// Destination identity must be live.
    pub fn require(
        &self,
        actor: u64,
        actor_of_client: &dyn Fn(u64) -> Option<u64>,
    ) -> Result<ClientSlot, String> {
        let entry = self.entries.get(&actor).copied();
        let client = self.client_of.get(&actor).copied().flatten();
        match (entry, client) {
            (Some(entry), Some(client))
                if actor_of_client(client) == Some(actor) =>
            {
                Ok(entry)
            }
            _ => Err("QVM component client identity is no longer live".to_string()),
        }
    }

    /// Admit: project, then run admit calls once.
    pub fn admit(&mut self, actor: u64, project: &mut dyn FnMut(u64), run_calls: &mut dyn FnMut()) -> Result<(), String> {
        let slot = self.slot(actor, &[])?;
        let _ = slot;
        project(actor);
        let entry = self.require(actor, &|_| Some(actor))?;
        if !entry.admitted {
            self.entries.insert(actor, ClientSlot { actor, slot: entry.slot, admitted: true });
            run_calls();
        }
        Ok(())
    }

    /// Admitted live clients in slot order, for frame iteration.
    pub fn frame_order(&self, actor_of_client: &dyn Fn(u64) -> Option<u64>) -> Vec<u64> {
        let mut entries: Vec<ClientSlot> = self
            .entries
            .values()
            .copied()
            .filter(|entry| entry.admitted && self.live(entry.actor, actor_of_client))
            .collect();
        entries.sort_by_key(|entry| entry.slot);
        entries.iter().map(|entry| entry.actor).collect()
    }

    pub fn players(&self, actor_of_client: &dyn Fn(u64) -> Option<u64>) -> Result<Vec<ClientSlot>, String> {
        self.entries
            .values()
            .map(|entry| self.require(entry.actor, actor_of_client))
            .collect()
    }

    pub fn checkpoint(&self, applications_open: bool) -> Result<Vec<ClientSlot>, String> {
        if applications_open {
            return Err("Cannot save during QVM component input application".to_string());
        }
        Ok(self.entries.values().copied().collect())
    }

    pub fn restore(&mut self, entries: &[ClientSlot]) {
        self.entries.clear();
        for entry in entries {
            self.entries.insert(entry.actor, *entry);
        }
    }

    pub fn forget(&mut self, actor: u64) {
        self.entries.remove(&actor);
    }

    pub fn close(&mut self) {
        self.entries.clear();
    }

    pub fn slot_of(&self, actor: u64) -> Option<usize> {
        self.entries.get(&actor).map(|entry| entry.slot)
    }

    pub fn actor_at(&self, slot: usize, actor_of_client: &dyn Fn(u64) -> Option<u64>) -> Option<u64> {
        self.entries
            .values()
            .find(|entry| entry.slot == slot)
            .and_then(|entry| self.require(entry.actor, actor_of_client).ok())
            .map(|entry| entry.actor)
    }
}

/// `angleWord` used when projecting absolute aim into the source
/// command (mod-clients.ts `getUserCommand`).
pub fn aim_angle_word(degrees: f32, delta: i32) -> i32 {
    ((degrees * 65536.0 / 360.0) as i64 & 0xffff) as i32 - delta
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clients() -> ModClientBindings {
        let mut clients = ModClientBindings::new(4);
        clients.track(10, Some(100));
        clients.track(11, Some(101));
        clients.track(12, Some(102));
        clients
    }

    fn back() -> impl Fn(u64) -> Option<u64> {
        |client| match client {
            100 => Some(10),
            101 => Some(11),
            102 => Some(12),
            _ => None,
        }
    }

    #[test]
    fn slots_allocate_lowest_free() {
        let mut clients = clients();
        assert_eq!(clients.slot(10, &[]).unwrap(), 0);
        assert_eq!(clients.slot(11, &[1, 2]).unwrap(), 3);
        assert_eq!(clients.slot(11, &[]).unwrap(), 3);
        assert!(clients.slot(12, &[0, 1, 2, 3]).is_err());
        assert_eq!(clients.slot_of(10), Some(0));
        assert_eq!(clients.actor_at(3, &back()), Some(11));
        assert_eq!(clients.actor_at(1, &back()), None);
    }

    #[test]
    fn liveness_and_admission() {
        let mut clients = clients();
        clients.slot(10, &[]).unwrap();
        assert!(clients.live(10, &back()));
        assert!(!clients.live(999, &back()));
        let mut calls = 0;
        clients
            .admit(10, &mut |_| {}, &mut || calls += 1)
            .unwrap();
        assert!(clients.admitted(10));
        assert_eq!(calls, 1);
        clients
            .admit(10, &mut |_| {}, &mut || calls += 1)
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(clients.frame_order(&back()), vec![10]);
        // Identity lost: actor_of_client no longer round-trips.
        assert!(clients.require(10, &|_| None).is_err());
        let saved = clients.checkpoint(false).unwrap();
        assert!(clients.checkpoint(true).is_err());
        clients.restore(&saved);
        assert!(clients.has(10));
        clients.forget(10);
        assert!(!clients.has(10));
    }

    #[test]
    fn aim_words_project() {
        assert_eq!(aim_angle_word(90.0, 0), 16384);
        assert_eq!(aim_angle_word(0.0, 100), -100);
    }
}
