// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod client bindings.
//! Port of `src/compat/qc/mod-clients.ts` (`QcModClientBindings`):
//! reserved source-slot allocation, admit/userinfo/disconnect
//! lifecycle, userinfo reads and info-string splicing, per-frame
//! liveness gates, and checkpoint/restore validation. Canonical
//! client services answer through the `ClientServices` seam.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, ClientId};

/// Client binding services seam (`ModClientServices`).
pub struct ClientServices {
    /// `forActor`: canonical client for an actor.
    pub for_actor: Box<dyn Fn(&ActorId) -> Option<ClientId>>,
    /// `actor`: canonical actor for a client.
    pub actor_for_client: Box<dyn Fn(&ClientId) -> Option<ActorId>>,
    /// `clients`: every live canonical client actor.
    pub clients: Box<dyn Fn() -> Vec<ActorId>>,
    /// `project`: reserve the source slot for the actor.
    pub project: Box<dyn Fn(&ActorId)>,
    /// `invoke`: run one source call for the actor.
    pub invoke: Box<dyn Fn(&QcClientCall, &ActorId)>,
    /// Lifecycle hooks run on admit after source admission.
    pub reserve: Option<Box<dyn Fn(&ActorId)>>,
    pub admitted: Option<Box<dyn Fn(&ActorId)>>,
    /// `release`: release bindings; `"released"` drops the entry.
    pub release: Box<dyn Fn(&ActorId) -> &'static str>,
}

/// One source call (`ModSourceCall` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct QcClientCall {
    pub function: String,
}

/// Client lifecycle declaration (`declaration.clients` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientDeclaration {
    pub maximum: usize,
    pub admit: Vec<QcClientCall>,
    pub userinfo: Vec<QcClientCall>,
    pub disconnect: Vec<QcClientCall>,
    pub frame: Vec<QcClientCall>,
}

/// Client slot record (`QcModClientSlot`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSlot {
    pub actor: ActorId,
    pub slot: usize,
    pub admitted: bool,
}

#[derive(Clone, Debug)]
struct Entry {
    actor: ActorId,
    client: Option<ClientId>,
    slot: usize,
    admitted: bool,
}

/// `QcModClientBindings`.
pub struct QcModClientTable {
    services: ClientServices,
    declaration: ClientDeclaration,
    entries: HashMap<ActorId, Entry>,
}

impl QcModClientTable {
    pub fn new(services: ClientServices, declaration: ClientDeclaration) -> Self {
        Self { services, declaration, entries: HashMap::new() }
    }

    pub fn admitted(&self, actor: &ActorId) -> bool {
        self.entries.get(actor).is_some_and(|entry| entry.admitted)
    }

    /// `slot`: allocates the lowest free reserved slot.
    pub fn slot(&mut self, actor: &ActorId) -> Result<Option<usize>, String> {
        let client = (self.services.for_actor)(actor);
        if client.is_none() {
            return Ok(self.entries.get(actor).map(|entry| entry.slot));
        }
        if let Some(entry) = self.entries.get(actor) {
            return Ok(Some(entry.slot));
        }
        let used: HashSet<usize> = self.entries.values().map(|entry| entry.slot).collect();
        let mut slot = 1usize;
        while used.contains(&slot) {
            slot += 1;
        }
        if slot > self.declaration.maximum {
            return Err("QuakeC component source client capacity exceeded".to_string());
        }
        self.entries.insert(
            actor.clone(),
            Entry { actor: actor.clone(), client, slot, admitted: false },
        );
        Ok(Some(slot))
    }

    fn require(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some(entry) = self.entries.get(actor).cloned() else {
            return Err("QuakeC component client identity is no longer live".to_string());
        };
        let Some(client) = (self.services.for_actor)(actor) else {
            return Err("QuakeC component client identity is no longer live".to_string());
        };
        if let Some(known) = &entry.client {
            if known != &client {
                return Err("QuakeC component client identity is no longer live".to_string());
            }
        }
        if (self.services.actor_for_client)(&client).as_ref() != Some(actor) {
            return Err("QuakeC component client identity is no longer live".to_string());
        }
        if entry.client.is_none() {
            if let Some(stored) = self.entries.get_mut(actor) {
                stored.client = Some(client);
            }
        }
        Ok(())
    }

    fn invoke(&mut self, calls: &[QcClientCall], actor: &ActorId) -> Result<(), String> {
        for call in calls {
            self.require(actor)?;
            (self.services.invoke)(call, actor);
        }
        Ok(())
    }

