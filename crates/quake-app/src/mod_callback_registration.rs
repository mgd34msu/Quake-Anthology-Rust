// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod callback registration.
//! Port of `registerModCallbacks` from
//! `src/app/bootstrap/simulation/mod-callbacks.ts`: binds declared
//! mod callbacks to `ModOperation` registrations (observe/replace for
//! actor ops, transform/observe for damage and inventory), building
//! the named `ModCallbackInput` maps the TS `invoke` helper supplies.
//!
//! The Rust `ModOperation` table lives in `quake-world`; this module
//! owns the `ModCallbackRegistrations` bundle and the input builders
//! so the simulation can register bindings without importing the TS
//! registry shape.

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::gameplay::{DamageOutcome, DamageRequest};
use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::{
    ModActorOperation, ModCallbackBinding, ModCallbackInput, ModCallbackOperation, ModCallbackStage,
    ModRuntimeValue,
};
use quake_contracts::time::SourceTime;
use quake_world::mod_operation::{ModOperation, Registration, RegistrationKind};

/// Think request (`actor.think`): owner plus the frame clock.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorThinkRequest {
    pub owner: OwnedActor,
    pub time: SourceTime,
    pub elapsed: SourceTime,
}

/// Touch request (`actor.touch`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorTouchRequest {
    pub self_actor: OwnedActor,
    pub other: Option<ActorId>,
}

/// Use request (`actor.use`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorUseRequest {
    pub owner: OwnedActor,
    pub other: Option<ActorId>,
    pub activator: Option<ActorId>,
}

/// Pain request (`actor.pain`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorPainRequest {
    pub self_actor: OwnedActor,
    pub attacker: Option<ActorId>,
    pub damage: f64,
    pub kick: f64,
}

/// Die request (`actor.die`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorDieRequest {
    pub self_actor: OwnedActor,
    pub attacker: Option<ActorId>,
    pub inflictor: Option<ActorId>,
    pub damage: f64,
    pub kick: f64,
    pub point: Vec3,
}

/// Inventory give/consume request: `[owner, item, amount]`.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRequest {
    pub owner: OwnedActor,
    pub item: String,
    pub amount: i32,
}

/// The registration bundle (`ModRegistrations` subset). Each operation
/// is an independent `ModOperation` so stages compose per TS.
pub struct ModCallbackRegistrations {
    pub damage: ModOperation<DamageRequest, DamageOutcome>,
    pub inventory_give: ModOperation<InventoryRequest, bool>,
    pub inventory_consume: ModOperation<InventoryRequest, bool>,
    pub actor_think: ModOperation<ActorThinkRequest, bool>,
    pub actor_touch: ModOperation<ActorTouchRequest, bool>,
    pub actor_use: ModOperation<ActorUseRequest, bool>,
    pub actor_pain: ModOperation<ActorPainRequest, bool>,
    pub actor_die: ModOperation<ActorDieRequest, bool>,
}

impl ModCallbackRegistrations {
    pub fn new() -> Self {
        Self {
            damage: ModOperation::new("damage"),
            inventory_give: ModOperation::new("inventory.give"),
            inventory_consume: ModOperation::new("inventory.consume"),
            actor_think: ModOperation::new("actor.think"),
            actor_touch: ModOperation::new("actor.touch"),
            actor_use: ModOperation::new("actor.use"),
            actor_pain: ModOperation::new("actor.pain"),
            actor_die: ModOperation::new("actor.die"),
        }
    }
}

impl Default for ModCallbackRegistrations {
    fn default() -> Self {
        Self::new()
    }
}

type InputMap = HashMap<ModCallbackInput, ModRuntimeValue>;
type Executor = Rc<dyn Fn(&ModCallbackBinding, &InputMap) -> Option<f64>>;

/// Time helper (`seconds(time())` in TS).
pub fn time_seconds(time: SourceTime) -> f64 {
    time.to_seconds()
}

fn float(value: f64) -> ModRuntimeValue {
    ModRuntimeValue::Float(value)
}

fn actor_value(value: Option<ActorId>) -> ModRuntimeValue {
    ModRuntimeValue::Actor(value)
}

