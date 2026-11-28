// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod source objectives.
//! Port of `src/world/session/mod-objectives.ts`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::mod_callbacks::{ModCallbackInput, ModRuntimeValue};
use quake_contracts::source_match::{
    SourceMatchServices, SourceObjectiveBinding, SourceObjectiveChange, SourceObjectiveDeclaration,
    SourceObjectiveRole, SourceObjectiveState,
};

/// Original storage surface behind one `ModSourceObjectives` projection.
pub trait SourceObjectiveStorage<Scalar, Reference, Call> {
    fn current(&self) -> bool;
    fn location(&self, declaration: &SourceObjectiveDeclaration<Scalar, Reference, Call>)
        -> String;
    fn read_scalar(&self, storage: &Scalar) -> f64;
    fn write_scalar(&mut self, storage: &Scalar, value: f64);
    fn read_actor(&self, storage: &Reference) -> Option<ActorId>;
    fn write_actor(&mut self, storage: &Reference, value: Option<ActorId>);
    fn invoke(&mut self, call: &Call, inputs: &[(ModCallbackInput, ModRuntimeValue)]);
    fn seconds(&self) -> f64;
}

struct Projected {
    state: SourceObjectiveState,
    location: String,
}

fn equal(left: &SourceObjectiveState, right: &SourceObjectiveState) -> bool {
    left.stage == right.stage && left.carrier == right.carrier && left.target == right.target
}

fn js_number(value: f64) -> String {
    // JS `-0` prints as `0`.
    format!("{}", if value == 0.0 { 0.0_f64 } else { value })
}

/// Borrowed words project the original owner; only that owner's callback changes an objective.
pub struct ModSourceObjectives<Scalar, Reference, Call, ST, M> {
    owner: ProviderId,
    declarations: Vec<SourceObjectiveDeclaration<Scalar, Reference, Call>>,
    match_: Option<M>,
    storage: ST,
    removals: Vec<u64>,
    projected: HashMap<String, Projected>,
    busy: bool,
    active: bool,
    closed: bool,
    closed_flag: Rc<Cell<bool>>,
}

struct ObjectiveBinding<Scalar, Reference, Call, ST> {
    owner: ProviderId,
    id: String,
    campaign_gate: bool,
    bot_goal: bool,
    declaration: SourceObjectiveDeclaration<Scalar, Reference, Call>,
    storage: ST,
    closed_flag: Rc<Cell<bool>>,
}

impl<Scalar, Reference, Call, ST> ObjectiveBinding<Scalar, Reference, Call, ST>
where
    ST: SourceObjectiveStorage<Scalar, Reference, Call>,
{
    fn retired(&self) -> bool {
        self.closed_flag.get() || !self.storage.current()
    }
}

impl<Scalar, Reference, Call, ST> SourceObjectiveBinding
    for ObjectiveBinding<Scalar, Reference, Call, ST>
where
    Scalar: Clone,
    Reference: Clone,
    Call: Clone,
    ST: SourceObjectiveStorage<Scalar, Reference, Call> + Clone,
{
    fn owner(&self) -> &ProviderId {
        &self.owner
    }
    fn id(&self) -> &String {
        &self.id
    }
    fn campaign_gate(&self) -> bool {
        self.campaign_gate
    }
    fn bot_goal(&self) -> bool {
        self.bot_goal
    }
    fn read(&self) -> SourceObjectiveState {
        if self.retired() {
            panic!("Original objective source was retired");
        }
        let raw = self.storage.read_scalar(&self.declaration.state_storage);
        let Some(entry) = self
            .declaration
            .state_values
            .iter()
            .find(|entry| entry.value == raw)
        else {
            panic!(
                "Objective {} has undeclared original state {}",
                self.id,
                js_number(raw)
            );
        };
        SourceObjectiveState {
            stage: entry.stage.clone(),
            complete: entry.complete,
            carrier: self
                .declaration
                .carrier
                .as_ref()
                .and_then(|storage| self.storage.read_actor(storage)),
            target: self
                .declaration
                .target
                .as_ref()
                .and_then(|storage| self.storage.read_actor(storage)),
        }
    }
    fn change(&mut self, request: SourceObjectiveChange) {
        if self.retired() {
            panic!("Original objective source was retired");
        }
        let original = self
            .declaration
            .state_values
            .iter()
            .find(|entry| entry.stage == request.stage);
        let Some(original) = original else {
            panic!(
                "Objective {} has no original change for {}",
                self.id, request.stage
            );
        };
        let Some(call) = self.declaration.change.clone() else {
            panic!(
                "Objective {} has no original change for {}",
                self.id, request.stage
            );
        };
        let request_target = request.target.clone();
        let request_target_two = request.target.clone();
        let inputs = [
            (
                ModCallbackInput::SelfActor,
                ModRuntimeValue::Actor(request_target),
            ),
            (
                ModCallbackInput::Other,
                ModRuntimeValue::Actor(request.carrier),
            ),
            (
                ModCallbackInput::Activator,
                ModRuntimeValue::Actor(request_target_two),
            ),
            (
                ModCallbackInput::Amount,
                ModRuntimeValue::Float(original.value),
            ),
            (
                ModCallbackInput::Time,
                ModRuntimeValue::Float(self.storage.seconds()),
            ),
        ];
        self.storage.invoke(&call, &inputs);
    }
}

