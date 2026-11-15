// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source events.
//! Port of the event shapes in
//! `src/app/bootstrap/simulation/q3/types.ts`:
//! entity events and player events.

/// Entity event.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceEntityEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Player event sequence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerEventSequence {
    External { time: f64 },
    Predictable { sequence: i64 },
}

/// Player event.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePlayerEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub abi_profile: String,
    pub player_state_bytes: usize,
    pub event: i32,
    pub parameter: i32,
    pub sequence: PlayerEventSequence,
    pub origin: [f64; 3],
    pub time: f64,
}

impl Q3SourceEntityEvent {
    pub fn kind() -> &'static str {
        "entity-event"
    }
}

impl Q3SourcePlayerEvent {
    pub fn kind() -> &'static str {
        "player-event"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_events() {
        let entity = Q3SourceEntityEvent {
            actor_slot: 1,
            actor_generation: 0,
            entity_number: 3,
            origin: [0.0, 0.0, 0.0],
            time: 1.5,
        };
        assert_eq!(Q3SourceEntityEvent::kind(), "entity-event");
        assert_eq!(entity.time, 1.5);
        let player = Q3SourcePlayerEvent {
            actor_slot: 1,
            actor_generation: 0,
            abi_profile: "q3-modern".to_string(),
            player_state_bytes: 468,
            event: 4013,
            parameter: 0,
            sequence: PlayerEventSequence::Predictable { sequence: 7 },
            origin: [0.0, 0.0, 0.0],
            time: 2.0,
        };
        assert_eq!(Q3SourcePlayerEvent::kind(), "player-event");
        assert_eq!(player.event, 4013);
        match player.sequence {
            PlayerEventSequence::Predictable { sequence } => assert_eq!(sequence, 7),
            PlayerEventSequence::External { .. } => unreachable!(),
        }
    }
}
