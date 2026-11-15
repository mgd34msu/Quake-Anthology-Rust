// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ground + use-participant kernels. Pure core of
//! `src/content/q3/base/game/ground.ts` and `use-participant.ts`.

pub const ENTITYNUM_WORLD: usize = 1022;
pub const ENTITYNUM_NONE: usize = 1023;
pub const LOST_GROUND: i32 = -1;

/// Trace-hit ground resolution: actor hit keeps the actor, world hit
/// resolves to the world entity, anything else loses the ground.
#[derive(Clone, Copy, PartialEq)]
pub enum GroundHit {
    Actor,
    World,
    Miss,
}

/// Ground entity number from a trace hit.
pub fn trace_ground(hit: GroundHit, actor_slot: Option<usize>) -> Option<usize> {
    match hit {
        GroundHit::Actor => actor_slot,
        GroundHit::World => Some(ENTITYNUM_WORLD),
        GroundHit::Miss => None,
    }
}

/// Native ground number: null ground -> NONE slot, missing record -> NONE.
pub fn ground_number(ground_slot: Option<usize>) -> usize {
    ground_slot.unwrap_or(ENTITYNUM_NONE)
}

/// Lost-support sentinel: -1 retains the delayed continuation.
pub fn lost_ground() -> i32 {
    LOST_GROUND
}

/// `useClient` gating: participant must be live and a player with a
/// native client record; null participant or non-client -> None.
pub fn use_client(
    is_null: bool,
    is_entity: bool,
    has_client: bool,
    live: bool,
    is_player: bool,
    has_native: bool,
) -> Option<bool> {
    if is_null {
        return None;
    }
    if is_entity {
        return if has_client { Some(true) } else { None };
    }
    if !live || !is_player {
        return None;
    }
    Some(has_native)
}

/// `requireUseParticipant` error message for null activators.
pub const ACTIVATOR_ERROR: &str = "Target handler requires an activator";
/// `useClient` client-record error message.
pub const CLIENT_RECORD_ERROR: &str = "Admitted Q3 map player has no native client behavior record";

#[cfg(test)]
mod q3_ground_tests {
    use super::*;

    #[test]
    fn ground_kernels() {
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
        assert_eq!(lost_ground(), -1);
        assert_eq!(trace_ground(GroundHit::World, None), Some(1022));
        assert_eq!(trace_ground(GroundHit::Actor, Some(7)), Some(7));
        assert_eq!(trace_ground(GroundHit::Miss, None), None);
        assert_eq!(ground_number(Some(3)), 3);
        assert_eq!(ground_number(None), 1023);
    }

    #[test]
    fn use_participant_kernels() {
        assert_eq!(ACTIVATOR_ERROR, "Target handler requires an activator");
        assert!(use_client(true, false, false, false, false, false).is_none());
        assert!(use_client(false, true, true, false, false, false).is_some());
        assert!(use_client(false, true, false, false, false, false).is_none());
        assert!(use_client(false, false, false, false, true, true).is_none());
        assert!(use_client(false, false, false, true, false, true).is_none());
        assert!(use_client(false, false, false, true, true, true).is_some());
        assert!(use_client(false, false, false, true, true, false).is_some());
    }
}
