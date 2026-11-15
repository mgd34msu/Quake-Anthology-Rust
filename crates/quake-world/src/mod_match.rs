// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod match state.
//! Port of `src/world/session/mod-match.ts`.

use std::collections::HashMap;

use quake_contracts::gameplay::{MissionGate, ObjectiveId};
use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::source_match::{
    ObjectiveRow, SourceMatchPlayer, SourceMatchServices, SourceObjectiveBinding,
    SourceObjectiveChange, SourceObjectiveState,
};

use crate::registry::SessionActorRegistry;

#[path = "match_goldens.rs"]
mod match_goldens;

type SourceResolver<'a> = Box<dyn FnMut(&ActorId) -> Option<Box<dyn SourceMatchPlayer>> + 'a>;

struct ObjectiveEntry {
    token: u64,
    binding: Box<dyn SourceObjectiveBinding>,
}

/// Bindings borrow original source storage. The session retains no second score or objective state.
pub struct ModMatchState<'a> {
    actors: &'a SessionActorRegistry,
    primary: SourceResolver<'a>,
    sources: HashMap<ProviderId, SourceResolver<'a>>,
    source_tokens: HashMap<u64, ProviderId>,
    channels: HashMap<ObjectiveId, ObjectiveEntry>,
    objective_order: Vec<ObjectiveId>,
    objective_tokens: HashMap<u64, ObjectiveId>,
    closed: bool,
    next_token: u64,
}

impl<'a> ModMatchState<'a> {
    pub fn new(
        actors: &'a SessionActorRegistry,
        primary: impl FnMut(&ActorId) -> Option<Box<dyn SourceMatchPlayer>> + 'a,
    ) -> Self {
        Self {
            actors,
            primary: Box::new(primary),
            sources: HashMap::new(),
            source_tokens: HashMap::new(),
            channels: HashMap::new(),
            objective_order: Vec::new(),
            objective_tokens: HashMap::new(),
            closed: false,
            next_token: 1,
        }
    }

    fn fresh_token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token += 1;
        token
    }

    pub fn bind_source(
        &mut self,
        owner: ProviderId,
        resolve: impl FnMut(&ActorId) -> Option<Box<dyn SourceMatchPlayer>> + 'a,
    ) -> Result<u64, String> {
        if self.closed || self.sources.contains_key(&owner) {
            return Err(format!("Match source {owner} is already bound or closed"));
        }
        let token = self.fresh_token();
        self.sources.insert(owner.clone(), Box::new(resolve));
        self.source_tokens.insert(token, owner);
        Ok(token)
    }

    pub fn unbind_source(&mut self, token: u64) -> bool {
        match self.source_tokens.remove(&token) {
            Some(owner) => self.sources.remove(&owner),
            None => None,
        }
        .is_some()
    }

    pub fn bind_objective(
        &mut self,
        binding: Box<dyn SourceObjectiveBinding>,
    ) -> Result<u64, String> {
        if self.closed {
            return Err("Match objective owner is closed".to_string());
        }
        let id = binding.id().clone();
        if let Some(previous) = self.channels.get(&id) {
            return Err(format!(
                "Objective {id} is owned by {}; {} cannot claim it",
                previous.binding.owner(),
                binding.owner()
            ));
        }
        let token = self.fresh_token();
        self.objective_tokens.insert(token, id.clone());
        self.objective_order.push(id.clone());
        self.channels.insert(id, ObjectiveEntry { token, binding });
        Ok(token)
    }

    pub fn unbind_objective(&mut self, token: u64) -> bool {
        match self.objective_tokens.remove(&token) {
            Some(id) => {
                self.objective_order.retain(|known| known != &id);
                self.channels.remove(&id)
            }
            None => None,
        }
        .is_some()
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.sources.clear();
        self.source_tokens.clear();
        self.channels.clear();
        self.objective_order.clear();
        self.objective_tokens.clear();
    }

    fn read(
        &self,
        id: &str,
        token: u64,
        value: SourceObjectiveState,
    ) -> Option<SourceObjectiveState> {
        if self.closed {
            return None;
        }
        match self.channels.get(id) {
            Some(entry) if entry.token == token => {}
            _ => return None,
        }
        let live = |actor: &Option<ActorId>| match actor {
            Some(actor) if self.actors.is_live(actor) => Some(actor.clone()),
            _ => None,
        };
        Some(SourceObjectiveState {
            stage: value.stage,
            complete: value.complete,
            carrier: live(&value.carrier),
            target: live(&value.target),
        })
    }
}

