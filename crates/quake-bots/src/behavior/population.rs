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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    struct StubDirector {
        roster: Vec<(ActorId, i32)>,
        moved: std::cell::RefCell<Vec<(i32, Vec3)>>,
        follow: std::cell::RefCell<Vec<(i32, i32)>>,
        cleared: std::cell::RefCell<Vec<i32>>,
    }

    impl PopulationDirector for StubDirector {
        fn request_move_to_point(
            &self,
            client: i32,
            point: Vec3,
        ) -> crate::behavior::orders::BotGoalStatus {
            self.moved.borrow_mut().push((client, point));
            2
        }

        fn request_follow_entity(
            &self,
            client: i32,
            entity: i32,
        ) -> crate::behavior::orders::BotGoalStatus {
            self.follow.borrow_mut().push((client, entity));
            2
        }

        fn clear_goal(&self, client: i32) {
            self.cleared.borrow_mut().push(client);
        }

        fn goal_status(&self, _client: i32) -> crate::behavior::orders::BotGoalStatus {
            3
        }

        fn roster(&self) -> Vec<(ActorId, i32)> {
            self.roster.clone()
        }

        fn frame(&self, _time_ms: i32) -> Vec<ActorCommand> {
            vec![]
        }
    }

    #[test]
    fn resolution_and_dead_actors() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 1);
        let dead = owner.actor(2, 2);
        let live = actor.clone();
        let population = SharedBotPopulation::new(
            Box::new(move |id: &ActorId| id == &live),
            StubDirector {
                roster: vec![(actor.clone(), 3)],
                moved: std::cell::RefCell::new(vec![]),
                follow: std::cell::RefCell::new(vec![]),
                cleared: std::cell::RefCell::new(vec![]),
            },
        );
        let point = Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        assert_eq!(population.request_move_to_point(&actor, point), 2);
        assert_eq!(population.request_follow_entity(&actor, 7), 2);
        assert_eq!(population.goal_status(&actor), 3);
        population.clear_goal(&actor);
        assert_eq!(population.director.cleared.borrow().len(), 1);
        // an actor the liveness gate rejects resolves to null client
        assert_eq!(population.request_move_to_point(&dead, point), 0);
        assert_eq!(population.request_follow_entity(&dead, 7), 0);
        assert_eq!(population.goal_status(&dead), 0);
        population.clear_goal(&dead);
        assert_eq!(population.director.cleared.borrow().len(), 1);
    }
}
