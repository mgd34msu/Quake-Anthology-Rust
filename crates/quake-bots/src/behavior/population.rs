// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared bot population. Port of `bots/behavior/population.ts`:
//! one decision controller drives all admitted bot actors
//! through ordinary player commands, resolving actor ids to
//! source clients through the director roster.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::session::ActorCommand;

use crate::behavior::orders::BotGoalStatus;

/// The director surface `SharedBotPopulation` resolves through.
pub trait PopulationDirector {
    fn request_move_to_point(&self, client: i32, point: Vec3) -> BotGoalStatus;
    fn request_follow_entity(&self, client: i32, entity: i32) -> BotGoalStatus;
    fn clear_goal(&self, client: i32);
    fn goal_status(&self, client: i32) -> BotGoalStatus;
    fn roster(&self) -> Vec<(ActorId, i32)>;
    fn frame(&self, time_ms: i32) -> Vec<ActorCommand>;
}

pub struct BotFrame {
    pub time_milliseconds: i32,
}

/// One decision controller drives all admitted bot actors through ordinary player commands.
pub struct SharedBotPopulation<D: PopulationDirector> {
    is_live: Box<dyn Fn(&ActorId) -> bool>,
    director: D,
}

impl<D: PopulationDirector> SharedBotPopulation<D> {
    pub fn new(is_live: Box<dyn Fn(&ActorId) -> bool>, director: D) -> Self {
        SharedBotPopulation { is_live, director }
    }

    pub fn request_move_to_point(&self, actor: &ActorId, point: Vec3) -> BotGoalStatus {
        match self.client_for(actor) {
            None => 0,
            Some(client) => self.director.request_move_to_point(client, point),
        }
    }

    /// The target number is from the director observation view, not the actor registry slot.
    pub fn request_follow_entity(&self, actor: &ActorId, entity: i32) -> BotGoalStatus {
        match self.client_for(actor) {
            None => 0,
            Some(client) => self.director.request_follow_entity(client, entity),
        }
    }

    pub fn clear_goal(&self, actor: &ActorId) {
        if let Some(client) = self.client_for(actor) {
            self.director.clear_goal(client);
        }
    }

    pub fn goal_status(&self, actor: &ActorId) -> BotGoalStatus {
        match self.client_for(actor) {
            None => 0,
            Some(client) => self.director.goal_status(client),
        }
    }

    fn client_for(&self, actor: &ActorId) -> Option<i32> {
        if !(self.is_live)(actor) {
            return None;
        }
        self.director
            .roster()
            .into_iter()
            .find(|(id, _)| id == actor)
            .map(|(_, client)| client)
    }

    pub fn frame(&self, frame: &BotFrame) -> Vec<ActorCommand> {
        let commands = self.director.frame(frame.time_milliseconds);
        let mut seen: Vec<ActorId> = Vec::new();
        for command in &commands {
            if !(self.is_live)(&command.actor) {
                panic!("Bot command targets an actor outside the shared world");
            }
            if seen.contains(&command.actor) {
                panic!("Two bot commands target the same actor in one frame");
            }
            seen.push(command.actor.clone());
        }
        commands
    }
}
