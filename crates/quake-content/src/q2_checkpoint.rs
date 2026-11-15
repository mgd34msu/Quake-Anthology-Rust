// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation checkpoint kernels. Pure core of
//! `src/content/q2/foundation/checkpoint.ts`.

/// Foundation checkpoint version.
pub const CHECKPOINT_VERSION: i32 = 1;
/// Checkpoint links: 10 actor links.
pub const CHECKPOINT_LINKS: usize = 10;
/// Checkpoint callbacks: 8 named callbacks.
pub const CHECKPOINT_CALLBACKS: usize = 8;

/// Saved actor id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedActor {
    pub slot: i32,
    pub generation: i32,
}
/// Save an actor option.
pub fn save_actor(actor: Option<(i32, i32)>) -> Option<SavedActor> {
    actor.map(|(slot, generation)| SavedActor { slot, generation })
}
/// Restore validity: non-negative slot + generation.
pub fn actor_valid(saved: &SavedActor) -> bool {
    saved.slot >= 0 && saved.generation >= 0
}
/// Checkpoint error: missing actor reference.
pub fn checkpoint_error(saved: &SavedActor) -> String {
    format!(
        "Q2 checkpoint references missing actor {}:{}",
        saved.slot, saved.generation
    )
}
/// Counter presence rule (pure count of checkpoint counters).
pub fn counters_len(counters: usize) -> usize {
    counters
}

#[cfg(test)]
mod q2_checkpoint_tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(CHECKPOINT_VERSION, 1);
        assert_eq!(CHECKPOINT_LINKS, 10);
        assert_eq!(CHECKPOINT_CALLBACKS, 8);
    }

    #[test]
    fn actors() {
        assert_eq!(save_actor(None), None);
        assert_eq!(
            save_actor(Some((3, 2))),
            Some(SavedActor {
                slot: 3,
                generation: 2
            })
        );
        assert!(actor_valid(&SavedActor {
            slot: 0,
            generation: 0
        }));
        assert!(!actor_valid(&SavedActor {
            slot: -1,
            generation: 0
        }));
        assert_eq!(
            checkpoint_error(&SavedActor {
                slot: 3,
                generation: 2
            }),
            "Q2 checkpoint references missing actor 3:2"
        );
        assert_eq!(counters_len(4), 4);
    }
}
