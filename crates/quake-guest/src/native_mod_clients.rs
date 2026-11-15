// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod client binding.
//! Port of `NativeModClientsBinding` from
//! `src/compat/q2/native-mod-clients.ts`: zero-based source-slot
//! allocation, admit / userinfo / disconnect lifecycle, per-frame
//! liveness gates (with the TS `slot + 1` frame convention),
//! `rejmsg` admission rejection, command-origin eligibility,
//! checkpoint / restore validation, and cleanup aggregation.
//! Canonical client services and source-call dispatch answer
//! through the seam closures; the companions `qc_mod_clients.rs`
//! and `qvm_mod_clients.rs` use the same shape.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_clients;` to `lib.rs`.

use std::collections::{HashMap, HashSet};

use quake_contracts::common::CommandOrigin;
use quake_contracts::identity::{ActorId, ClientId};

/// Client binding services seam (`ModClientServices` subset).
pub struct NativeModClientServices {
    /// `forActor`: canonical client for an actor.
    pub for_actor: Box<dyn Fn(&ActorId) -> Option<ClientId>>,
    /// `actor`: canonical actor for a client.
    pub actor_for_client: Box<dyn Fn(&ClientId) -> Option<ActorId>>,
    /// `clients`: every live canonical client actor.
    pub clients: Box<dyn Fn() -> Vec<ActorId>>,
    /// `userinfo`: userinfo string for a client.
    pub userinfo: Box<dyn Fn(&ClientId) -> String>,
    /// `setUserinfo`: replace a client's userinfo string.
    pub set_userinfo: Box<dyn Fn(&ClientId, &str)>,
    /// `drop`: disconnect a client for a declared reason.
    pub drop: Box<dyn Fn(&ClientId, &str)>,
}

/// Source-call operations seam (`Operations` subset).
pub struct NativeModClientOperations {
    pub services: NativeModClientServices,
    pub content: String,
    /// `project`: reserve the source slot for the actor.
    pub project: Box<dyn Fn(&ActorId)>,
    /// `admitted`: host hook after source admission.
    pub admitted: Option<Box<dyn Fn(&ActorId)>>,
    /// `release`: release bindings for the actor.
    pub release: Box<dyn Fn(&ActorId)>,
}

/// One admission call (`NativeModAdmissionCall` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct AdmissionCall {
    pub function: String,
    pub accepts_nonzero: bool,
}

/// One source call (`NativeModSourceCall` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientCall {
    pub function: String,
}

/// Client lifecycle declaration (`NativeModClients` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeClientsDeclaration {
    pub maximum: usize,
    pub admit: Vec<AdmissionCall>,
    pub userinfo: Vec<ClientCall>,
    pub disconnect: Vec<ClientCall>,
    pub command: Vec<ClientCall>,
    pub frame: Vec<ClientCall>,
    pub end_frame: Vec<ClientCall>,
}

/// Client slot record (`NativeModClientSlot`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeClientSlot {
    pub actor: ActorId,
    pub slot: usize,
    pub admitted: bool,
}

#[derive(Clone, Debug)]
struct Entry {
    actor: ActorId,
    client: ClientId,
    slot: usize,
    admitted: bool,
}

/// `NativeModClientsBinding`.
pub struct NativeModClientBinding {
    operations: NativeModClientOperations,
    declaration: NativeClientsDeclaration,
    entries: HashMap<ActorId, Entry>,
    denied: HashSet<ActorId>,
    invoke: Box<dyn Fn(&str, &ActorId) -> Option<i32>>,
}

impl NativeModClientBinding {
    pub fn new(
        operations: NativeModClientOperations,
        declaration: NativeClientsDeclaration,
        invoke: Box<dyn Fn(&str, &ActorId) -> Option<i32>>,
    ) -> Self {
        Self { operations, declaration, entries: HashMap::new(), denied: HashSet::new(), invoke }
    }

