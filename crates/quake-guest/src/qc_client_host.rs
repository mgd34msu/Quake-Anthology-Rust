// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC client host: `checkclient` + `aim` bindings.
//! Port of `src/compat/qc/client-host.ts` (`QcClientHost`,
//! `createQcAimBinding`): reserved client range validation,
//! client snapshots (health/notarget/origin/view offset),
//! machine-identity checks, the aim eligibility kernel, and
//! dispatch against the crate's `aim_q1` policy. Scene traces
//! and actor projection answer through seams.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_world::q1_aim::{aim_q1, BodyState, Q1AimTargets};

use crate::qc_builtins::QcHostHandler;
use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};

/// Client snapshot (`Q1ClientVisibility` client leg).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSnapshot {
    pub actor: Option<ActorId>,
    pub free: bool,
    pub health: f32,
    pub notarget: bool,
    pub origin: [f32; 3],
    pub view_offset: [f32; 3],
}

/// `notarget`: flags bit 128.
pub fn is_notarget(flags: f32) -> bool {
    (flags.trunc() as i64 & 128) != 0
}

/// `QcClientHost` services seam.
pub struct ClientHostServices {
    /// `serverTime` closure (seconds).
    pub server_time: Box<dyn Fn() -> f64>,
    /// Visibility policy: `check(self origin, self view offset)`.
    pub check: Box<dyn Fn([f32; 3], [f32; 3], f64) -> Option<ActorId>>,
    /// Reference projection for a found actor.
    pub reference: Box<dyn Fn(&ActorId) -> Result<i32, String>>,
    /// Slot actor lookup for snapshots.
    pub slot_actor: Box<dyn Fn(usize) -> Option<ActorId>>,
    /// `isLive` for the actor.
    pub is_live: Box<dyn Fn(&ActorId) -> bool>,
}

/// `QcClientHost`: reserved-range gate + `checkclient` dispatch.
pub struct QcClientHost {
    entities: Rc<RefCell<QcEntityMemory>>,
    max_clients: usize,
    origin: usize,
    view_offset: usize,
    health: usize,
    flags: usize,
    services: ClientHostServices,
}

impl QcClientHost {
    /// Constructor: validates the reserved range against the
    /// entity count and resolves the client fields.
    pub fn new(
        entities: Rc<RefCell<QcEntityMemory>>,
        max_clients: usize,
        fields: &[(String, usize)],
        services: ClientHostServices,
    ) -> Result<Self, String> {
        let count = entities.borrow().count();
        if max_clients < 1 || max_clients >= count {
            return Err("invalid reserved QC client range".to_string());
        }
        let field = |name: &str| -> Result<usize, String> {
            fields
                .iter()
                .find(|(entry, _)| entry == name)
                .map(|(_, offset)| *offset)
                .ok_or_else(|| format!("missing entity field {name}"))
        };
        Ok(Self {
            origin: field("origin")?,
            view_offset: field("view_ofs")?,
            health: field("health")?,
            flags: field("flags")?,
            entities,
            max_clients,
            services,
        })
    }

    pub fn max_clients(&self) -> usize {
        self.max_clients
    }

    /// Client snapshot for one reserved slot.
    pub fn client_snapshot(&self, slot: usize) -> Result<ClientSnapshot, String> {
        let entities = self.entities.borrow();
        let reference = entities.reference(slot)? as i64;
        let actor = (self.services.slot_actor)(slot);
        let free = actor.is_none() || !(self.services.is_live)(actor.as_ref().expect("checked above"));
        Ok(ClientSnapshot {
            actor: actor.clone(),
            free,
            health: entities.read_float(reference, self.health as u64)?,
            notarget: is_notarget(entities.read_float(reference, self.flags as u64)?),
            origin: entities.read_vector(reference, self.origin as u64)?,
            view_offset: entities.read_vector(reference, self.view_offset as u64)?,
        })
    }

    fn same_machine(&self, machine: &QcMachine) -> bool {
        machine
            .entities_handle()
            .is_some_and(|handle| Rc::ptr_eq(&handle, &self.entities))
    }

