// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod pickup binding kernels + live bindings.
//! Port of `src/compat/qc/mod-pickups.ts` (`QcModPickups`): pickup
//! input construction, source-scalar representability, result
//! acceptance, and the gate-then-grant decision, plus the live
//! `QcModPickupsLive` class (admit/protection/current/take/release/
//! close). Inventory binding and liveness stay host-side behind
//! the `QcPickupOperations` trait; `PickupHost` remains for the
//! stateless decision kernels.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, ClientId, OwnedActor, ProviderId};

/// Pickup decision (`OriginalPickupDecision`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupDecision {
    Accepted,
    Refused,
}

/// Pickup binding operation (`definition.operation`).
#[derive(Clone, Debug, PartialEq)]
pub enum PickupOperation {
    /// `boolean-grant`: a single grant call; nonzero accepts.
    BooleanGrant { grant: String },
    /// `gate-then-grant`: gate then grant; `grant_accepts == "always"`
    /// accepts regardless of the grant result.
    GateThenGrant {
        gate: String,
        grant: String,
        grant_accepts: bool,
    },
}

/// Pickup rule declaration (`ModPickupRule<ModSourceCall>` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupRule {
    pub id: String,
    pub offered: Vec<String>,
    pub operation: PickupOperation,
}

/// Host seam for pickup binding: live-client admission, inventory
/// rule binding, and source-call invocation. The live `ModHostServices`
/// (actors/clients/inventory) answers these closures in the app crate.
pub struct PickupHost {
    /// Whether the actor is a live canonical client (`admit` guard).
    pub is_live_client: Box<dyn Fn(&ActorId) -> bool>,
    /// Invoke a source call by function name; returns its result.
    pub invoke: Box<dyn Fn(&str, &HashMap<String, f64>) -> f64>,
}

/// Pickup input set (`pickup` inputs in `take`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupInputs {
    pub self_actor: ActorId,
    pub other: ActorId,
    pub item: String,
    pub time: f64,
    pub count: f64,
    pub has_count: f64,
    pub dropped: f64,
}

/// `take`: builds the pickup inputs with source-scalar checks.
/// `count` is the override amount (0 without); `time` is seconds.
pub fn pickup_inputs(
    actor: &ActorId,
    pickup: &ActorId,
    item: &str,
    count_override: Option<f64>,
    time_seconds: f64,
    dropped: bool,
) -> Result<PickupInputs, String> {
    let count = count_override.unwrap_or(0.0);
    if !count.is_finite() || (count as f32) as f64 != count || !(time_seconds as f32).is_finite() {
        return Err("QC pickup input exceeds its source scalar ABI".to_string());
    }
    Ok(PickupInputs {
        self_actor: actor.clone(),
        other: pickup.clone(),
        item: item.to_string(),
        time: time_seconds,
        count,
        has_count: if count_override.is_some() { 1.0 } else { 0.0 },
        dropped: if dropped { 1.0 } else { 0.0 },
    })
}

/// `accepts`: a finite nonzero result accepts.
pub fn pickup_accepts(value: f64) -> Result<bool, String> {
    if !value.is_finite() {
        return Err("QC pickup returned a non-finite source result".to_string());
    }
    Ok(value != 0.0)
}

/// `take` decision: evaluates gate then grant against the host.
pub fn pickup_decision(rule: &PickupRule, inputs: &PickupInputs, host: &PickupHost) -> Result<PickupDecision, String> {
    let scalars: HashMap<String, f64> = HashMap::from([
        ("time".to_string(), inputs.time),
        ("pickup-count".to_string(), inputs.count),
        ("pickup-has-count".to_string(), inputs.has_count),
        ("pickup-dropped".to_string(), inputs.dropped),
    ]);
    match &rule.operation {
        PickupOperation::BooleanGrant { grant } => {
            let result = (host.invoke)(grant, &scalars);
            Ok(if pickup_accepts(result)? { PickupDecision::Accepted } else { PickupDecision::Refused })
        }
        PickupOperation::GateThenGrant { gate, grant, grant_accepts } => {
            let gate_result = (host.invoke)(gate, &scalars);
            if !pickup_accepts(gate_result)? {
                return Ok(PickupDecision::Refused);
            }
            let result = (host.invoke)(grant, &scalars);
            if *grant_accepts || pickup_accepts(result)? {
                Ok(PickupDecision::Accepted)
            } else {
                Ok(PickupDecision::Refused)
            }
        }
    }
}