/// `damage` inputs (`mod-callbacks.ts`).
pub fn damage_inputs(request: &DamageRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.target.clone())));
    inputs.insert(ModCallbackInput::Attacker, actor_value(request.attack.attacker.clone()));
    inputs.insert(ModCallbackInput::Inflictor, actor_value(request.attack.inflictor.clone()));
    inputs.insert(ModCallbackInput::Amount, float(request.amount));
    inputs.insert(ModCallbackInput::Knockback, float(request.knockback));
    inputs.insert(ModCallbackInput::Direction, ModRuntimeValue::Vector(request.direction));
    inputs.insert(ModCallbackInput::Point, ModRuntimeValue::Vector(request.point));
    inputs.insert(ModCallbackInput::Normal, ModRuntimeValue::Vector(request.normal));
    inputs
}

/// `inventory.give` / `inventory.consume` inputs.
pub fn inventory_inputs(request: &InventoryRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.owner.id().clone())));
    inputs.insert(ModCallbackInput::Item, ModRuntimeValue::String(request.item.clone()));
    inputs.insert(ModCallbackInput::Amount, float(request.amount as f64));
    inputs
}

/// `actor.think` inputs: `self`, `time`, `elapsed`.
pub fn think_inputs(request: &ActorThinkRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.owner.id().clone())));
    inputs.insert(ModCallbackInput::Elapsed, float(time_seconds(request.elapsed)));
    inputs
}

/// `actor.touch` inputs: `self`, `other`.
pub fn touch_inputs(request: &ActorTouchRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.self_actor.id().clone())));
    inputs.insert(ModCallbackInput::Other, actor_value(request.other.clone()));
    inputs
}

/// `actor.use` inputs: `self`, `other`, `activator`.
pub fn use_inputs(request: &ActorUseRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.owner.id().clone())));
    inputs.insert(ModCallbackInput::Other, actor_value(request.other.clone()));
    inputs.insert(ModCallbackInput::Activator, actor_value(request.activator.clone()));
    inputs
}

/// `actor.pain` inputs: `self`, `attacker`, `amount`, `knockback`.
pub fn pain_inputs(request: &ActorPainRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.self_actor.id().clone())));
    inputs.insert(ModCallbackInput::Attacker, actor_value(request.attacker.clone()));
    inputs.insert(ModCallbackInput::Amount, float(request.damage));
    inputs.insert(ModCallbackInput::Knockback, float(request.kick));
    inputs
}

/// `actor.die` inputs: `self`, `attacker`, `inflictor`, `amount`,
/// `knockback`, `point`.
pub fn die_inputs(request: &ActorDieRequest, time: SourceTime) -> InputMap {
    let mut inputs = HashMap::new();
    inputs.insert(ModCallbackInput::Time, float(time_seconds(time)));
    inputs.insert(ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.self_actor.id().clone())));
    inputs.insert(ModCallbackInput::Attacker, actor_value(request.attacker.clone()));
    inputs.insert(ModCallbackInput::Inflictor, actor_value(request.inflictor.clone()));
    inputs.insert(ModCallbackInput::Amount, float(request.damage));
    inputs.insert(ModCallbackInput::Knockback, float(request.kick));
    inputs.insert(ModCallbackInput::Point, ModRuntimeValue::Vector(request.point));
    inputs
}