    /// `checkclient` builtin.
    pub fn checkclient(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        if !self.same_machine(machine) {
            return Err(machine.fail("client builtin belongs to another QC machine"));
        }
        let self_offset = machine.global_offset("self")?;
        let self_reference = machine.get_int(self_offset) as i64;
        let origin = machine.entity_vector(self_reference, "origin")?;
        let view_offset = machine.entity_vector(self_reference, "view_ofs")?;
        let found = (self.services.check)(origin, view_offset, (self.services.server_time)());
        let value = match found {
            Some(actor) => (self.services.reference)(&actor).map_err(|error| machine.fail(&error))?,
            None => 0,
        };
        machine.return_int(value);
        Ok(())
    }

    pub fn handler(self: &Rc<Self>) -> QcHostHandler {
        let host = Rc::clone(self);
        Rc::new(move |machine: &mut QcMachine| host.checkclient(machine))
    }
}

/// Aim services seam (`createQcAimBinding` services).
pub struct AimServices {
    pub aim_threshold: Box<dyn Fn() -> f32>,
    pub teamplay: Box<dyn Fn() -> f32>,
    /// Targets in native source-slot order.
    pub targets: Box<dyn Fn() -> Vec<(ActorId, i64)>>,
    pub no_aim: Option<Box<dyn Fn(&ActorId) -> bool>>,
    pub body: Box<dyn Fn(&ActorId) -> Option<BodyState>>,
    pub trace: Box<dyn Fn(Vec3, Vec3) -> Option<ActorId>>,
}

/// Eligibility kernel (`createQcAimBinding` `eligible` leg):
/// takedamage must be 2, and teamplay excludes same-team targets.
pub fn aim_eligible(self_team: f32, target_team: f32, teamplay: f32, target_takedamage: f32) -> bool {
    if target_takedamage != 2.0 {
        return false;
    }
    teamplay == 0.0 || self_team <= 0.0 || self_team != target_team
}

/// Aim queries over the crate policy, borrowing the services.
struct AimQueries<'a> {
    self_actor: ActorId,
    references: HashMap<u32, i64>,
    self_team: f32,
    teamplay: f32,
    entity_float: &'a dyn Fn(i64, &str) -> Option<f32>,
    body: &'a dyn Fn(&ActorId) -> Option<BodyState>,
    trace: &'a dyn Fn(Vec3, Vec3) -> Option<ActorId>,
}

impl Q1AimTargets for AimQueries<'_> {
    fn body(&self, actor: &ActorId) -> Option<BodyState> {
        (self.body)(actor)
    }

    fn eligible(&self, actor: &ActorId) -> bool {
        if actor == &self.self_actor {
            return false;
        }
        let Some(reference) = self.references.get(&actor.slot()).copied() else {
            return false;
        };
        let Some(takedamage) = (self.entity_float)(reference, "takedamage") else {
            return false;
        };
        let Some(target_team) = (self.entity_float)(reference, "team") else {
            return false;
        };
        aim_eligible(self.self_team, target_team, self.teamplay, takedamage)
    }

    fn trace(&self, start: Vec3, end: Vec3) -> Option<ActorId> {
        (self.trace)(start, end)
    }
}

/// `createQcAimBinding` kernel: invokes the shared `aim_q1`
/// policy with the caller's team/takedamage gates. `no_aim`
/// short-circuits to the unchanged forward vector; PF_aim's
/// speed argument is unused (the policy reads no speed).
pub fn aim_binding(
    forward: Vec3,
    origin: Vec3,
    actor: &ActorId,
    self_team: f32,
    services: &AimServices,
    entity_float: &dyn Fn(i64, &str) -> Option<f32>,
) -> Vec3 {
    if let Some(no_aim) = &services.no_aim {
        if no_aim(actor) {
            return forward;
        }
    }
    let target_list = (services.targets)();
    let mut references: HashMap<u32, i64> = HashMap::new();
    let mut targets: Vec<ActorId> = Vec::new();
    for (target, target_reference) in &target_list {
        references.insert(target.slot(), *target_reference);
        targets.push(target.clone());
    }
    let queries = AimQueries {
        self_actor: actor.clone(),
        references,
        self_team,
        teamplay: (services.teamplay)(),
        entity_float,
        body: &services.body,
        trace: &services.trace,
    };
    aim_q1(origin, forward, (services.aim_threshold)(), &targets, &queries)
}