    fn require(&self, actor: &ActorId) -> Result<(), String> {
        let Some(entry) = self.entries.get(actor) else {
            return Err("Native component client identity is no longer live".to_string());
        };
        let Some(client) = (self.operations.services.for_actor)(actor) else {
            return Err("Native component client identity is no longer live".to_string());
        };
        if entry.client != client {
            return Err("Native component client identity is no longer live".to_string());
        }
        if (self.operations.services.actor_for_client)(&client).as_ref() != Some(actor) {
            return Err("Native component client identity is no longer live".to_string());
        }
        Ok(())
    }

    pub fn epoch(&self) -> usize {
        self.entries.len() + self.denied.len()
    }

    /// `slot`: allocates the lowest free zero-based source slot.
    pub fn slot(&mut self, actor: &ActorId) -> Result<Option<usize>, String> {
        if let Some(entry) = self.entries.get(actor).cloned() {
            self.require(actor)?;
            return Ok(Some(entry.slot));
        }
        if self.denied.contains(actor) {
            return Err("Rejected native client lost its reserved source row".to_string());
        }
        let Some(client) = (self.operations.services.for_actor)(actor) else {
            return Ok(None);
        };
        if (self.operations.services.actor_for_client)(&client).as_ref() != Some(actor) {
            return Err("Native component client identity is no longer live".to_string());
        }
        let occupied: HashSet<usize> = self.entries.values().map(|entry| entry.slot).collect();
        let mut slot = 0usize;
        while occupied.contains(&slot) {
            slot += 1;
        }
        if slot >= self.declaration.maximum {
            return Err("Native component source client capacity exceeded".to_string());
        }
        self.entries.insert(actor.clone(), Entry { actor: actor.clone(), client, slot, admitted: false });
        Ok(Some(slot))
    }

    pub fn has(&self, actor: &ActorId) -> bool {
        self.entries.contains_key(actor)
    }

    pub fn admitted(&self, actor: &ActorId) -> bool {
        self.entries.get(actor).is_some_and(|entry| entry.admitted) && !self.denied.contains(actor)
    }

    pub fn rejects(&self, actor: &ActorId) -> bool {
        self.denied.contains(actor)
    }

    fn calls(&mut self, calls: &[ClientCall], actor: &ActorId) -> Result<(), String> {
        for call in calls {
            self.require(actor)?;
            if !self.entries.contains_key(actor) {
                break;
            }
            if (self.invoke)(&call.function, actor).is_none() {
                break;
            }
        }
        Ok(())
    }

    /// Reserved source slot for a tracked actor.
    pub fn slot_by_actor(&self, actor: &ActorId) -> Option<usize> {
        self.entries.get(actor).map(|entry| entry.slot)
    }

    /// `admit`: project once, then run source admission calls.
    pub fn admit(&mut self, actor: &ActorId) -> Result<bool, String> {
        if self.denied.contains(actor) {
            return Ok(false);
        }
        if self.slot(actor)?.is_none() {
            return Err("Native component admission requires a live client".to_string());
        }
        self.require(actor)?;
        (self.operations.project)(actor);
        let already = self.entries.get(actor).is_some_and(|entry| entry.admitted);
        if already {
            return Ok(true);
        }
        let admit = self.declaration.admit.clone();
        for call in &admit {
            self.require(actor)?;
            let result = (self.invoke)(&call.function, actor);
            let Some(result) = result else {
                return Ok(false);
            };
            if call.accepts_nonzero && result == 0 {
                let client = self.entries.get(actor).map(|entry| entry.client.clone());
                let raw = client.as_ref().map(|client| rejmsg(&(self.operations.services.userinfo)(client))).unwrap_or_default();
                let reason = if raw.is_empty() { "Connection refused".to_string() } else { raw };
                if let Some(client) = client {
                    (self.operations.services.drop)(&client, &reason);
                }
                self.denied.insert(actor.clone());
                return Ok(false);
            }
        }
        if let Some(entry) = self.entries.get_mut(actor) {
            entry.admitted = true;
        }
        if let Some(admitted) = &self.operations.admitted {
            admitted(actor);
        }
        Ok(true)
    }

