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

#[path = "objectives_goldens.rs"]
mod objectives_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_match::ModMatchState;
    use crate::registry::SessionActorRegistry;
    use quake_contracts::identity::OwnedActor;
    use quake_contracts::source_match::{SourceMatchPlayer, SourceObjectiveValue};
    use std::collections::BTreeMap;

    type Scalar = String;
    type Reference = String;
    type Call = String;

    #[derive(Clone)]
    struct State {
        scalars: BTreeMap<String, f64>,
        refs: BTreeMap<String, Option<ActorId>>,
        invocations: Vec<String>,
        current: bool,
    }

    impl Default for State {
        fn default() -> Self {
            Self {
                scalars: BTreeMap::new(),
                refs: BTreeMap::new(),
                invocations: Vec::new(),
                current: true,
            }
        }
    }

    #[derive(Clone, Default)]
    struct TestStorage(Rc<std::cell::RefCell<State>>);

    impl TestStorage {
        fn seed(&self, key: &str, value: f64) {
            self.0.borrow_mut().scalars.insert(key.to_string(), value);
        }
        fn set_current(&self, current: bool) {
            self.0.borrow_mut().current = current;
        }
        fn set_ref(&self, key: &str, value: Option<ActorId>) {
            self.0.borrow_mut().refs.insert(key.to_string(), value);
        }
        fn render(&self) -> String {
            let state = self.0.borrow();
            let scalars = state
                .scalars
                .iter()
                .map(|(k, v)| format!("{k}={}", js_number(*v)))
                .collect::<Vec<_>>()
                .join(",");
            let refs = state
                .refs
                .iter()
                .map(|(k, v)| format!("{k}={}", render_actor(v)))
                .collect::<Vec<_>>()
                .join(",");
            let invocations = state.invocations.join(";");
            format!("s:{scalars}|r:{refs}|i:{invocations}")
        }
    }

    impl SourceObjectiveStorage<Scalar, Reference, Call> for TestStorage {
        fn current(&self) -> bool {
            self.0.borrow().current
        }
        fn location(
            &self,
            declaration: &SourceObjectiveDeclaration<Scalar, Reference, Call>,
        ) -> String {
            [
                declaration.state_storage.clone(),
                declaration.carrier.clone().unwrap_or("none".to_string()),
                declaration.target.clone().unwrap_or("none".to_string()),
            ]
            .join("|")
        }
        fn read_scalar(&self, storage: &Scalar) -> f64 {
            self.0.borrow().scalars.get(storage).copied().unwrap_or(0.0)
        }
        fn write_scalar(&mut self, storage: &Scalar, value: f64) {
            self.0.borrow_mut().scalars.insert(storage.clone(), value);
        }
        fn read_actor(&self, storage: &Reference) -> Option<ActorId> {
            self.0.borrow().refs.get(storage).cloned().flatten()
        }
        fn write_actor(&mut self, storage: &Reference, value: Option<ActorId>) {
            self.0.borrow_mut().refs.insert(storage.clone(), value);
        }
        fn invoke(&mut self, call: &Call, inputs: &[(ModCallbackInput, ModRuntimeValue)]) {
            let names = [
                ("self", ModCallbackInput::SelfActor),
                ("other", ModCallbackInput::Other),
                ("activator", ModCallbackInput::Activator),
                ("amount", ModCallbackInput::Amount),
                ("time", ModCallbackInput::Time),
            ];
            let parts = names
                .iter()
                .map(|(name, input)| {
                    let value = inputs
                        .iter()
                        .find(|(entry, _)| entry == input)
                        .map(|(_, value)| value);
                    match value {
                        Some(ModRuntimeValue::Actor(actor)) => {
                            format!("{name}={}", render_actor(actor))
                        }
                        Some(ModRuntimeValue::Float(number)) => {
                            format!("{name}={}", js_number(*number))
                        }
                        Some(ModRuntimeValue::String(text)) => format!("{name}={text}"),
                        Some(ModRuntimeValue::Vector(vector)) => {
                            format!("{name}=({},{},{})", vector.x, vector.y, vector.z)
                        }
                        None => format!("{name}=?"),
                    }
                })
                .collect::<Vec<_>>()
                .join(",");
            self.0
                .borrow_mut()
                .invocations
                .push(format!("{call}<{parts}>"));
        }
        fn seconds(&self) -> f64 {
            42.5
        }
    }

    fn render_actor(actor: &Option<ActorId>) -> String {
        match actor {
            Some(actor) => format!("{}:{}", actor.slot(), actor.generation()),
            None => "null".to_string(),
        }
    }

    fn value(entry: f64, stage: &str, complete: bool) -> SourceObjectiveValue {
        SourceObjectiveValue {
            value: entry,
            stage: stage.to_string(),
            complete,
        }
    }

    fn quest_decl() -> SourceObjectiveDeclaration<Scalar, Reference, Call> {
        SourceObjectiveDeclaration {
            id: "quest".to_string(),
            state_storage: "quest-state".to_string(),
            state_values: vec![value(0.0, "open", false), value(1.0, "done", true)],
            carrier: Some("quest-carrier".to_string()),
            target: Some("quest-target".to_string()),
            role: SourceObjectiveRole::Owned,
            change: Some("quest-change".to_string()),
            campaign_gate: true,
            bot_goal: false,
            writable: false,
        }
    }

    fn loan_decl(
        writable: bool,
        stages: &[(f64, &str, bool)],
    ) -> SourceObjectiveDeclaration<Scalar, Reference, Call> {
        SourceObjectiveDeclaration {
            id: "loan".to_string(),
            state_storage: "loan-state".to_string(),
            state_values: stages.iter().map(|(v, s, c)| value(*v, s, *c)).collect(),
            carrier: Some("loan-carrier".to_string()),
            target: Some("loan-target".to_string()),
            role: SourceObjectiveRole::Borrowed,
            change: None,
            campaign_gate: false,
            bot_goal: false,
            writable,
        }
    }

    fn loan_owned_decl() -> SourceObjectiveDeclaration<Scalar, Reference, Call> {
        SourceObjectiveDeclaration {
            id: "loan".to_string(),
            state_storage: "loan-state".to_string(),
            state_values: vec![value(0.0, "open", false), value(1.0, "done", true)],
            carrier: Some("loan-carrier".to_string()),
            target: Some("loan-target".to_string()),
            role: SourceObjectiveRole::Owned,
            change: Some("loan-change".to_string()),
            campaign_gate: false,
            bot_goal: true,
            writable: false,
        }
    }

    struct TestPlayer {
        owner: String,
        team: Option<String>,
        score: f64,
    }

    impl SourceMatchPlayer for TestPlayer {
        fn owner(&self) -> &String {
            &self.owner
        }
        fn team(&self) -> Option<String> {
            self.team.clone()
        }
        fn score(&self) -> f64 {
            self.score
        }
        fn set_team(&mut self, team: Option<String>) {
            self.team = team;
        }
        fn set_score(&mut self, score: f64) {
            self.score = score;
        }
    }

    fn primary() -> impl FnMut(&ActorId) -> Option<Box<dyn SourceMatchPlayer>> {
        |_| {
            Some(Box::new(TestPlayer {
                owner: "test:mod".to_string(),
                team: Some("red".to_string()),
                score: 7.0,
            }) as Box<dyn SourceMatchPlayer>)
        }
    }

    fn setup() -> (SessionActorRegistry, OwnedActor) {
        let mut actors = SessionActorRegistry::new(65536);
        let actor = actors.allocate("test:mod", "test:thing");
        (actors, actor)
    }

    fn render_state(state: &SourceObjectiveState) -> String {
        format!(
            "{}:{}:{}:{}",
            state.stage,
            state.complete,
            render_actor(&state.carrier),
            render_actor(&state.target)
        )
    }

    fn render_objectives<M: SourceMatchServices>(match_: &mut M) -> String {
        match_
            .objectives()
            .iter()
            .map(|row| format!("{}:{}:{}", row.id, render_state(&row.state), row.bot_goal))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn render_gates<M: SourceMatchServices>(match_: &mut M) -> String {
        match_
            .gates()
            .iter()
            .map(|gate| format!("{}:{}", gate.objective, gate.satisfied))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn new_objectives<M: SourceMatchServices>(
        match_: M,
        declarations: Vec<SourceObjectiveDeclaration<Scalar, Reference, Call>>,
        storage: TestStorage,
    ) -> Result<ModSourceObjectives<Scalar, Reference, Call, TestStorage, M>, String> {
        ModSourceObjectives::new("test:mod".to_string(), declarations, Some(match_), storage)
    }

    struct SharedMatch<'a>(Rc<std::cell::RefCell<ModMatchState<'a>>>);

    impl<'a> SourceMatchServices for SharedMatch<'a> {
        fn player(
            &mut self,
            actor: &ActorId,
        ) -> Result<Option<Box<dyn SourceMatchPlayer>>, String> {
            self.0.borrow_mut().player(actor)
        }
        fn bind_objective(
            &mut self,
            binding: Box<dyn SourceObjectiveBinding>,
        ) -> Result<u64, String> {
            self.0.borrow_mut().bind_objective(binding)
        }
        fn unbind_objective(&mut self, token: u64) -> bool {
            self.0.borrow_mut().unbind_objective(token)
        }
        fn objective(&mut self, id: &str) -> Option<SourceObjectiveState> {
            self.0.borrow_mut().objective(id)
        }
        fn change_objective(
            &mut self,
            id: &str,
            request: SourceObjectiveChange,
        ) -> Result<Option<SourceObjectiveState>, String> {
            self.0.borrow_mut().change_objective(id, request)
        }
        fn objectives(&mut self) -> Vec<quake_contracts::source_match::ObjectiveRow> {
            self.0.borrow_mut().objectives()
        }
        fn gates(&mut self) -> Vec<quake_contracts::gameplay::MissionGate> {
            self.0.borrow_mut().gates()
        }
    }

    fn state_of<'a>(actors: &'a SessionActorRegistry) -> ModMatchState<'a> {
        ModMatchState::new(actors, primary())
    }

    fn run_case(case: &objectives_goldens::ObjectivesCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "owned-activate-read" => {
                let (actors, actor) = setup();
                let storage = TestStorage::default();
                let mut objectives =
                    new_objectives(state_of(&actors), vec![quest_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("quest-state", 1.0);
                storage.set_ref("quest-carrier", Some(actor.id().clone()));
                let result = objectives.activate();
                match &result {
                    Ok(()) => {
                        let match_ = objectives.match_mut().expect("match");
                        obs.push(("match".to_string(), render_objectives(match_)));
                        obs.push(("gates".to_string(), render_gates(match_)));
                    }
                    Err(error) => obs.push(("match".to_string(), format!("error:{error}"))),
                }
                obs.push(("storage".to_string(), storage.render()));
                objectives.close();
            }
            "owned-change-invoke" => {
                let (actors, actor) = setup();
                let storage = TestStorage::default();
                let mut objectives =
                    new_objectives(state_of(&actors), vec![quest_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("quest-state", 0.0);
                objectives.activate().expect("activate");
                let match_ = objectives.match_mut().expect("match");
                let changed = match_.change_objective(
                    "quest",
                    SourceObjectiveChange {
                        stage: "done".to_string(),
                        carrier: Some(actor.id().clone()),
                        target: None,
                    },
                );
                match changed {
                    Ok(state) => obs.push((
                        "state".to_string(),
                        state
                            .map(|s| render_state(&s))
                            .unwrap_or_else(|| "null".to_string()),
                    )),
                    Err(error) => obs.push(("state".to_string(), format!("error:{error}"))),
                }
                obs.push(("storage".to_string(), storage.render()));
                let match_ = objectives.match_mut().expect("match");
                obs.push(("objectives".to_string(), render_objectives(match_)));
                objectives.close();
            }
            "borrowed-refresh" => {
                let (actors, actor) = setup();
                let storage = TestStorage::default();
                let mut owner =
                    new_objectives(state_of(&actors), vec![loan_owned_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("loan-state", 0.0);
                owner.activate().expect("activate");
                let owner_match = owner.into_match().expect("match");
                let mut borrower = new_objectives(
                    owner_match,
                    vec![loan_decl(
                        true,
                        &[(0.0, "open", false), (1.0, "done", true)],
                    )],
                    storage.clone(),
                )
                .expect("constructed");
                storage.seed("loan-state", 1.0);
                storage.set_ref("loan-carrier", Some(actor.id().clone()));
                let result = borrower.refresh();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                obs.push(("storage".to_string(), storage.render()));
                borrower.close();
            }
            "borrowed-flush-writable" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut owner =
                    new_objectives(state_of(&actors), vec![loan_owned_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("loan-state", 0.0);
                owner.activate().expect("activate");
                let owner_match = owner.into_match().expect("match");
                let mut borrower = new_objectives(
                    owner_match,
                    vec![loan_decl(
                        true,
                        &[(0.0, "open", false), (1.0, "done", true)],
                    )],
                    storage.clone(),
                )
                .expect("constructed");
                borrower.refresh().expect("refresh");
                storage.seed("loan-state", 1.0);
                let flushed = borrower.flush();
                obs.push((
                    "result".to_string(),
                    flushed
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                obs.push(("storage".to_string(), storage.render()));
                let match_ = borrower.match_mut().expect("match");
                obs.push(("objectives".to_string(), render_objectives(match_)));
                borrower.close();
            }
            "borrowed-flush-readonly" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut owner =
                    new_objectives(state_of(&actors), vec![loan_owned_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("loan-state", 0.0);
                owner.activate().expect("activate");
                let owner_match = owner.into_match().expect("match");
                let mut borrower = new_objectives(
                    owner_match,
                    vec![loan_decl(
                        false,
                        &[(0.0, "open", false), (1.0, "done", true)],
                    )],
                    storage.clone(),
                )
                .expect("constructed");
                borrower.refresh().expect("refresh");
                storage.seed("loan-state", 1.0);
                let flushed = borrower.flush();
                obs.push((
                    "result".to_string(),
                    flushed
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                obs.push(("storage".to_string(), storage.render()));
                borrower.close();
            }
            "borrowed-no-owner" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut borrower = new_objectives(
                    state_of(&actors),
                    vec![loan_decl(true, &[(0.0, "open", false)])],
                    storage.clone(),
                )
                .expect("constructed");
                let result = borrower.refresh();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                borrower.close();
            }
            "owned-no-match" => {
                let storage = TestStorage::default();
                let result = ModSourceObjectives::<
                    Scalar,
                    Reference,
                    Call,
                    TestStorage,
                    ModMatchState<'_>,
                >::new(
                    "test:mod".to_string(), vec![quest_decl()], None, storage
                );
                obs.push((
                    "error".to_string(),
                    result.err().unwrap_or_else(|| "constructed".to_string()),
                ));
            }
            "duplicate-id" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let result =
                    new_objectives(state_of(&actors), vec![quest_decl(), quest_decl()], storage);
                obs.push((
                    "error".to_string(),
                    result.err().unwrap_or_else(|| "constructed".to_string()),
                ));
            }
            "bad-state-values" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut bad = quest_decl();
                bad.state_values.clear();
                let result = new_objectives(state_of(&actors), vec![bad], storage);
                obs.push((
                    "error".to_string(),
                    result.err().unwrap_or_else(|| "constructed".to_string()),
                ));
            }
            "undeclared-state" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut objectives =
                    new_objectives(state_of(&actors), vec![quest_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("quest-state", 9.0);
                let result = objectives.activate();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                let match_ = objectives.match_mut().expect("match");
                obs.push(("objectives".to_string(), render_objectives(match_)));
                objectives.close();
            }
            "activate-unavailable" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut objectives =
                    new_objectives(state_of(&actors), vec![quest_decl()], storage.clone())
                        .expect("constructed");
                storage.set_current(false);
                let result = objectives.activate();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                objectives.close();
            }
            "borrowed-bad-stage" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut owner =
                    new_objectives(state_of(&actors), vec![loan_owned_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("loan-state", 1.0);
                owner.activate().expect("activate");
                let owner_match = owner.into_match().expect("match");
                let mut borrower = new_objectives(
                    owner_match,
                    vec![loan_decl(true, &[(0.0, "open", false)])],
                    storage.clone(),
                )
                .expect("constructed");
                let result = borrower.refresh();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                borrower.close();
            }
            "activate-rollback" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let shared = Rc::new(std::cell::RefCell::new(state_of(&actors)));
                let mut first = new_objectives(
                    SharedMatch(Rc::clone(&shared)),
                    vec![quest_decl()],
                    storage.clone(),
                )
                .expect("constructed");
                storage.seed("quest-state", 0.0);
                first.activate().expect("activate");
                let mut second = new_objectives(
                    SharedMatch(Rc::clone(&shared)),
                    vec![quest_decl()],
                    storage.clone(),
                )
                .expect("constructed");
                let result = second.activate();
                obs.push((
                    "result".to_string(),
                    result
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                let match_ = second.match_mut().expect("match");
                obs.push(("objectives".to_string(), render_objectives(match_)));
                first.close();
                second.close();
            }
            "close-then-noop" => {
                let (actors, _actor) = setup();
                let storage = TestStorage::default();
                let mut objectives =
                    new_objectives(state_of(&actors), vec![quest_decl()], storage.clone())
                        .expect("constructed");
                storage.seed("quest-state", 0.0);
                objectives.activate().expect("activate");
                let flushed = objectives.flush();
                obs.push((
                    "flush".to_string(),
                    flushed
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                objectives.close();
                let after = (|| -> Result<&str, String> {
                    objectives.refresh()?;
                    objectives.flush()?;
                    Ok("ok")
                })();
                obs.push((
                    "after".to_string(),
                    after
                        .map(|s| s.to_string())
                        .unwrap_or_else(|e| format!("error:{e}")),
                ));
                let match_ = objectives.match_mut().expect("match");
                obs.push(("objectives".to_string(), render_objectives(match_)));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn objectives_goldens() {
        for case in objectives_goldens::OBJECTIVES_CASES {
            let obs = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(obs, expected, "objectives case {}", case.name);
        }
    }
}