impl<'a> SourceMatchServices for ModMatchState<'a> {
    fn player(&mut self, actor: &ActorId) -> Result<Option<Box<dyn SourceMatchPlayer>>, String> {
        if self.closed || !self.actors.is_live(actor) {
            return Ok(None);
        }
        let owned = self.actors.resolve_owned(actor);
        let source_player = match &owned {
            Some(owned) => self
                .sources
                .get_mut(owned.owner())
                .and_then(|resolve| resolve(actor)),
            None => None,
        };
        let player = source_player.or_else(|| (self.primary)(actor));
        if let Some(player) = &player {
            match &owned {
                Some(owned) if owned.owner() == player.owner() => {}
                _ => {
                    return Err("Match player belongs to another original actor owner".to_string());
                }
            }
        }
        Ok(player)
    }

    fn bind_objective(&mut self, binding: Box<dyn SourceObjectiveBinding>) -> Result<u64, String> {
        ModMatchState::bind_objective(self, binding)
    }

    fn unbind_objective(&mut self, token: u64) -> bool {
        ModMatchState::unbind_objective(self, token)
    }

    fn objective(&mut self, id: &str) -> Option<SourceObjectiveState> {
        let entry = self.channels.get(id)?;
        let value = entry.binding.read();
        self.read(id, entry.token, value)
    }

    fn change_objective(
        &mut self,
        id: &str,
        request: SourceObjectiveChange,
    ) -> Result<Option<SourceObjectiveState>, String> {
        if !self.channels.contains_key(id) {
            return Err(format!("Objective {id} has no admitted source owner"));
        }
        for actor in [&request.carrier, &request.target] {
            if let Some(actor) = actor {
                if !self.actors.is_live(actor) {
                    return Err("Objective change references a retired actor".to_string());
                }
            }
        }
        let token = {
            let entry = self.channels.get_mut(id).expect("objective bound");
            entry.token
        };
        {
            let entry = self.channels.get_mut(id).expect("objective bound");
            entry.binding.change(request);
        }
        Ok(match self.channels.get(id) {
            Some(entry) if entry.token == token => {
                let value = entry.binding.read();
                self.read(id, token, value)
            }
            _ => None,
        })
    }

    fn objectives(&mut self) -> Vec<ObjectiveRow> {
        let mut rows = Vec::new();
        let ids = self.objective_order.clone();
        for id in ids {
            let (token, bot_goal) = {
                let entry = self.channels.get(&id).expect("objective bound");
                (entry.token, entry.binding.bot_goal())
            };
            let value = self.channels.get(&id).map(|entry| entry.binding.read());
            if let Some(value) = value {
                if let Some(state) = self.read(&id, token, value) {
                    rows.push(ObjectiveRow {
                        id: id.clone(),
                        state,
                        bot_goal,
                    });
                }
            }
        }
        rows
    }