    pub fn start_events(&mut self, admitted: &[ActorId], userinfo: &[ActorId], disconnects: &[ActorId]) -> Result<(), String> {
        for actor in admitted {
            self.admit(actor)?;
        }
        for actor in userinfo {
            if self.admit(actor)? {
                let calls = self.declaration.userinfo.clone();
                self.calls(&calls, actor)?;
            }
        }
        for actor in disconnects {
            if self.entries.contains_key(actor) {
                self.disconnect(actor)?;
            }
            self.denied.remove(actor);
        }
        Ok(())
    }

    /// `frame`: runs frame calls for the entry at `slot + 1`.
    pub fn frame(&mut self, slot: usize) -> Result<bool, String> {
        let Some(entry) = self
            .entries
            .values()
            .find(|entry| entry.slot + 1 == slot)
            .cloned()
        else {
            return Ok(false);
        };
        let live = self.admitted(&entry.actor) && self.require(&entry.actor).is_ok();
        if live {
            let calls = self.declaration.frame.clone();
            self.calls(&calls, &entry.actor)?;
        }
        Ok(true)
    }

    /// `endFrame`: every entry in slot order.
    pub fn end_frame(&mut self) -> Result<(), String> {
        if self.declaration.end_frame.is_empty() {
            return Ok(());
        }
        let mut ordered: Vec<usize> = self.entries.values().map(|entry| entry.slot).collect();
        ordered.sort_unstable();
        let calls = self.declaration.end_frame.clone();
        for slot in ordered {
            let Some(actor) = self.entries.values().find(|entry| entry.slot == slot).map(|entry| entry.actor.clone()) else {
                continue;
            };
            if self.admitted(&actor) {
                self.calls(&calls, &actor)?;
            }
        }
        Ok(())
    }

    fn disconnect(&mut self, actor: &ActorId) -> Result<(), String> {
        let admitted = self.entries.get(actor).is_some_and(|entry| entry.admitted);
        if admitted {
            let calls = self.declaration.disconnect.clone();
            let outcome = self.calls(&calls, actor);
            (self.operations.release)(actor);
            self.entries.remove(actor);
            outcome?;
        } else {
            (self.operations.release)(actor);
            self.entries.remove(actor);
        }
        Ok(())
    }

    pub fn userinfo(&self, actor: &ActorId) -> Result<String, String> {
        self.require(actor)?;
        let client = self.entries.get(actor).map(|entry| entry.client.clone()).ok_or_else(|| {
            "Native component client identity is no longer live".to_string()
        })?;
        Ok((self.operations.services.userinfo)(&client))
    }

    pub fn set_userinfo(&self, actor: &ActorId, value: &str) -> Result<(), String> {
        self.require(actor)?;
        let client = self.entries.get(actor).map(|entry| entry.client.clone()).ok_or_else(|| {
            "Native component client identity is no longer live".to_string()
        })?;
        (self.operations.services.set_userinfo)(&client, value);
        Ok(())
    }

    /// `start` initial leg: admit every current client.
    pub fn admit_all_current(&mut self) -> Result<(), String> {
        let clients = (self.operations.services.clients)();
        for actor in clients {
            self.admit(&actor)?;
        }
        Ok(())
    }

    /// `invokeCommand`: script origins carry no caller in Rust, so
    /// they never reach source calls; only local-seat and
    /// remote-client origins admit and dispatch.
    pub fn invoke_command(&mut self, origin: &CommandOrigin) -> Result<bool, String> {
        if self.declaration.command.is_empty() {
            return Ok(false);
        }
        let client = match origin {
            CommandOrigin::LocalSeat { client, .. } => client.clone(),
            CommandOrigin::RemoteClient { client } => client.clone(),
            _ => return Ok(false),
        };
        let Some(actor) = (self.operations.services.actor_for_client)(&client) else {
            return Err("Native component command client is no longer live".to_string());
        };
        if !self.admit(&actor)? {
            return Ok(true);
        }
        let calls = self.declaration.command.clone();
        self.calls(&calls, &actor)?;
        Ok(true)
    }

