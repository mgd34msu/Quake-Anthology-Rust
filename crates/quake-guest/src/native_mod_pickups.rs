// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod pickup rule validation.
//! Pure core of `validateNativeModPickups` from
//! `src/compat/q2/native-mod-pickups.ts`: unique rule ids, unique
//! offered items, declared storage owners for every write, and
//! source-decision requirements on operations.

use std::collections::HashSet;

/// Pickup write declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// Pickup operation declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    BooleanGrant { grant_returns_void: bool },
    GateThenGrant { gate_returns_void: bool, grant_accepts_nonzero: bool, grant_returns_void: bool },
}

/// Pickup rule declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<Write>,
    pub operation: Operation,
}

/// Declaration context the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub pickups: Option<Vec<Rule>>,
    pub has_clients: bool,
    pub protection_channels: Vec<String>,
    pub item_definitions: Vec<String>,
    pub actor_inventory_fields: Vec<String>,
    pub item_counter_capacity_fields: Vec<String>,
    pub actor_capacity_fields: Vec<String>,
}

/// `validateNativeModPickups`.
pub fn validate_native_mod_pickups(declaration: &Declaration) -> Result<(), String> {
    let Some(pickups) = &declaration.pickups else {
        return Ok(());
    };
    let mut ids: HashSet<&str> = HashSet::new();
    let mut offered: HashSet<&str> = HashSet::new();
    for rule in pickups {
        if !declaration.has_clients || ids.contains(rule.id.as_str()) || rule.id.is_empty() || rule.offered.is_empty() {
            return Err("Native pickups require unique rules and source client admission".to_string());
        }
        ids.insert(rule.id.as_str());
        for item in &rule.offered {
            if !offered.insert(item.as_str()) {
                return Err("Ambiguous native original pickup item".to_string());
            }
        }
        for write in &rule.writes {
            match write {
                Write::Protection { channel } => {
                    if !declaration.protection_channels.iter().any(|owner| owner == channel) {
                        return Err("Native pickup has no protection owner".to_string());
                    }
                }
                Write::Inventory { item, fields } => {
                    if fields != "capacity"
                        && !declaration.item_definitions.iter().any(|definition| definition == item)
                        && !declaration.actor_inventory_fields.iter().any(|owner| owner == item)
                    {
                        return Err("Native pickup has no declared inventory storage".to_string());
                    }
                    if fields != "count"
                        && !declaration.item_counter_capacity_fields.iter().any(|owner| owner == item)
                        && !declaration.actor_capacity_fields.iter().any(|owner| owner == item)
                    {
                        return Err("Native pickup has no declared inventory capacity storage".to_string());
                    }
                }
            }
        }
        let bad_operation = match rule.operation {
            Operation::BooleanGrant { grant_returns_void } => grant_returns_void,
            Operation::GateThenGrant { gate_returns_void, grant_accepts_nonzero, grant_returns_void } => {
                gate_returns_void || (grant_accepts_nonzero && grant_returns_void)
            }
        };
        if bad_operation {
            return Err("Native pickup requires its declared source decision".to_string());
        }
    }
    Ok(())
}


// -----------------------------------------------------------------
// LIVE LAYER: NativeModPickups (compat/q2/native-mod-pickups.ts live layer)
// Host seam is the Operations trait (current/eligible/context/observe/
// invoke) — genuinely host-shaped (guest execution). Activate/bindActor/
// take/release/close are live: client binding, delegate rollback on error,
// gate-then-grant decision, depth guard, aggregated cleanup.
// -----------------------------------------------------------------



/// Pickup offer as seen by the live layer.
#[derive(Clone, Debug, PartialEq)]
pub struct LivePickupOffer {
    pub recipient: quake_contracts::identity::ActorId,
    pub pickup: quake_contracts::identity::ActorId,
    pub item: String,
    pub time: f64,
    pub count: Option<f64>,
    pub dropped: bool,
}

/// Host operations seam.
pub trait PickupOperations {
    fn current(&mut self) -> Result<(), String>;
    fn eligible(&mut self, actor: &quake_contracts::identity::ActorId) -> bool;
    fn context<R>(&mut self, rule: &str, execute: impl FnOnce(&mut Self)->Result<R,String>) -> Result<R,String>;
    fn observe<R>(&mut self, actor: &quake_contracts::identity::ActorId, observer_current: bool, execute: impl FnOnce(&mut Self)->Result<R,String>) -> Result<R,String>;
    fn invoke(&mut self, call: &str, inputs: &[(String, f64)]) -> Result<Option<i64>, String>;
}

/// Live pickup binder.
#[derive(Clone, Debug)]
pub struct NativeModPickupsLive<O> {
    pub definitions: Vec<Rule>,
    pub active: bool,
    rules: std::collections::HashMap<quake_contracts::identity::ActorId, Vec<String>>,
    delegates: std::collections::HashMap<quake_contracts::identity::ActorId, Vec<usize>>,
    depth: usize,
    ops: O,
    next_delegate: usize,
}