    fn gates(&mut self) -> Vec<MissionGate> {
        let mut gates = Vec::new();
        let ids = self.objective_order.clone();
        for id in ids {
            let campaign_gate = self
                .channels
                .get(&id)
                .map(|entry| entry.binding.campaign_gate())
                .unwrap_or(false);
            if !campaign_gate {
                continue;
            }
            if let Some(state) = self.objective(&id) {
                gates.push(MissionGate {
                    objective: id.clone(),
                    satisfied: state.complete,
                });
            }
        }
        gates
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use quake_contracts::identity::OwnedActor;
    use quake_contracts::source_match::{
        original_team, read_source_match_field, source_score, source_team, source_team_command,
        validate_source_match_field, write_source_match_field, SourceMatchField,
        SourcePrimaryMatch, SourceTeamCommand, SourceTeamValue,
    };

    struct TestPlayer {
        owner: ProviderId,
        team: Option<String>,
        score: f64,
    }

    impl SourceMatchPlayer for TestPlayer {
        fn owner(&self) -> &ProviderId {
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

    struct TestBinding {
        owner: ProviderId,
        id: ObjectiveId,
        campaign_gate: bool,
        bot_goal: bool,
        state: RefCell<SourceObjectiveState>,
    }

    impl SourceObjectiveBinding for TestBinding {
        fn owner(&self) -> &ProviderId {
            &self.owner
        }
        fn id(&self) -> &ObjectiveId {
            &self.id
        }
        fn campaign_gate(&self) -> bool {
            self.campaign_gate
        }
        fn bot_goal(&self) -> bool {
            self.bot_goal
        }
        fn read(&self) -> SourceObjectiveState {
            self.state.borrow().clone()
        }
        fn change(&mut self, request: SourceObjectiveChange) {
            let mut state = self.state.borrow_mut();
            state.stage = request.stage;
            state.carrier = request.carrier;
            state.target = request.target;
        }
    }

    fn render_player(player: Option<Box<dyn SourceMatchPlayer>>) -> String {
        match player {
            None => "null".to_string(),
            Some(player) => format!(
                "{}:{}:{}",
                player.owner(),
                player.team().unwrap_or_else(|| "null".to_string()),
                player.score()
            ),
        }
    }

    fn render_state(state: Option<SourceObjectiveState>) -> String {
        match state {
            None => "null".to_string(),
            Some(state) => {
                let id = |actor: &Option<ActorId>| match actor {
                    Some(actor) => format!("{}:{}", actor.slot(), actor.generation()),
                    None => "null".to_string(),
                };
                format!(
                    "{}:{}:{}:{}",
                    state.stage,
                    state.complete,
                    id(&state.carrier),
                    id(&state.target)
                )
            }
        }
    }

    fn wrapped<T>(result: Result<T, String>, render: impl Fn(T) -> String) -> String {
        match result {
            Ok(value) => format!("{{\"value\":{}}}", render(value)),
            Err(error) => format!("{{\"error\":{}}}", error),
        }
    }

    fn wrapped_void(result: Result<(), String>) -> String {
        match result {
            Ok(()) => "{}".to_string(),
            Err(error) => format!("{{\"error\":{}}}", error),
        }
    }

    fn wrapped_player(result: Result<Option<Box<dyn SourceMatchPlayer>>, String>) -> String {
        wrapped(result, render_player)
    }

    fn wrapped_state(result: Result<Option<SourceObjectiveState>, String>) -> String {
        match result {
            Ok(state) => format!("{{\"value\":{}}}", render_state(state)),
            Err(error) => format!("{{\"error\":{}}}", error),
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

    fn team_values() -> Vec<SourceTeamValue> {
        vec![
            SourceTeamValue {
                value: 1.0,
                team: Some("red".to_string()),
            },
            SourceTeamValue {
                value: 2.0,
                team: Some("blue".to_string()),
            },
        ]
    }

    fn run_case(case: &match_goldens::MatchCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "player-primary" => {
                let (actors, actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                match state.player(actor.id()) {
                    Ok(player) => obs.push(("value".to_string(), render_player(player))),
                    Err(error) => obs.push(("error".to_string(), error)),
                }
            }
            "player-source-wins" => {
                let (actors, actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_source("test:mod".to_string(), |_| {
                        Some(Box::new(TestPlayer {
                            owner: "test:mod".to_string(),
                            team: Some("blue".to_string()),
                            score: 99.0,
                        }) as Box<dyn SourceMatchPlayer>)
                    })
                    .expect("bind source");
                match state.player(actor.id()) {
                    Ok(player) => obs.push(("value".to_string(), render_player(player))),
                    Err(error) => obs.push(("error".to_string(), error)),
                }
            }
            "player-owner-mismatch" => {
                let (actors, actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_source("test:mod".to_string(), |_| {
                        Some(Box::new(TestPlayer {
                            owner: "evil:mod".to_string(),
                            team: Some("red".to_string()),
                            score: 7.0,
                        }) as Box<dyn SourceMatchPlayer>)
                    })
                    .expect("bind source");
                obs.push((
                    "error".to_string(),
                    match state.player(actor.id()) {
                        Ok(_) => "{value:null}".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "player-dead" => {
                let (mut actors, actor) = setup();
                actors.release(&actor);
                let mut state = ModMatchState::new(&actors, primary());
                match state.player(actor.id()) {
                    Ok(player) => obs.push(("value".to_string(), render_player(player))),
                    Err(error) => obs.push(("error".to_string(), error)),
                }
            }
            "player-after-close" => {
                let (actors, actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state.close();
                match state.player(actor.id()) {
                    Ok(player) => obs.push(("value".to_string(), render_player(player))),
                    Err(error) => obs.push(("error".to_string(), error)),
                }
            }
            "bind-source-dup" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_source("test:mod".to_string(), |_| None)
                    .expect("bind first");
                obs.push((
                    "error".to_string(),
                    match state.bind_source("test:mod".to_string(), |_| None) {
                        Ok(_) => "bound".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "bind-source-unbind-rebind" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                let token = state
                    .bind_source("test:mod".to_string(), |_| None)
                    .expect("bind first");
                state.unbind_source(token);
                obs.push((
                    "value".to_string(),
                    match state.bind_source("test:mod".to_string(), |_| None) {
                        Ok(_) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "bind-objective" => {
                let (actors, actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:obj".to_string(),
                        campaign_gate: true,
                        bot_goal: true,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "start".to_string(),
                            complete: false,
                            carrier: Some(actor.id().clone()),
                            target: None,
                        }),
                    }))
                    .expect("bind objective");
                obs.push((
                    "value".to_string(),
                    render_state(state.objective("game:obj")),
                ));
            }
            "bind-objective-dup" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                let binding = || {
                    Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:obj".to_string(),
                        campaign_gate: false,
                        bot_goal: false,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "s".to_string(),
                            complete: false,
                            carrier: None,
                            target: None,
                        }),
                    }) as Box<dyn SourceObjectiveBinding>
                };
                state.bind_objective(binding()).expect("bind first");
                obs.push((
                    "error".to_string(),
                    match state.bind_objective(binding()) {
                        Ok(_) => "bound".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "objective-unbind" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                let token = state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:obj".to_string(),
                        campaign_gate: false,
                        bot_goal: false,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "s".to_string(),
                            complete: true,
                            carrier: None,
                            target: None,
                        }),
                    }))
                    .expect("bind objective");
                state.unbind_objective(token);
                obs.push((
                    "value".to_string(),
                    render_state(state.objective("game:obj")),
                ));
            }
            "change-objective" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:obj".to_string(),
                        campaign_gate: true,
                        bot_goal: true,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "start".to_string(),
                            complete: false,
                            carrier: None,
                            target: None,
                        }),
                    }))
                    .expect("bind objective");
                match state.change_objective(
                    "game:obj",
                    SourceObjectiveChange {
                        stage: "end".to_string(),
                        carrier: None,
                        target: None,
                    },
                ) {
                    Ok(next) => obs.push(("value".to_string(), render_state(next))),
                    Err(error) => obs.push(("error".to_string(), error)),
                }
            }
            "change-objective-errors" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:obj".to_string(),
                        campaign_gate: false,
                        bot_goal: false,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "s".to_string(),
                            complete: false,
                            carrier: None,
                            target: None,
                        }),
                    }))
                    .expect("bind objective");
                obs.push((
                    "missing".to_string(),
                    match state.change_objective(
                        "game:missing",
                        SourceObjectiveChange {
                            stage: "s".to_string(),
                            carrier: None,
                            target: None,
                        },
                    ) {
                        Ok(next) => format!("{{\"value\":{}}}", render_state(next)),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                let other_owner = quake_contracts::identity::create_identity_owner("match-oracle2");
                let ghost = other_owner.actor(99, 0);
                obs.push((
                    "retired".to_string(),
                    match state.change_objective(
                        "game:obj",
                        SourceObjectiveChange {
                            stage: "s".to_string(),
                            carrier: Some(ghost),
                            target: None,
                        },
                    ) {
                        Ok(next) => format!("{{\"value\":{}}}", render_state(next)),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
            }
            "objectives-gates" => {
                let (actors, _actor) = setup();
                let mut state = ModMatchState::new(&actors, primary());
                state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:done".to_string(),
                        campaign_gate: true,
                        bot_goal: true,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "end".to_string(),
                            complete: true,
                            carrier: None,
                            target: None,
                        }),
                    }))
                    .expect("bind done");
                state
                    .bind_objective(Box::new(TestBinding {
                        owner: "test:mod".to_string(),
                        id: "game:pending".to_string(),
                        campaign_gate: false,
                        bot_goal: false,
                        state: RefCell::new(SourceObjectiveState {
                            stage: "start".to_string(),
                            complete: false,
                            carrier: None,
                            target: None,
                        }),
                    }))
                    .expect("bind pending");
                let objectives = state
                    .objectives()
                    .iter()
                    .map(|row| format!("{}:{}:{}", row.id, row.state.stage, row.bot_goal))
                    .collect::<Vec<_>>()
                    .join(";");
                let gates = state
                    .gates()
                    .iter()
                    .map(|gate| format!("{}:{}", gate.objective, gate.satisfied))
                    .collect::<Vec<_>>()
                    .join(";");
                obs.push((
                    "value".to_string(),
                    format!("{{\"objectives\":{objectives}, \"gates\":{gates}}}"),
                ));
            }
            "source-team" => {
                obs.push((
                    "hit".to_string(),
                    format!(
                        "{{\"value\":{}}}",
                        source_team(&team_values(), 1.0)
                            .map(|team| team.unwrap_or_else(|| "null".to_string()))
                            .unwrap_or_else(|error| format!("{{error:{}}}", error))
                    ),
                ));
                obs.push((
                    "miss".to_string(),
                    match source_team(&team_values()[..1], 9.0) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "original".to_string(),
                    wrapped(
                        original_team(&team_values(), &Some("red".to_string())),
                        |v| v.to_string(),
                    ),
                ));
                obs.push((
                    "originalNull".to_string(),
                    wrapped(
                        original_team(
                            &[
                                SourceTeamValue {
                                    value: 1.0,
                                    team: Some("red".to_string()),
                                },
                                SourceTeamValue {
                                    value: 2.0,
                                    team: None,
                                },
                            ],
                            &None,
                        ),
                        |v| v.to_string(),
                    ),
                ));
                obs.push((
                    "originalMiss".to_string(),
                    match original_team(&team_values()[..1], &None) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
            }
            "validate-field" => {
                obs.push((
                    "valid".to_string(),
                    wrapped_void(validate_source_match_field(&SourceMatchField::Score)),
                ));
                obs.push((
                    "dupValue".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team {
                        values: vec![
                            SourceTeamValue {
                                value: 1.0,
                                team: Some("red".to_string()),
                            },
                            SourceTeamValue {
                                value: 1.0,
                                team: Some("blue".to_string()),
                            },
                        ],
                    }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "dupTeam".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team {
                        values: vec![
                            SourceTeamValue {
                                value: 1.0,
                                team: Some("red".to_string()),
                            },
                            SourceTeamValue {
                                value: 2.0,
                                team: Some("red".to_string()),
                            },
                        ],
                    }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "emptyTeam".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team {
                        values: vec![SourceTeamValue {
                            value: 1.0,
                            team: Some("".to_string()),
                        }],
                    }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "emptyValues".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team { values: vec![] }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "nanValue".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team {
                        values: vec![SourceTeamValue {
                            value: f64::NAN,
                            team: Some("red".to_string()),
                        }],
                    }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "negativeZeroDup".to_string(),
                    match validate_source_match_field(&SourceMatchField::Team {
                        values: vec![
                            SourceTeamValue {
                                value: -0.0,
                                team: Some("red".to_string()),
                            },
                            SourceTeamValue {
                                value: 0.0,
                                team: Some("blue".to_string()),
                            },
                        ],
                    }) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
            }
            "read-write-field" => {
                let (actors, actor) = setup();
                let mut services = Some(ModMatchState::new(&actors, primary()));
                obs.push((
                    "none".to_string(),
                    match read_source_match_field(
                        &mut None::<ModMatchState>,
                        actor.id(),
                        &SourceMatchField::Score,
                    ) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "score".to_string(),
                    wrapped(
                        read_source_match_field(
                            &mut services,
                            actor.id(),
                            &SourceMatchField::Score,
                        ),
                        |v| v.to_string(),
                    ),
                ));
                obs.push((
                    "team".to_string(),
                    wrapped(
                        read_source_match_field(
                            &mut services,
                            actor.id(),
                            &SourceMatchField::Team {
                                values: team_values(),
                            },
                        ),
                        |v| v.to_string(),
                    ),
                ));
                obs.push((
                    "writeScore".to_string(),
                    wrapped_void(write_source_match_field(
                        &mut services,
                        actor.id(),
                        &SourceMatchField::Score,
                        11.0,
                    )),
                ));
                obs.push((
                    "readBack".to_string(),
                    wrapped(
                        read_source_match_field(
                            &mut services,
                            actor.id(),
                            &SourceMatchField::Score,
                        ),
                        |v| v.to_string(),
                    ),
                ));
                obs.push((
                    "writeTeam".to_string(),
                    wrapped_void(write_source_match_field(
                        &mut services,
                        actor.id(),
                        &SourceMatchField::Team {
                            values: team_values(),
                        },
                        2.0,
                    )),
                ));
                obs.push((
                    "writeTeamMiss".to_string(),
                    match write_source_match_field(
                        &mut services,
                        actor.id(),
                        &SourceMatchField::Team {
                            values: team_values()[..1].to_vec(),
                        },
                        9.0,
                    ) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "writeNone".to_string(),
                    match write_source_match_field(
                        &mut None::<ModMatchState>,
                        actor.id(),
                        &SourceMatchField::Score,
                        1.0,
                    ) {
                        Ok(()) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push(("_scores".to_string(), "{}".to_string()));
            }
            "team-command" => {
                let profile = SourcePrimaryMatch {
                    score: 7.0,
                    teams: vec![SourceTeamCommand {
                        source: Some("s".to_string()),
                        team: Some("red".to_string()),
                        arguments: vec!["red-args".to_string()],
                    }],
                };
                obs.push((
                    "hit".to_string(),
                    wrapped(
                        source_team_command(&profile, &Some("red".to_string())),
                        |args| format!("[{}]", args.join(", ")),
                    ),
                ));
                obs.push((
                    "miss".to_string(),
                    match source_team_command(&profile, &Some("blue".to_string())) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "missNull".to_string(),
                    match source_team_command(&profile, &None) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
            }
            "source-score" => {
                obs.push((
                    "ok".to_string(),
                    wrapped(source_score(42.0), |v| v.to_string()),
                ));
                obs.push((
                    "frac".to_string(),
                    match source_score(1.5) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "tooBig".to_string(),
                    match source_score(0x8000_0000_i64 as f64) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
                obs.push((
                    "tooSmall".to_string(),
                    match source_score(-0x8000_0001_i64 as f64) {
                        Ok(_) => "{}".to_string(),
                        Err(error) => format!("{{\"error\":{}}}", error),
                    },
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn match_goldens() {
        for &case in match_goldens::MATCH_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "match case {}", case.name);
        }
    }
}