/// `admit` guard: writer presence requires a live canonical client.
pub fn pickup_admissible(host: &PickupHost, actor: &ActorId) -> Result<(), String> {
    if !(host.is_live_client)(actor) {
        return Err("QC pickups require a live canonical client".to_string());
    }
    Ok(())
}

/// `takes` offer guard: recipient, live pickup, and offered item.
pub fn pickup_offer_valid(actor: &ActorId, recipient: &ActorId, pickup_live: bool, offered: &[String], item: &str) -> bool {
    actor == recipient && pickup_live && offered.iter().any(|entry| entry == item)
}

/// Duplicate-id guard for pickup declarations (`mod-validation.ts`).
pub fn validate_pickup_ids(rules: &[PickupRule]) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    let mut items = std::collections::HashSet::new();
    for rule in rules {
        if rule.id.is_empty()
            || !ids.insert(rule.id.clone())
            || rule.offered.is_empty()
            || std::collections::HashSet::<&str>::from_iter(rule.offered.iter().map(String::as_str)).len() != rule.offered.len()
            || rule.offered.iter().any(|item| items.contains(item))
        {
            return Err("QC pickups require clients, unique rule ids and distinct offered items".to_string());
        }
        for item in &rule.offered {
            items.insert(item.clone());
        }
    }
    Ok(())
}

// -----------------------------------------------------------------
// LIVE LAYER: QcModPickups (compat/qc/mod-pickups.ts live layer)
// Host seams are the `QcPickupOperations` trait only where TS is
// host-shaped (owned clients, inventory binding, source invocation).
// Admit/protection/current/take/release/close are live over the
// kernels above: per-actor rule caching, inventory-binding rollback,
// gate-then-grant decisions with post-gate liveness recheck, and
// aggregated cleanup.
// -----------------------------------------------------------------

/// Pickup write resource (`PickupWrites`): inventory vs protection channel.
#[derive(Clone, Debug, PartialEq)]
pub enum LivePickupWrite {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// Pickup rule declaration with write resources (`ModPickupRule`).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePickupRule {
    pub id: String,
    pub offered: Vec<String>,
    pub operation: PickupOperation,
    pub writes: Vec<LivePickupWrite>,
}

/// Pickup offer as seen by the live layer (`OriginalPickupOffer` subset).
/// `time_seconds` is the seconds clock the scalar ABI consumes; `count`
/// is the override amount (`None` for the default count).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePickupOffer {
    pub recipient: ActorId,
    pub pickup: ActorId,
    pub item: String,
    pub time_seconds: f64,
    pub count: Option<f64>,
    pub dropped: bool,
}

/// Admitted pickup binding (`Entry`): the live canonical client plus
/// the inventory binding taken at admission, if any.
#[derive(Clone, Debug)]
pub struct LivePickupEntry {
    pub client: ClientId,
    pub owner: OwnedActor,
    pub inventory_bound: bool,
}

/// Live host seam: owned-client lookup, pickup liveness, inventory
/// binding/unbinding, and source-call invocation. The live `ModHostServices`
/// (actors/clients/inventory) answers these in the app crate.
pub trait QcPickupOperations {
    /// `services.actors.resolveOwned`.
    fn resolve_owned(&self, actor: &ActorId) -> Option<OwnedActor>;
    /// `services.clients.forActor`.
    fn client_for_actor(&self, actor: &ActorId) -> Option<ClientId>;
    /// `services.clients.actor`.
    fn actor_for_client(&self, client: &ClientId) -> Option<ActorId>;
    /// `services.actors.isLive`.
    fn is_live(&self, actor: &ActorId) -> bool;
    /// `services.inventory.bindPickup`: bind inventory rules for the owner.
    fn bind_pickup(&mut self, owner: &OwnedActor, provider: &str, rules: &[LivePickupRule]) -> Result<(), String>;
    /// Release the inventory binding taken at admission.
    fn unbind_pickup(&mut self, owner: &OwnedActor) -> Result<(), String>;
    /// `operations.invoke`: invoke a source call by name; returns its result.
    fn invoke(&mut self, call: &str, scalars: &HashMap<String, f64>) -> f64;
}