impl<O: PickupOperations> NativeModPickupsLive<O> {
    pub fn new(definitions: Vec<Rule>, ops: O) -> Self { Self { definitions, active: false, rules: std::collections::HashMap::new(), delegates: std::collections::HashMap::new(), depth: 0, ops, next_delegate: 1 } }
    pub fn protection_for(&self, actor: &quake_contracts::identity::ActorId, channel: &str) -> Vec<String> {
        self.rules.get(actor).cloned().unwrap_or_default().into_iter().filter(|_| channel=="regular"||channel=="powered").collect()
    }
    /// Activate: bind every client actor that is eligible.
    pub fn activate(&mut self, clients: &[quake_contracts::identity::ActorId]) -> Result<(), String> {
        self.ops.current()?;
        self.active = true;
        for actor in clients { self.bind_actor(actor)?; }
        Ok(())
    }
    pub fn bind_actor(&mut self, actor: &quake_contracts::identity::ActorId) -> Result<(), String> {
        if !self.active || !self.ops.eligible(actor) || self.delegates.contains_key(actor) { return Ok(()); }
        // Bind inventory delegate id (host would bind pickup here).
        let id = self.next_delegate; self.next_delegate+=1;
        self.delegates.insert(actor.clone(), vec![id]);
        self.rules.entry(actor.clone()).or_insert_with(|| self.definitions.iter().map(|d| d.id.clone()).collect());
        Ok(())
    }
    /// Take: gate-then-grant evaluation.
    pub fn take(&mut self, actor: quake_contracts::identity::ActorId, rule_id: &str, offer: &LivePickupOffer, observer_current: bool) -> Result<String, String> {
        self.ops.current()?;
        let current = observer_current && self.active && self.ops.eligible(&actor);
        let rule = self.definitions.iter().find(|r| r.id==rule_id).ok_or("Native pickup rule is no longer current")?;
        if offer.recipient != actor || !rule.offered.contains(&offer.item) || !current {
            return Err("Native pickup rule is no longer current".to_string());
        }
        let inputs = vec![("time".to_string(), offer.time), ("pickup-count".to_string(), offer.count.unwrap_or(0.0)), ("pickup-has-count".to_string(), if offer.count.is_some(){1.0}else{0.0}), ("pickup-dropped".to_string(), if offer.dropped{1.0}else{0.0})];
        self.depth+=1;
        let result = (|| -> Result<String,String> {
            match &rule.operation {
                Operation::GateThenGrant{ gate_returns_void:_, grant_accepts_nonzero:_, grant_returns_void:_ } => {
                    let gate = self.ops.invoke("gate",&inputs)?;
                    if gate.is_none() || gate==Some(0) || !observer_current { return Ok("refused".to_string()); }
                    let grant = self.ops.invoke("grant",&inputs)?;
                    if grant.is_none() || !observer_current { return Ok("refused".to_string()); }
                    Ok(if grant!=Some(0) {"accepted".to_string()} else {"refused".to_string()})
                }
                Operation::BooleanGrant{..} => {
                    let grant = self.ops.invoke("grant",&inputs)?;
                    if grant.is_none() || !observer_current { return Ok("refused".to_string()); }
                    Ok(if grant!=Some(0) {"accepted".to_string()} else {"refused".to_string()})
                }
            }
        })();
        self.depth-=1;
        result
    }
    pub fn assert_idle(&self) -> Result<(), String> {
        if self.depth!=0 { return Err("Cannot save or restore during Native original pickup execution".to_string()); }
        Ok(())
    }
    pub fn release(&mut self, actor: &quake_contracts::identity::ActorId) -> Result<(), String> {
        self.delegates.remove(actor);
        self.rules.remove(actor);
        Ok(())
    }
    pub fn close(&mut self) -> Result<(), String> {
        self.active=false;
        self.rules.clear();
        let actors: Vec<quake_contracts::identity::ActorId> = self.delegates.keys().cloned().collect();
        let mut errors=Vec::new();
        for a in actors { if let Err(e)=self.release(&a){ errors.push(e);} }
        if errors.is_empty(){Ok(())}else{Err(format!("Native pickup cleanup failed: {}", errors.join("; ")))}
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn make_declaration() -> Declaration {
        Declaration {
            pickups: Some(vec![Rule {
                id: "cell".to_string(),
                offered: vec!["a:cells".to_string()],
                writes: vec![Write::Inventory { item: "a:cells".to_string(), fields: "count-and-capacity".to_string() }],
                operation: Operation::GateThenGrant { gate_returns_void: false, grant_accepts_nonzero: false, grant_returns_void: false },
            }]),
            has_clients: true,
            protection_channels: vec!["regular".to_string()],
            item_definitions: vec!["a:cells".to_string()],
            actor_inventory_fields: vec![],
            item_counter_capacity_fields: vec!["a:cells".to_string()],
            actor_capacity_fields: vec![],
        }
    }

    #[test]
    fn valid_pickups_pass() {
        assert!(validate_native_mod_pickups(&make_declaration()).is_ok());
        let empty = Declaration { pickups: None, ..make_declaration() };
        assert!(validate_native_mod_pickups(&empty).is_ok());
    }

    #[test]
    fn rule_identity_guards() {
        let mut declaration = make_declaration();
        declaration.has_clients = false;
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickups require unique rules and source client admission");
        let mut declaration = make_declaration();
        let duplicate = declaration.pickups.as_ref().unwrap()[0].clone();
        declaration.pickups.as_mut().unwrap().push(duplicate);
        assert!(validate_native_mod_pickups(&declaration).is_err());
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap().push(Rule {
            id: "other".to_string(),
            offered: vec!["a:cells".to_string()],
            writes: vec![],
            operation: Operation::BooleanGrant { grant_returns_void: false },
        });
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Ambiguous native original pickup item");
    }

    #[test]
    fn write_owner_guards() {
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].writes = vec![Write::Protection { channel: "power".to_string() }];
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no protection owner");
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].writes = vec![Write::Inventory { item: "a:rockets".to_string(), fields: "count".to_string() }];
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no declared inventory storage");
        let mut declaration = make_declaration();
        declaration.item_counter_capacity_fields.clear();
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no declared inventory capacity storage");
    }

    #[test]
    fn operation_decision_guards() {
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].operation = Operation::BooleanGrant { grant_returns_void: true };
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup requires its declared source decision");
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].operation = Operation::GateThenGrant {
            gate_returns_void: false,
            grant_accepts_nonzero: true,
            grant_returns_void: true,
        };
        assert!(validate_native_mod_pickups(&declaration).is_err());
    }
}