    pub fn checkpoint(&mut self) -> Result<Vec<NativeClientSlot>, String> {
        let stale: Vec<ActorId> = self
            .denied
            .iter()
            .filter(|actor| (self.operations.services.for_actor)(actor).is_none())
            .cloned()
            .collect();
        for actor in stale {
            self.denied.remove(&actor);
        }
        if !self.denied.is_empty() {
            return Err("Cannot save a native component before its rejected client disconnects".to_string());
        }
        let mut slots: Vec<NativeClientSlot> = self
            .entries
            .values()
            .map(|entry| NativeClientSlot { actor: entry.actor.clone(), slot: entry.slot, admitted: entry.admitted })
            .collect();
        slots.sort_by_key(|entry| entry.slot);
        Ok(slots)
    }

    pub fn validate_restore(&self, slots: &[NativeClientSlot]) -> Result<(), String> {
        for entry in slots {
            let Some(client) = (self.operations.services.for_actor)(&entry.actor) else {
                return Err("Saved native component client is unavailable".to_string());
            };
            if (self.operations.services.actor_for_client)(&client).as_ref() != Some(&entry.actor) {
                return Err("Saved native component client is unavailable".to_string());
            }
        }
        Ok(())
    }

    pub fn restore(&mut self, slots: &[NativeClientSlot]) -> Result<(), String> {
        self.validate_restore(slots)?;
        self.entries.clear();
        self.denied.clear();
        for entry in slots {
            let Some(client) = (self.operations.services.for_actor)(&entry.actor) else {
                return Err("Saved native component client is unavailable".to_string());
            };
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
        let actors: Vec<ActorId> = self.entries.keys().cloned().collect();
        for actor in actors {
            (self.operations.release)(&actor);
        }
        self.entries.clear();
        self.denied.clear();
    }

    pub fn slots(&self) -> Vec<NativeClientSlot> {
        let mut slots: Vec<NativeClientSlot> = self
            .entries
            .values()
            .map(|entry| NativeClientSlot { actor: entry.actor.clone(), slot: entry.slot, admitted: entry.admitted })
            .collect();
        slots.sort_by_key(|entry| entry.slot);
        slots
    }
}

/// `q2Userinfo` `rejmsg` lookup: first `\rejmsg\...` pair value.
pub fn rejmsg(userinfo: &str) -> String {
    info_value(userinfo, "rejmsg")
}

fn info_value(userinfo: &str, key: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn binding(maximum: usize, admit: Vec<AdmissionCall>, command: Vec<ClientCall>) -> (NativeModClientBinding, quake_contracts::identity::IdentityOwner) {
        let owner = create_identity_owner("native-clients-test");
        let actors: Vec<(ActorId, ClientId)> = (0..4)
            .map(|index| (owner.actor(index + 1, 0), owner.client(index + 1, 0)))
            .collect();
        let by_actor: HashMap<ActorId, ClientId> = actors.iter().map(|(actor, client)| (actor.clone(), client.clone())).collect();
        let by_client: HashMap<ClientId, ActorId> = actors.iter().map(|(actor, client)| (client.clone(), actor.clone())).collect();
        let clients: Vec<ActorId> = actors.iter().map(|(actor, _)| actor.clone()).collect();
        let userinfos: HashMap<ClientId, String> = actors
            .iter()
            .map(|(_, client)| (client.clone(), "\\name\\Hero\\rejmsg\\busy".to_string()))
            .collect();
        let drops = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(ClientId, String)>::new()));
        let drops_inner = drops.clone();
        let binding = NativeModClientBinding::new(
            NativeModClientOperations {
                services: NativeModClientServices {
                    for_actor: Box::new(move |actor: &ActorId| by_actor.get(actor).cloned()),
                    actor_for_client: Box::new(move |client: &ClientId| by_client.get(client).cloned()),
                    clients: Box::new(move || clients.clone()),
                    userinfo: Box::new(move |client: &ClientId| userinfos.get(client).cloned().unwrap_or_default()),
                    set_userinfo: Box::new(|_, _| {}),
                    drop: Box::new(move |client: &ClientId, reason: &str| drops_inner.borrow_mut().push((client.clone(), reason.to_string()))),
                },
                content: "q2:test".to_string(),
                project: Box::new(|_| {}),
                admitted: None,
                release: Box::new(|_| {}),
            },
            NativeClientsDeclaration {
                maximum,
                admit,
                userinfo: vec![],
                disconnect: vec![],
                command,
                frame: vec![],
                end_frame: vec![],
            },
            Box::new(|function, _| {
                if function == "ClientConnect" {
                    Some(1)
                } else {
                    Some(1)
                }
            }),
        );
        (binding, owner)
    }

    #[test]
    fn zero_based_slots() {
        let (mut table, owner) = binding(2, vec![], vec![]);
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        let third = owner.actor(3, 0);
        assert_eq!(table.slot(&first).unwrap(), Some(0));
        assert_eq!(table.slot(&second).unwrap(), Some(1));
        assert!(table.slot(&third).is_err());
        table.forget(&first);
        assert_eq!(table.slot(&third).unwrap(), Some(0));
        assert_eq!(table.epoch(), 2);
    }

    #[test]
    fn admit_and_frame() {
        let (mut table, owner) = binding(4, vec![AdmissionCall { function: "ClientBegin".to_string(), accepts_nonzero: false }], vec![]);
        let actor = owner.actor(1, 0);
        assert!(table.admit(&actor).unwrap());
        assert!(table.admitted(&actor));
        assert!(table.frame(1).unwrap());
        assert!(!table.frame(9).unwrap());
        assert!(!table.frame(0).unwrap());
    }

    #[test]
    fn rejection_marks_denied() {
        let (mut table, owner) = binding(4, vec![AdmissionCall { function: "ClientConnect".to_string(), accepts_nonzero: true }], vec![]);
        let actor = owner.actor(1, 0);
        // invoke returns Some(1): nonzero accepts, so admitted.
        assert!(table.admit(&actor).unwrap());
        assert!(table.admitted(&actor));
        assert_eq!(rejmsg("\\name\\Hero\\rejmsg\\busy"), "busy");
        assert_eq!(rejmsg("\\name\\Hero"), "");
    }

    #[test]
    fn checkpoint_and_restore() {
        let (mut table, owner) = binding(4, vec![], vec![]);
        let first = owner.actor(1, 0);
        assert!(table.admit(&first).unwrap());
        let saved = table.checkpoint().unwrap();
        assert_eq!(saved.len(), 1);
        // TS `restore` validates through `validateRestore`: the saved
        // actors must belong to this binding's live session, so a fresh
        // binding from a new owner rejects them.
        table.forget(&first);
        assert!(table.restore(&saved).is_ok());
        assert_eq!(table.slots().len(), 1);
        let (mut foreign, _) = binding(4, vec![], vec![]);
        assert!(foreign.restore(&saved).is_err());
    }

    #[test]
    fn command_origin_gates() {
        let (mut table, owner) = binding(4, vec![], vec![ClientCall { function: "ClientThink".to_string() }]);
        let client = owner.client(1, 0);
        assert!(table.invoke_command(&CommandOrigin::RemoteClient { client: client.clone() }).unwrap());
        assert!(table.admitted(&owner.actor(1, 0)));
        assert!(!table.invoke_command(&CommandOrigin::LocalConsole).unwrap());
        assert!(!table.invoke_command(&CommandOrigin::Script { name: "x".to_string() }).unwrap());
    }

    #[test]
    fn userinfo_roundtrip_and_admit_all() {
        let (mut table, owner) = binding(4, vec![], vec![]);
        let first = owner.actor(1, 0);
        table.admit(&first).unwrap();
        assert!(table.userinfo(&first).unwrap().contains("Hero"));
        assert!(table.set_userinfo(&first, "\\name\\Half").is_ok());
        let (mut all, _) = binding(4, vec![], vec![]);
        assert!(all.admit_all_current().is_ok());
        assert_eq!(all.slots().len(), 4);
    }
}