/// Live `QcModPickups`: per-actor admitted clients + cached rules.
#[derive(Clone, Debug)]
pub struct QcModPickupsLive {
    provider: ProviderId,
    definitions: Vec<LivePickupRule>,
    entries: HashMap<ActorId, LivePickupEntry>,
    rules: HashMap<ActorId, Vec<LivePickupRule>>,
}

impl QcModPickupsLive {
    pub fn new(provider: ProviderId, definitions: Vec<LivePickupRule>) -> Self {
        Self { provider, definitions, entries: HashMap::new(), rules: HashMap::new() }
    }

    /// `admit`: bind inventory rules for a live canonical client.
    /// A re-admission of the same actor is a no-op; a failed bind
    /// rolls the fresh entry back before the error propagates.
    pub fn admit(&mut self, actor: &ActorId, host: &mut impl QcPickupOperations) -> Result<(), String> {
        if self.entries.contains_key(actor) {
            return Ok(());
        }
        let live_client = || "QC pickups require a live canonical client".to_string();
        let owner = host.resolve_owned(actor).ok_or_else(live_client)?;
        let client = host.client_for_actor(actor).ok_or_else(live_client)?;
        if host.actor_for_client(&client) != Some(actor.clone()) {
            return Err(live_client());
        }
        self.entries.insert(actor.clone(), LivePickupEntry { client, owner: owner.clone(), inventory_bound: false });
        let inventory_rules: Vec<LivePickupRule> = self
            .actor_rules(actor)
            .into_iter()
            .filter(|rule| rule.writes.iter().any(|write| matches!(write, LivePickupWrite::Inventory { .. })))
            .collect();
        if !inventory_rules.is_empty() {
            if let Err(error) = host.bind_pickup(&owner, &self.provider, &inventory_rules) {
                self.entries.remove(actor);
                self.rules.remove(actor);
                return Err(error);
            }
            if let Some(entry) = self.entries.get_mut(actor) {
                entry.inventory_bound = true;
            }
        }
        Ok(())
    }

    /// `protection`: rules writing the given protection channel.
    pub fn protection(&mut self, actor: &ActorId, channel: &str) -> Vec<LivePickupRule> {
        self.actor_rules(actor)
            .into_iter()
            .filter(|rule| {
                rule.writes.iter().any(|write| matches!(write, LivePickupWrite::Protection { channel: c } if c == channel))
            })
            .collect()
    }

    /// `actorRules`: per-actor cached rule view.
    pub fn actor_rules(&mut self, actor: &ActorId) -> Vec<LivePickupRule> {
        if let Some(cached) = self.rules.get(actor) {
            return cached.clone();
        }
        let cloned = self.definitions.clone();
        self.rules.insert(actor.clone(), cloned.clone());
        cloned
    }

    /// `current`: the admitted binding is still the live canonical client.
    pub fn current(&self, actor: &ActorId, host: &impl QcPickupOperations) -> bool {
        let Some(entry) = self.entries.get(actor) else {
            return false;
        };
        host.is_live(actor)
            && host.client_for_actor(actor) == Some(entry.client.clone())
            && host.actor_for_client(&entry.client) == Some(actor.clone())
    }