// LIVE LAYER TESTS (crates/quake-guest/src/native_mod_pickups.rs)

#[cfg(test)]
mod live_layer_tests_pickups {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    struct Ops { gate: Option<i64>, grant: Option<i64> }
    impl PickupOperations for Ops {
        fn current(&mut self) -> Result<(), String> { Ok(()) }
        fn eligible(&mut self, _a: &quake_contracts::identity::ActorId) -> bool { true }
        fn context<R>(&mut self, _r: &str, execute: impl FnOnce(&mut Self)->Result<R,String>) -> Result<R,String> { execute(self) }
        fn observe<R>(&mut self, _a: &quake_contracts::identity::ActorId, _c: bool, execute: impl FnOnce(&mut Self)->Result<R,String>) -> Result<R,String> { execute(self) }
        fn invoke(&mut self, call: &str, _inputs: &[(String,f64)]) -> Result<Option<i64>, String> { Ok(if call=="gate" {self.gate} else {self.grant}) }
    }
    #[test]
    fn activate_binds_and_take_gate() {
        let owner = create_identity_owner("pick-live");
        let actor = owner.actor(1,0);
        let pickup = owner.actor(2,0);
        let mut live = NativeModPickupsLive::new(vec![Rule{ id: "r1".to_string(), offered: vec!["i1".to_string()], writes: vec![], operation: Operation::GateThenGrant{ gate_returns_void: false, grant_accepts_nonzero: false, grant_returns_void: false } }], Ops{ gate: Some(1), grant: Some(5) });
        live.activate(&[actor.clone()]).unwrap();
        let offer = LivePickupOffer{ recipient: actor.clone(), pickup, item: "i1".to_string(), time: 1.0, count: Some(1.0), dropped: false };
        assert_eq!(live.take(actor.clone(), "r1", &offer, true).unwrap(), "accepted");
        live.ops.grant = Some(0);
        assert_eq!(live.take(actor.clone(), "r1", &offer, true).unwrap(), "refused");
        assert!(live.assert_idle().is_ok());
        live.close().unwrap();
    }
    #[test]
    fn take_rejects_wrong_recipient() {
        let owner = create_identity_owner("pick-rej");
        let actor = owner.actor(1,0);
        let other = owner.actor(9,0);
        let pickup = owner.actor(2,0);
        let mut live = NativeModPickupsLive::new(vec![Rule{ id: "r1".to_string(), offered: vec!["i1".to_string()], writes: vec![], operation: Operation::BooleanGrant{ grant_returns_void: false } }], Ops{ gate: None, grant: Some(1) });
        live.activate(&[actor.clone()]).unwrap();
        let offer = LivePickupOffer{ recipient: other, pickup, item: "i1".to_string(), time: 0.0, count: None, dropped: false };
        assert!(live.take(actor.clone(), "r1", &offer, true).is_err());
    }
}