/// `v_forward` global read for the aim builtin.
pub fn aim_forward(machine: &QcMachine) -> Result<Vec3, QcFault> {
    let offset = machine.global_offset("v_forward")?;
    Ok(Vec3 { x: machine.get_float(offset), y: machine.get_float(offset + 1), z: machine.get_float(offset + 2) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn notarget_bit() {
        assert!(is_notarget(128.0));
        assert!(is_notarget(129.0));
        assert!(!is_notarget(127.0));
        assert!(!is_notarget(0.0));
    }

    #[test]
    fn eligibility_kernel() {
        assert!(aim_eligible(0.0, 1.0, 0.0, 2.0));
        assert!(aim_eligible(1.0, 2.0, 1.0, 2.0));
        assert!(!aim_eligible(1.0, 1.0, 1.0, 2.0));
        assert!(!aim_eligible(1.0, 2.0, 1.0, 1.0));
        assert!(aim_eligible(-1.0, 1.0, 1.0, 2.0));
    }

    #[test]
    fn reserved_range() {
        let layout = crate::qc_entities::QcEntityLayout {
            stride_bytes: 1024,
            variables_offset_bytes: 96,
            field_words: 32,
        };
        let entities = crate::qc_entities::QcEntityMemory::new(layout, 8, 4).unwrap();
        let host = QcClientHost::new(
            Rc::new(RefCell::new(entities)),
            2,
            &[("origin".to_string(), 0), ("view_ofs".to_string(), 3), ("health".to_string(), 6), ("flags".to_string(), 7)],
            ClientHostServices {
                server_time: Box::new(|| 0.0),
                check: Box::new(|_, _, _| None),
                reference: Box::new(|_| Ok(0)),
                slot_actor: Box::new(|_| None),
                is_live: Box::new(|_| false),
            },
        )
        .unwrap();
        assert_eq!(host.max_clients(), 2);
        let layout = crate::qc_entities::QcEntityLayout {
            stride_bytes: 1024,
            variables_offset_bytes: 96,
            field_words: 32,
        };
        let entities = crate::qc_entities::QcEntityMemory::new(layout, 8, 2).unwrap();
        assert!(QcClientHost::new(
            Rc::new(RefCell::new(entities)),
            2,
            &[("origin".to_string(), 0), ("view_ofs".to_string(), 3), ("health".to_string(), 6), ("flags".to_string(), 7)],
            ClientHostServices {
                server_time: Box::new(|| 0.0),
                check: Box::new(|_, _, _| None),
                reference: Box::new(|_| Ok(0)),
                slot_actor: Box::new(|_| None),
                is_live: Box::new(|_| false),
            },
        )
        .is_err());
    }

    #[test]
    fn snapshot_fields() {
        let owner = create_identity_owner("client-host");
        let actor = owner.actor(1, 0);
        let layout = crate::qc_entities::QcEntityLayout {
            stride_bytes: 1024,
            variables_offset_bytes: 96,
            field_words: 32,
        };
        let mut entities = crate::qc_entities::QcEntityMemory::new(layout, 8, 4).unwrap();
        entities.set_count(4).unwrap();
        entities.write_float(0, 6, 100.0).unwrap();
        entities.write_float(0, 7, 128.0).unwrap();
        let host = QcClientHost::new(
            Rc::new(RefCell::new(entities)),
            2,
            &[("origin".to_string(), 0), ("view_ofs".to_string(), 3), ("health".to_string(), 6), ("flags".to_string(), 7)],
            ClientHostServices {
                server_time: Box::new(|| 1.0),
                check: Box::new(|_, _, _| None),
                reference: Box::new(|_| Ok(0)),
                slot_actor: Box::new(move |slot| if slot == 0 { Some(actor.clone()) } else { None }),
                is_live: Box::new(|_| true),
            },
        )
        .unwrap();
        let snapshot = host.client_snapshot(0).unwrap();
        assert_eq!(snapshot.health, 100.0);
        assert!(snapshot.notarget);
        assert!(!snapshot.free);
    }
}