    /// `take`: gate-then-grant (or boolean-grant) over the host.
    /// `observer_current` is the `OriginalPickupExecution.current()` leg.
    pub fn take(
        &mut self,
        actor: &ActorId,
        rule_id: &str,
        offer: &LivePickupOffer,
        observer_current: bool,
        host: &mut impl QcPickupOperations,
    ) -> Result<PickupDecision, String> {
        let differs = || "QC pickup invocation differs from its admitted source binding".to_string();
        if !self.entries.contains_key(actor)
            || !observer_current
            || !self.current(actor, &*host)
            || offer.recipient != *actor
            || !host.is_live(&offer.pickup)
        {
            return Err(differs());
        }
        let rules = self.actor_rules(actor);
        let rule = rules.iter().find(|rule| rule.id == rule_id).ok_or_else(differs)?;
        if !rule.offered.contains(&offer.item) {
            return Err(differs());
        }
        let inputs = pickup_inputs(actor, &offer.pickup, &offer.item, offer.count, offer.time_seconds, offer.dropped)?;
        let scalars: HashMap<String, f64> = HashMap::from([
            ("time".to_string(), inputs.time),
            ("pickup-count".to_string(), inputs.count),
            ("pickup-has-count".to_string(), inputs.has_count),
            ("pickup-dropped".to_string(), inputs.dropped),
        ]);
        match &rule.operation {
            PickupOperation::BooleanGrant { grant } => {
                let result = host.invoke(grant, &scalars);
                Ok(if pickup_accepts(result)? { PickupDecision::Accepted } else { PickupDecision::Refused })
            }
            PickupOperation::GateThenGrant { gate, grant, grant_accepts } => {
                let gate_result = host.invoke(gate, &scalars);
                if !pickup_accepts(gate_result)? {
                    return Ok(PickupDecision::Refused);
                }
                if !observer_current || !self.current(actor, &*host) || !host.is_live(&offer.pickup) {
                    return Ok(PickupDecision::Refused);
                }
                let result = host.invoke(grant, &scalars);
                Ok(if *grant_accepts || pickup_accepts(result)? { PickupDecision::Accepted } else { PickupDecision::Refused })
            }
        }
    }

    /// `release`: unbind the inventory binding; errors aggregate.
    pub fn release(&mut self, actor: &ActorId, host: &mut impl QcPickupOperations) -> Result<(), String> {
        let Some(entry) = self.entries.remove(actor) else {
            return Ok(());
        };
        self.rules.remove(actor);
        if entry.inventory_bound {
            if let Err(error) = host.unbind_pickup(&entry.owner) {
                return Err(format!("QC pickup release failed: {error}"));
            }
        }
        Ok(())
    }

    /// `close`: release every admitted actor; errors aggregate.
    pub fn close(&mut self, host: &mut impl QcPickupOperations) -> Result<(), String> {
        self.rules.clear();
        let actors: Vec<ActorId> = self.entries.keys().cloned().collect();
        let mut errors: Vec<String> = Vec::new();
        for actor in &actors {
            if let Err(error) = self.release(actor, host) {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("QC pickup close failed: {}", errors.join("; ")))
        }
    }