/// `registerModCallbacks`: register every binding with the operation
/// its `operation` names. `transform` callbacks rewrite the named
/// `result` field (`damage`) or the amount (`inventory`); `observe`
/// callbacks receive `result` as an input; `replace` callbacks may
/// veto actor operations (`result != 0` means replaced).
///
/// `execute` is the mod VM: `None` means "no decision" (transform
/// keeps the original, replace falls through to the continuation).
pub fn register_mod_callbacks(
    callbacks: &[ModCallbackBinding],
    registrations: &mut ModCallbackRegistrations,
    time: impl Fn() -> SourceTime + 'static,
    execute: impl Fn(&ModCallbackBinding, &InputMap) -> Option<f64> + 'static,
) -> Result<Vec<u64>, String> {
    let time = Rc::new(time);
    let execute = Rc::new(execute);
    let mut tokens = Vec::new();
    for callback in callbacks {
        let callback = callback.clone();
        match callback.operation {
            ModCallbackOperation::Damage => {
                let time = time.clone();
                let execute = execute.clone();
                let id = callback.id.clone();
                if callback.stage == ModCallbackStage::Transform {
                    // TS `{ ...request, [callback.result]: invoke(...) ?? request[callback.result] }`:
                    // the Rust transform rewrites the amount with the
                    // executor decision when present.
                    tokens.push(
                        registrations
                            .damage
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Transform(Rc::new(move |mut request: DamageRequest| {
                                    let inputs = damage_inputs(&request, time());
                                    if let Some(value) = execute(&callback, &inputs) {
                                        request.amount = value;
                                    }
                                    request
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                } else {
                    tokens.push(
                        registrations
                            .damage
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Observe(Rc::new(move |request: &DamageRequest, result: &DamageOutcome| {
                                    let mut inputs = damage_inputs(request, time());
                                    let applied = match result {
                                        DamageOutcome::Committed { decision, .. } => decision.applied_damage,
                                        DamageOutcome::StaleTarget { .. } => 0.0,
                                    };
                                    inputs.insert(ModCallbackInput::Result, float(applied));
                                    execute(&callback, &inputs);
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                }
            }
            ModCallbackOperation::InventoryGive => {
                let time = time.clone();
                let execute = execute.clone();
                let id = callback.id.clone();
                if callback.stage == ModCallbackStage::Transform {
                    tokens.push(
                        registrations
                            .inventory_give
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Transform(Rc::new(move |mut request: InventoryRequest| {
                                    let inputs = inventory_inputs(&request, time());
                                    if let Some(value) = execute(&callback, &inputs) {
                                        request.amount = value as i32;
                                    }
                                    request
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                } else {
                    tokens.push(
                        registrations
                            .inventory_give
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Observe(Rc::new(move |request: &InventoryRequest, result: &bool| {
                                    let mut inputs = inventory_inputs(request, time());
                                    inputs.insert(ModCallbackInput::Result, float(if *result { 1.0 } else { 0.0 }));
                                    execute(&callback, &inputs);
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                }
            }
            ModCallbackOperation::InventoryConsume => {
                let time = time.clone();
                let execute = execute.clone();
                let id = callback.id.clone();
                if callback.stage == ModCallbackStage::Transform {
                    tokens.push(
                        registrations
                            .inventory_consume
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Transform(Rc::new(move |mut request: InventoryRequest| {
                                    let inputs = inventory_inputs(&request, time());
                                    if let Some(value) = execute(&callback, &inputs) {
                                        request.amount = value as i32;
                                    }
                                    request
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                } else {
                    tokens.push(
                        registrations
                            .inventory_consume
                            .register(Registration {
                                provider: "mod-callbacks".to_string(),
                                id,
                                order: 0,
                                kind: RegistrationKind::Observe(Rc::new(move |request: &InventoryRequest, result: &bool| {
                                    let mut inputs = inventory_inputs(request, time());
                                    inputs.insert(ModCallbackInput::Result, float(if *result { 1.0 } else { 0.0 }));
                                    execute(&callback, &inputs);
                                })),
                            })
                            .map_err(|e| e)?,
                    );
                }
            }
            ModCallbackOperation::Actor(ModActorOperation::Think) => {
                let token = register_actor_replace::<ActorThinkRequest, bool>(
                    callback.clone(),
                    time.clone(),
                    execute.clone(),
                    &mut registrations.actor_think,
                    think_inputs,
                )?;
                tokens.push(token);
            }
            ModCallbackOperation::Actor(ModActorOperation::Touch) => {
                let token = register_actor_replace::<ActorTouchRequest, bool>(
                    callback.clone(),
                    time.clone(),
                    execute.clone(),
                    &mut registrations.actor_touch,
                    touch_inputs,
                )?;
                tokens.push(token);
            }
            ModCallbackOperation::Actor(ModActorOperation::Use) => {
                let token = register_actor_replace::<ActorUseRequest, bool>(
                    callback.clone(),
                    time.clone(),
                    execute.clone(),
                    &mut registrations.actor_use,
                    use_inputs,
                )?;
                tokens.push(token);
            }
            ModCallbackOperation::Actor(ModActorOperation::Pain) => {
                let token = register_actor_replace::<ActorPainRequest, bool>(
                    callback.clone(),
                    time.clone(),
                    execute.clone(),
                    &mut registrations.actor_pain,
                    pain_inputs,
                )?;
                tokens.push(token);
            }
            ModCallbackOperation::Actor(ModActorOperation::Die) => {
                let token = register_actor_replace::<ActorDieRequest, bool>(
                    callback.clone(),
                    time.clone(),
                    execute.clone(),
                    &mut registrations.actor_die,
                    die_inputs,
                )?;
                tokens.push(token);
            }
        }
    }
    Ok(tokens)
}

fn register_actor_replace<Request, Output>(
    callback: ModCallbackBinding,
    time: Rc<dyn Fn() -> SourceTime>,
    execute: Executor,
    operation: &mut ModOperation<Request, Output>,
    inputs_of: fn(&Request, SourceTime) -> InputMap,
) -> Result<u64, String>
where
    Request: Clone + 'static,
    Output: BoolResult + 'static,
{
    if callback.stage == ModCallbackStage::Observe {
        operation
            .register(Registration {
                provider: "mod-callbacks".to_string(),
                id: callback.id.clone(),
                order: 0,
                kind: RegistrationKind::Observe(Rc::new(move |request: &Request, result: &Output| {
                    let _ = result;
                    let inputs = inputs_of(request, time());
                    execute(&callback, &inputs);
                })),
            })
            .map_err(|e| e)
    } else {
        // `replace`: executor `None` falls through to the continuation,
        // `Some(v)` replaces with `v != 0`.
        operation
            .register(Registration {
                provider: "mod-callbacks".to_string(),
                id: callback.id.clone(),
                order: 0,
                kind: RegistrationKind::Replace(Rc::new(move |request: Request, next: &dyn Fn(Request) -> Output| {
                    let inputs = inputs_of(&request, time());
                    match execute(&callback, &inputs) {
                        // Decided: replace without running the canonical path
                        // (`result === null ? next(request) : result !== 0`).
                        Some(value) => replace_value::<Output>(value != 0.0),
                        None => next(request),
                    }
                })),
            })
            .map_err(|e| e)
    }
}

/// Convert the replace decision to the operation's `Result`, which is
/// `bool` for every actor operation (`ModOperation<Request, boolean>`).
fn replace_value<Result>(truthy: bool) -> Result
where
    Result: crate::mod_callback_registration::BoolResult,
{
    Result::from_bool(truthy)
}

/// Helper trait so `register_actor_replace` compiles for the `bool`
/// result of every actor operation without a blanket `From`.
pub trait BoolResult: Sized {
    fn from_bool(truthy: bool) -> Self;
}

impl BoolResult for bool {
    fn from_bool(truthy: bool) -> Self {
        truthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::gameplay::{AttackProvenance, AttackProvenanceCause};
    use quake_contracts::identity::create_identity_owner;

    fn damage_request() -> DamageRequest {
        let owner = create_identity_owner("mod-callback-test");
        let target = owner.actor(1, 0);
        let attacker = owner.actor(2, 0);
        DamageRequest {
            attack: AttackProvenance {
                sequence: 0,
                time: SourceTime::Seconds(0.0),
                attacker: Some(attacker.clone()),
                inflictor: Some(attacker),
                originating_projectile: None,
                weapon: None,
                weapon_provider: "q1".to_string(),
                damage_powerup_owner: None,
                combat_provider: "q1".to_string(),
                inventory_provider: "q1".to_string(),
                movement_provider: "q1".to_string(),
                cause: AttackProvenanceCause::Environment { hazard: "test".to_string() },
            },
            target,
            amount: 10.0,
            knockback: 1.0,
            direction: Vec3::default(),
            point: Vec3::default(),
            normal: Vec3::default(),
            delivery: "test".to_string(),
        }
    }

    #[test]
    fn damage_input_names() {
        let request = damage_request();
        let inputs = damage_inputs(&request, SourceTime::Seconds(2.5));
        assert_eq!(inputs.get(&ModCallbackInput::Amount), Some(&ModRuntimeValue::Float(10.0)));
        assert_eq!(inputs.get(&ModCallbackInput::Time), Some(&ModRuntimeValue::Float(2.5)));
        assert!(inputs.contains_key(&ModCallbackInput::Direction));
    }

    #[test]
    fn register_transform_rewrites_amount() {
        let mut registrations = ModCallbackRegistrations::new();
        let binding = ModCallbackBinding {
            id: "test:transform".to_string(),
            operation: ModCallbackOperation::Damage,
            stage: ModCallbackStage::Transform,
        };
        let tokens = register_mod_callbacks(
            std::slice::from_ref(&binding),
            &mut registrations,
            || SourceTime::Seconds(1.0),
            |_, inputs| {
                let amount = match inputs.get(&ModCallbackInput::Amount) {
                    Some(ModRuntimeValue::Float(value)) => *value,
                    _ => 0.0,
                };
                Some(amount * 2.0)
            },
        )
        .unwrap();
        assert_eq!(tokens.len(), 1);
        let result = registrations.damage.dispatch(damage_request(), &|request| {
            DamageOutcome::Committed {
                decision: quake_contracts::gameplay::DamageDecision {
                    request: request.clone(),
                    mutations: Vec::new(),
                    applied_damage: request.amount,
                    reaction: "none".to_string(),
                    feedback: None,
                },
                survived: true,
            }
        }, None);
        match result {
            DamageOutcome::Committed { decision, .. } => assert_eq!(decision.applied_damage, 20.0),
            DamageOutcome::StaleTarget { .. } => panic!("expected committed"),
        }
    }

    #[test]
    fn register_observe_gets_result() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_clone = seen.clone();
        let mut registrations = ModCallbackRegistrations::new();
        let binding = ModCallbackBinding {
            id: "test:observe".to_string(),
            operation: ModCallbackOperation::Damage,
            stage: ModCallbackStage::Observe,
        };
        register_mod_callbacks(
            std::slice::from_ref(&binding),
            &mut registrations,
            || SourceTime::Milliseconds(1500.0),
            move |_, inputs| {
                seen_clone.borrow_mut().push(
                    inputs.get(&ModCallbackInput::Result).cloned().unwrap_or(ModRuntimeValue::Float(-1.0)),
                );
                None
            },
        )
        .unwrap();
        let _ = registrations.damage.dispatch(damage_request(), &|request| {
            DamageOutcome::Committed {
                decision: quake_contracts::gameplay::DamageDecision {
                    request: request.clone(),
                    mutations: Vec::new(),
                    applied_damage: 7.0,
                    reaction: "none".to_string(),
                    feedback: None,
                },
                survived: true,
            }
        }, None);
        let observed = seen.borrow();
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0], ModRuntimeValue::Float(7.0));
    }

    #[test]
    fn inventory_transform_amount() {
        let owner = create_identity_owner("mod-callback-inv");
        let owned = owner.owned_actor(owner.actor(1, 0), "q1".to_string());
        let mut registrations = ModCallbackRegistrations::new();
        let binding = ModCallbackBinding {
            id: "test:give".to_string(),
            operation: ModCallbackOperation::InventoryGive,
            stage: ModCallbackStage::Transform,
        };
        register_mod_callbacks(
            std::slice::from_ref(&binding),
            &mut registrations,
            || SourceTime::Seconds(0.0),
            |_, inputs| match inputs.get(&ModCallbackInput::Amount) {
                Some(ModRuntimeValue::Float(value)) => Some(value + 5.0),
                _ => None,
            },
        )
        .unwrap();
        let result = registrations
            .inventory_give
            .dispatch(InventoryRequest { owner: owned, item: "q1:item_health".to_string(), amount: 5 }, &|request| request.amount > 0, None);
        assert!(result);
    }

    #[test]
    fn actor_think_observe_registers() {
        let mut registrations = ModCallbackRegistrations::new();
        let binding = ModCallbackBinding {
            id: "test:think".to_string(),
            operation: ModCallbackOperation::Actor(ModActorOperation::Think),
            stage: ModCallbackStage::Observe,
        };
        let tokens = register_mod_callbacks(
            std::slice::from_ref(&binding),
            &mut registrations,
            || SourceTime::Seconds(1.0),
            |_, _| Some(1.0),
        )
        .unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(registrations.actor_think.is_active());
    }
}
