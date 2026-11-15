// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod scene publication.
//! Port of the data shapes in
//! `src/world/session/mod-presentations.ts`:
//! scene publications, presentation sources, and active
//! presentations.

/// Published player state row.
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedClient {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub slot: i32,
    pub state_bytes: usize,
}

/// Published entity row.
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedEntity {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub state_bytes: usize,
    pub owned: bool,
    pub linked: bool,
    pub server_flags: i32,
    pub single_client: i32,
}

/// Published command row.
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedCommand {
    pub sequence: i32,
    pub recipient_slot: Option<u32>,
    pub recipient_generation: Option<u32>,
    pub text: String,
}

/// `QvmModScenePublication` — one publication frame.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModScenePublication {
    pub revision: i64,
    pub server_time: i64,
    pub game_state_revision: i64,
    pub clients: Vec<PublishedClient>,
    pub entities: Vec<PublishedEntity>,
    pub commands: Vec<PublishedCommand>,
}

impl QvmModScenePublication {
    pub fn new() -> Self {
        Self {
            revision: 0,
            server_time: 0,
            game_state_revision: 0,
            clients: Vec::new(),
            entities: Vec::new(),
            commands: Vec::new(),
        }
    }

    /// Latest command sequence for a viewer.
    pub fn latest_sequence(&self) -> i64 {
        self.commands
            .last()
            .map_or(0, |command| command.sequence as i64)
    }

    /// Commands addressed to a viewer (or broadcast).
    pub fn commands_for(&self, slot: u32, generation: u32) -> Vec<&PublishedCommand> {
        self.commands
            .iter()
            .filter(|command| {
                command.recipient_slot.is_none()
                    || (command.recipient_slot == Some(slot)
                        && command.recipient_generation == Some(generation))
            })
            .collect()
    }

    pub fn client_count(&self) -> usize {
        self.clients.len()
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }
}

impl Default for QvmModScenePublication {
    fn default() -> Self {
        Self::new()
    }
}

/// `ModQvmPresentationSource` generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationGeneration {
    pub generation: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publications() {
        let mut publication = QvmModScenePublication::new();
        assert_eq!(publication.latest_sequence(), 0);
        publication.commands.push(PublishedCommand {
            sequence: 7,
            recipient_slot: Some(1),
            recipient_generation: Some(0),
            text: "x".to_string(),
        });
        publication.commands.push(PublishedCommand {
            sequence: 8,
            recipient_slot: None,
            recipient_generation: None,
            text: "broadcast".to_string(),
        });
        assert_eq!(publication.latest_sequence(), 8);
        assert_eq!(publication.commands_for(1, 0).len(), 2);
        assert_eq!(publication.commands_for(2, 0).len(), 1);
        publication.clients.push(PublishedClient {
            actor_slot: 1,
            actor_generation: 0,
            slot: 0,
            state_bytes: 468,
        });
        publication.entities.push(PublishedEntity {
            actor_slot: 1,
            actor_generation: 0,
            entity_number: 3,
            state_bytes: 264,
            owned: true,
            linked: false,
            server_flags: 0,
            single_client: 0,
        });
        assert_eq!(publication.client_count(), 1);
        assert_eq!(publication.entity_count(), 1);
        let generation = PresentationGeneration { generation: 2 };
        assert_eq!(generation.generation, 2);
    }
}