    /// `admit`: reserve, project, then run source admission once.
    pub fn admit(&mut self, actor: &ActorId) -> Result<(), String> {
        if self.slot(actor)?.is_none() {
            return Err("QuakeC component admission requires a live client".to_string());
        }
        self.require(actor)?;
        if let Some(reserve) = &self.services.reserve {
            reserve(actor);
        }
        (self.services.project)(actor);
        let needs_admit = !self.admitted(actor);
        if needs_admit {
            if let Some(entry) = self.entries.get_mut(actor) {
                entry.admitted = true;
            }
            let admit_calls = self.declaration.admit.clone();
            self.invoke(&admit_calls, actor)?;
        }
        if let Some(admitted) = &self.services.admitted {
            admitted(actor);
        }
        Ok(())
    }

    /// `userinfo` event: admit then run source userinfo calls.
    pub fn userinfo_event(&mut self, actor: &ActorId) -> Result<(), String> {
        self.admit(actor)?;
        let calls = self.declaration.userinfo.clone();
        self.invoke(&calls, actor)
    }

    /// Disconnect event: run source disconnect calls, then release.
    pub fn disconnect(&mut self, actor: &ActorId) -> Result<(), String> {
        if self.entries.contains_key(actor) {
            self.require(actor)?;
            let calls = self.declaration.disconnect.clone();
            self.invoke(&calls, actor)?;
            if (self.services.release)(actor) == "released" {
                self.entries.remove(actor);
            }
        }
        Ok(())
    }

    /// `frame`: runs frame calls while the entry stays live.
    /// Returns whether the slot held a client entry.
    pub fn frame(&mut self, slot: usize) -> bool {
        if slot < 1 || slot > self.declaration.maximum {
            return false;
        }
        let Some(entry) = self.entries.values().find(|value| value.slot == slot).cloned() else {
            return false;
        };
        let live = |table: &QcModClientTable| -> bool {
            let Some(current) = table.entries.get(&entry.actor) else {
                return false;
            };
            if current.slot != entry.slot || !current.admitted {
                return false;
            }
            let Some(client) = (table.services.for_actor)(&entry.actor) else {
                return false;
            };
            if let Some(known) = &current.client {
                if known != &client {
                    return false;
                }
            }
            (table.services.actor_for_client)(&client).as_ref() == Some(&entry.actor)
        };
        if live(self) {
            let calls = self.declaration.frame.clone();
            for call in &calls {
                if !live(self) {
                    break;
                }
                (self.services.invoke)(call, &entry.actor);
            }
        }
        true
    }

    /// `userinfo` info-string read (`infoValueForKey`): first match.
    pub fn userinfo(&mut self, actor: &ActorId, key: &str, userinfo: &str) -> Result<String, String> {
        self.require(actor)?;
        if self.entries.get(actor).is_some_and(|entry| entry.client.is_none()) {
            return Err("QuakeC component userinfo requires a restored client".to_string());
        }
        Ok(info_value(userinfo, key))
    }

    /// `setUserinfo`: splices or removes one key; rejects delimiters.
    pub fn set_userinfo(&mut self, actor: &ActorId, key: &str, value: &str, userinfo: &str) -> Result<String, String> {
        if value.contains('\\') || value.contains('\0') {
            return Err("QuakeC component userinfo field cannot contain a delimiter or NUL".to_string());
        }
        self.require(actor)?;
        if self.entries.get(actor).is_some_and(|entry| entry.client.is_none()) {
            return Err("QuakeC component userinfo requires a restored client".to_string());
        }
        Ok(splice_userinfo(userinfo, key, value))
    }

    pub fn checkpoint(&self) -> Vec<ClientSlot> {
        let mut slots: Vec<ClientSlot> = self
            .entries
            .values()
            .map(|entry| ClientSlot { actor: entry.actor.clone(), slot: entry.slot, admitted: entry.admitted })
            .collect();
        slots.sort_by_key(|entry| entry.slot);
        slots
    }

    /// `restore`: validates slot range and duplicates.
    pub fn restore(&mut self, slots: &[ClientSlot]) -> Result<(), String> {
        self.entries.clear();
        let mut seen_slots = HashSet::new();
        for entry in slots {
            if entry.slot < 1
                || entry.slot > self.declaration.maximum
                || !seen_slots.insert(entry.slot)
                || self.entries.contains_key(&entry.actor)
            {
                return Err("Invalid saved QuakeC component client mapping".to_string());
            }
            let client = (self.services.for_actor)(&entry.actor);
            self.entries.insert(
                entry.actor.clone(),
                Entry { actor: entry.actor.clone(), client, slot: entry.slot, admitted: entry.admitted },
            );
        }
        Ok(())
    }

    pub fn forget(&mut self, actor: &ActorId) {
        self.entries.remove(actor);
    }

    pub fn close(&mut self) {
        self.entries.clear();
    }
}

/// `infoValueForKey`: first `\key\value` pair.
pub fn info_value(userinfo: &str, key: &str) -> String {
    let fields: Vec<&str> = userinfo.split('\\').collect();
    let mut index = if fields.first().is_some_and(|field| field.is_empty()) { 1 } else { 0 };
    while index + 1 < fields.len() {
        if fields[index] == key {
            return fields[index + 1].to_string();
        }
        index += 2;
    }
    String::new()
}