impl<Scalar, Reference, Call, ST, M> ModSourceObjectives<Scalar, Reference, Call, ST, M>
where
    Scalar: Clone + PartialEq + 'static,
    Reference: Clone + 'static,
    Call: Clone + 'static,
    ST: SourceObjectiveStorage<Scalar, Reference, Call> + Clone + 'static,
    M: SourceMatchServices,
{
    pub fn new(
        owner: ProviderId,
        declarations: Vec<SourceObjectiveDeclaration<Scalar, Reference, Call>>,
        match_: Option<M>,
        storage: ST,
    ) -> Result<Self, String> {
        if !declarations.is_empty() && match_.is_none() {
            return Err("Declared objectives require destination match services".to_string());
        }
        let mut ids = std::collections::BTreeSet::new();
        for declaration in &declarations {
            if !ids.insert(declaration.id.clone()) {
                return Err("Duplicate source objective channel".to_string());
            }
        }
        for declaration in &declarations {
            let values = &declaration.state_values;
            if values.is_empty()
                || values
                    .iter()
                    .any(|value| !value.value.is_finite() || value.stage.is_empty())
                || values
                    .iter()
                    .enumerate()
                    .any(|(i, value)| values[..i].iter().any(|prior| prior.value == value.value))
                || values
                    .iter()
                    .enumerate()
                    .any(|(i, value)| values[..i].iter().any(|prior| prior.stage == value.stage))
            {
                return Err(
                    "Source objective requires distinct original values and shared stages"
                        .to_string(),
                );
            }
        }
        Ok(Self {
            owner,
            declarations,
            match_,
            storage,
            removals: Vec::new(),
            projected: HashMap::new(),
            busy: false,
            active: false,
            closed: false,
            closed_flag: Rc::new(Cell::new(false)),
        })
    }

    fn read(
        &self,
        declaration: &SourceObjectiveDeclaration<Scalar, Reference, Call>,
    ) -> Result<SourceObjectiveState, String> {
        if self.closed || !self.storage.current() {
            return Err("Original objective source was retired".to_string());
        }
        let raw = self.storage.read_scalar(&declaration.state_storage);
        let Some(entry) = declaration
            .state_values
            .iter()
            .find(|entry| entry.value == raw)
        else {
            return Err(format!(
                "Objective {} has undeclared original state {}",
                declaration.id,
                js_number(raw)
            ));
        };
        Ok(SourceObjectiveState {
            stage: entry.stage.clone(),
            complete: entry.complete,
            carrier: declaration
                .carrier
                .as_ref()
                .and_then(|storage| self.storage.read_actor(storage)),
            target: declaration
                .target
                .as_ref()
                .and_then(|storage| self.storage.read_actor(storage)),
        })
    }

    fn write(
        &mut self,
        declaration: &SourceObjectiveDeclaration<Scalar, Reference, Call>,
        value: &SourceObjectiveState,
    ) -> Result<(), String> {
        let Some(original) = declaration
            .state_values
            .iter()
            .find(|entry| entry.stage == value.stage)
        else {
            return Err(format!(
                "Objective {} cannot represent source stage {}",
                declaration.id, value.stage
            ));
        };
        if (declaration.carrier.is_none() && value.carrier.is_some())
            || (declaration.target.is_none() && value.target.is_some())
        {
            return Err(format!(
                "Objective {} requires its declared source actor reference storage",
                declaration.id
            ));
        }
        self.storage
            .write_scalar(&declaration.state_storage, original.value);
        if let Some(storage) = &declaration.carrier {
            self.storage.write_actor(storage, value.carrier.clone());
        }
        if let Some(storage) = &declaration.target {
            self.storage.write_actor(storage, value.target.clone());
        }
        self.projected.insert(
            declaration.id.clone(),
            Projected {
                state: value.clone(),
                location: self.storage.location(declaration),
            },
        );
        Ok(())
    }

    pub fn match_mut(&mut self) -> Option<&mut M> {
        self.match_.as_mut()
    }

    pub fn into_match(self) -> Option<M> {
        self.match_
    }

    fn remove_bindings(&mut self) {
        if let Some(match_) = self.match_.as_mut() {
            while let Some(token) = self.removals.pop() {
                match_.unbind_objective(token);
            }
        }
    }

    pub fn activate(&mut self) -> Result<(), String> {
        if self.active {
            return Ok(());
        }
        if self.closed || !self.storage.current() {
            return Err("Original objective source is unavailable".to_string());
        }
        let result = (|| -> Result<(), String> {
            for index in 0..self.declarations.len() {
                let declaration = self.declarations[index].clone();
                if declaration.role != SourceObjectiveRole::Owned {
                    continue;
                }
                if self.match_.is_none() {
                    return Err("Original objective match service is unavailable".to_string());
                };
                let _state = self.read(&declaration)?;
                let binding: Box<dyn SourceObjectiveBinding> = Box::new(ObjectiveBinding {
                    owner: self.owner.clone(),
                    id: declaration.id.clone(),
                    campaign_gate: declaration.campaign_gate,
                    bot_goal: declaration.bot_goal,
                    declaration,
                    storage: self.storage.clone(),
                    closed_flag: Rc::clone(&self.closed_flag),
                });
                let token = self
                    .match_
                    .as_mut()
                    .expect("match_ checked")
                    .bind_objective(binding)?;
                self.removals.push(token);
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.remove_bindings();
            self.active = false;
            return Err(error);
        }
        self.active = true;
        self.refresh()
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        if self.closed || self.busy || !self.storage.current() {
            return Ok(());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            for index in 0..self.declarations.len() {
                let declaration = self.declarations[index].clone();
                if declaration.role != SourceObjectiveRole::Borrowed {
                    continue;
                }
                let value = self
                    .match_
                    .as_mut()
                    .and_then(|match_| match_.objective(&declaration.id));
                let Some(value) = value else {
                    return Err(format!(
                        "Borrowed objective {} requires its enabled source owner",
                        declaration.id
                    ));
                };
                self.write(&declaration, &value)?;
            }
            Ok(())
        })();
        self.busy = false;
        result
    }

    pub fn flush(&mut self) -> Result<(), String> {
        if self.closed || self.busy || !self.storage.current() {
            return Ok(());
        }
        self.busy = true;
        let result = (|| -> Result<(), String> {
            for index in 0..self.declarations.len() {
                let declaration = self.declarations[index].clone();
                if declaration.role != SourceObjectiveRole::Borrowed {
                    continue;
                }
                let Some(before) = self.projected.get(&declaration.id) else {
                    continue;
                };
                if before.location != self.storage.location(&declaration) {
                    let current = self
                        .match_
                        .as_mut()
                        .and_then(|match_| match_.objective(&declaration.id));
                    let Some(current) = current else {
                        return Err(format!(
                            "Borrowed objective {} requires its enabled source owner",
                            declaration.id
                        ));
                    };
                    self.write(&declaration, &current)?;
                    continue;
                }
                let value = self.read(&declaration)?;
                if equal(&before.state, &value) {
                    continue;
                }
                if !declaration.writable {
                    return Err(format!(
                        "Original source wrote read-only objective {}",
                        declaration.id
                    ));
                }
                let accepted = match self.match_.as_mut() {
                    Some(match_) => match_.change_objective(
                        &declaration.id,
                        SourceObjectiveChange {
                            stage: value.stage.clone(),
                            carrier: value.carrier,
                            target: value.target,
                        },
                    )?,
                    None => None,
                };
                if self.closed || !self.storage.current() {
                    return Ok(());
                }
                let Some(accepted) = accepted else {
                    return Err(format!(
                        "Objective {} owner retired during its original change",
                        declaration.id
                    ));
                };
                self.write(&declaration, &accepted)?;
            }
            Ok(())
        })();
        self.busy = false;
        result
    }

    pub fn restored(&mut self) -> Result<(), String> {
        self.projected.clear();
        if self.active {
            self.refresh()
        } else {
            Ok(())
        }
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.closed_flag.set(true);
        self.remove_bindings();
        self.projected.clear();
    }
}