    pub fn is_admitted(&self, actor: &ActorId) -> bool {
        self.entries.contains_key(actor)
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn test_host(accept: f64) -> PickupHost {
        PickupHost {
            is_live_client: Box::new(|_| true),
            invoke: Box::new(move |_, _| accept),
        }
    }

    #[test]
    fn inputs_carry_scalars() {
        let owner = create_identity_owner("pickups");
        let actor = owner.actor(1, 0);
        let pickup = owner.actor(2, 0);
        let inputs = pickup_inputs(&actor, &pickup, "q1:item_rockets", Some(25.0), 3.5, true).unwrap();
        assert_eq!(inputs.count, 25.0);
        assert_eq!(inputs.has_count, 1.0);
        assert_eq!(inputs.dropped, 1.0);
        assert_eq!(inputs.item, "q1:item_rockets");
        let inputs = pickup_inputs(&actor, &pickup, "q1:item_rockets", None, 3.5, false).unwrap();
        assert_eq!(inputs.count, 0.0);
        assert_eq!(inputs.has_count, 0.0);
    }

    #[test]
    fn inputs_reject_unrepresentable() {
        let owner = create_identity_owner("pickups");
        let actor = owner.actor(1, 0);
        let pickup = owner.actor(2, 0);
        assert!(pickup_inputs(&actor, &pickup, "x", Some(f64::INFINITY), 0.0, false).is_err());
        assert!(pickup_inputs(&actor, &pickup, "x", Some(0.0), f64::INFINITY, false).is_err());
    }

    #[test]
    fn decision_thresholds() {
        let owner = create_identity_owner("pickups");
        let actor = owner.actor(1, 0);
        let pickup = owner.actor(2, 0);
        let inputs = pickup_inputs(&actor, &pickup, "x", None, 0.0, false).unwrap();
        let boolean = PickupRule {
            id: "r".to_string(),
            offered: vec!["x".to_string()],
            operation: PickupOperation::BooleanGrant { grant: "g".to_string() },
        };
        assert_eq!(pickup_decision(&boolean, &inputs, &test_host(1.0)).unwrap(), PickupDecision::Accepted);
        assert_eq!(pickup_decision(&boolean, &inputs, &test_host(0.0)).unwrap(), PickupDecision::Refused);
        assert!(pickup_decision(&boolean, &inputs, &test_host(f64::NAN)).is_err());
        let gate = PickupRule {
            id: "r".to_string(),
            offered: vec!["x".to_string()],
            operation: PickupOperation::GateThenGrant {
                gate: "gate".to_string(),
                grant: "grant".to_string(),
                grant_accepts: true,
            },
        };
        assert_eq!(pickup_decision(&gate, &inputs, &test_host(0.0)).unwrap(), PickupDecision::Refused);
    }

    #[test]
    fn gate_then_grant_always_accepts() {
        let owner = create_identity_owner("pickups");
        let actor = owner.actor(1, 0);
        let pickup = owner.actor(2, 0);
        let inputs = pickup_inputs(&actor, &pickup, "x", None, 0.0, false).unwrap();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let calls_counter = std::rc::Rc::clone(&calls);
        let host = PickupHost {
            is_live_client: Box::new(|_| true),
            invoke: Box::new(move |name, _| {
                calls_counter.set(calls_counter.get() + 1);
                if name == "gate" { 1.0 } else { 0.0 }
            }),
        };
        let rule = PickupRule {
            id: "r".to_string(),
            offered: vec!["x".to_string()],
            operation: PickupOperation::GateThenGrant {
                gate: "gate".to_string(),
                grant: "grant".to_string(),
                grant_accepts: true,
            },
        };
        assert_eq!(pickup_decision(&rule, &inputs, &host).unwrap(), PickupDecision::Accepted);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn offer_and_admission_guards() {
        let owner = create_identity_owner("pickups");
        let actor = owner.actor(1, 0);
        let other = owner.actor(2, 0);
        let offered = vec!["a".to_string(), "b".to_string()];
        assert!(pickup_offer_valid(&actor, &actor, true, &offered, "a"));
        assert!(!pickup_offer_valid(&actor, &other, true, &offered, "a"));
        assert!(!pickup_offer_valid(&actor, &actor, false, &offered, "a"));
        assert!(!pickup_offer_valid(&actor, &actor, true, &offered, "z"));
        let host = test_host(1.0);
        assert!(pickup_admissible(&host, &actor).is_ok());
        let dead = PickupHost {
            is_live_client: Box::new(|_| false),
            invoke: Box::new(|_, _| 1.0),
        };
        assert!(pickup_admissible(&dead, &actor).is_err());
    }

    #[test]
    fn id_validation() {
        let rule = |id: &str, offered: Vec<&str>| PickupRule {
            id: id.to_string(),
            offered: offered.into_iter().map(str::to_string).collect(),
            operation: PickupOperation::BooleanGrant { grant: "g".to_string() },
        };
        assert!(validate_pickup_ids(&[rule("a", vec!["x"]), rule("b", vec!["y"])]).is_ok());
        assert!(validate_pickup_ids(&[rule("a", vec!["x"]), rule("a", vec!["y"])]).is_err());
        assert!(validate_pickup_ids(&[rule("", vec!["x"])]).is_err());
        assert!(validate_pickup_ids(&[rule("a", vec![])]).is_err());
        assert!(validate_pickup_ids(&[rule("a", vec!["x", "x"])]).is_err());
        assert!(validate_pickup_ids(&[rule("a", vec!["x"]), rule("b", vec!["x"])]).is_err());
    }
}