/// `setUserinfo` splice: drops the old key, appends the new value.
pub fn splice_userinfo(userinfo: &str, key: &str, value: &str) -> String {
    let fields: Vec<&str> = userinfo.split('\\').collect();
    let mut result: Vec<&str> = Vec::new();
    let mut index = if fields.first().is_some_and(|field| field.is_empty()) { 1 } else { 0 };
    while index + 1 < fields.len() {
        if fields[index] != key {
            result.push(fields[index]);
            result.push(fields[index + 1]);
        }
        index += 2;
    }
    if !value.is_empty() {
        result.push(key);
        result.push(value);
    }
    if result.is_empty() {
        String::new()
    } else {
        format!("\\{}", result.join("\\"))
    }
}

/// Userinfo key validation (`mod-validation.ts` userinfo leg).
pub fn userinfo_key_valid(key: &str) -> bool {
    !key.is_empty() && !key.contains('\\') && !key.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn table(maximum: usize) -> QcModClientTable {
        let owner = create_identity_owner("clients");
        let actors: Vec<(ActorId, ClientId)> = (0..8)
            .map(|index| (owner.actor(index + 1, 0), owner.client(index + 1, 0)))
            .collect();
        let by_actor: HashMap<ActorId, ClientId> = actors.iter().map(|(actor, client)| (actor.clone(), client.clone())).collect();
        let by_client: HashMap<ClientId, ActorId> = actors.iter().map(|(actor, client)| (client.clone(), actor.clone())).collect();
        let clients: Vec<ActorId> = actors.iter().map(|(actor, _)| actor.clone()).collect();
        let admit_call = QcClientCall { function: "ClientBegin".to_string() };
        QcModClientTable::new(
            ClientServices {
                for_actor: Box::new(move |actor: &ActorId| by_actor.get(actor).cloned()),
                actor_for_client: Box::new(move |client: &ClientId| by_client.get(client).cloned()),
                clients: Box::new(move || clients.clone()),
                project: Box::new(|_| {}),
                invoke: Box::new(|_, _| {}),
                reserve: None,
                admitted: None,
                release: Box::new(|_| "released"),
            },
            ClientDeclaration { maximum, admit: vec![admit_call], userinfo: vec![], disconnect: vec![], frame: vec![] },
        )
    }

    #[test]
    fn slot_allocation_lowest_free() {
        let owner = create_identity_owner("clients");
        let mut table = table(2);
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        let third = owner.actor(3, 0);
        assert_eq!(table.slot(&first).unwrap(), Some(1));
        assert_eq!(table.slot(&second).unwrap(), Some(2));
        assert!(table.slot(&third).is_err());
        table.forget(&first);
        assert_eq!(table.slot(&third).unwrap(), Some(1));
    }

    #[test]
    fn admit_once() {
        let owner = create_identity_owner("clients");
        let mut table = table(4);
        let actor = owner.actor(1, 0);
        table.admit(&actor).unwrap();
        assert!(table.admitted(&actor));
        table.admit(&actor).unwrap();
        assert!(table.admitted(&actor));
    }

    #[test]
    fn frame_slots() {
        let owner = create_identity_owner("clients");
        let mut table = table(4);
        let actor = owner.actor(1, 0);
        assert!(!table.frame(1));
        table.admit(&actor).unwrap();
        assert!(table.frame(1));
        assert!(!table.frame(99));
        assert!(!table.frame(0));
    }

    #[test]
    fn info_splice() {
        assert_eq!(info_value("\\name\\Hero\\team\\red", "name"), "Hero");
        assert_eq!(info_value("\\name\\Hero", "missing"), "");
        assert_eq!(splice_userinfo("\\name\\Hero\\team\\red", "team", "blue"), "\\name\\Hero\\team\\blue");
        assert_eq!(splice_userinfo("\\name\\Hero\\team\\red", "team", ""), "\\name\\Hero");
        assert_eq!(splice_userinfo("", "team", "red"), "\\team\\red");
    }

    #[test]
    fn restore_validates() {
        let owner = create_identity_owner("clients");
        let mut table = table(2);
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        assert!(table.restore(&[ClientSlot { actor: first.clone(), slot: 1, admitted: true }]).is_ok());
        assert!(table.restore(&[ClientSlot { actor: first.clone(), slot: 1, admitted: true }, ClientSlot { actor: second.clone(), slot: 1, admitted: false }]).is_err());
        assert!(table.restore(&[ClientSlot { actor: first.clone(), slot: 0, admitted: false }]).is_err());
        assert!(table.restore(&[ClientSlot { actor: first.clone(), slot: 3, admitted: false }]).is_err());
    }

    #[test]
    fn key_rules() {
        assert!(userinfo_key_valid("name"));
        assert!(!userinfo_key_valid(""));
        assert!(!userinfo_key_valid("a\\b"));
    }
}
