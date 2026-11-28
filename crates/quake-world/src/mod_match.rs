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
        for actor in [&request.carrier, &request.target].into_iter().flatten() {
            if !self.actors.is_live(actor) {
                return Err("Objective change references a retired actor".to_string());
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
