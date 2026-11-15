// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod pickup binding kernels.
//! Port of `src/compat/qc/mod-pickups.ts` (`QcModPickups`): pickup
//! input construction, source-scalar representability, result
//! acceptance, and the gate-then-grant decision. Inventory binding
//! and observer watch stay host-side behind the `PickupHost` seam.

use std::collections::HashMap;

use quake_contracts::identity::ActorId;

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
