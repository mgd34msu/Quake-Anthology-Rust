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
/// `useClient` missing-services error message.
pub const SHARED_ACTIVATOR_ERROR: &str = "Shared target activator requires actor observations";

/// `UseParticipant` (`content/q3/base/game/state.ts` `DamageParticipant`/`UseParticipant`):
/// native game entity vs shared actor. Native form carries actor
/// identity and client-record presence (mirrors `GameEntity.client`).
#[derive(Clone, Debug)]
pub enum UseParticipant {
    Native {
        actor: quake_contracts::identity::ActorId,
        has_client: bool,
    },
    Shared {
        actor: quake_contracts::identity::ActorId,
    },
}

/// `UseParticipantServices` (`content/q3/base/game/use-participant.ts`):
/// host seam for actor observation and native entity resolution.
pub trait UseParticipantServices {
    fn live(&self, actor: quake_contracts::identity::ActorId) -> bool;
    fn is_player(&self, actor: quake_contracts::identity::ActorId) -> bool;
    fn native(
        &self,
        actor: quake_contracts::identity::ActorId,
    ) -> Option<crate::game_state::GameEntity>;
    fn event(&mut self, actor: quake_contracts::identity::ActorId, event: i32, parameter: i32);
}

/// `useActor` (`use-participant.ts`): entity yields `actor.id`,
/// shared actor yields `actor`.
pub fn use_actor(participant: &UseParticipant) -> quake_contracts::identity::ActorId {
    match participant {
        UseParticipant::Native { actor, .. } => actor.clone(),
        UseParticipant::Shared { actor } => actor.clone(),
    }
}

/// `requireUseParticipant` (`use-participant.ts`): non-null gate.
pub fn require_use_participant(
    participant: Option<UseParticipant>,
) -> Result<UseParticipant, &'static str> {
    participant.ok_or(ACTIVATOR_ERROR)
}

/// `useClient` (`use-participant.ts`): full resolution through
/// `UseParticipantServices`. Null participant or a native
/// entity without a client record -> `Ok(None)`; a shared
/// participant without services -> `Err(SHARED_ACTIVATOR_ERROR)`;
/// an admitted shared player with no native entity ->
/// `Err(CLIENT_RECORD_ERROR)`; otherwise the resolved client
/// actor. `native()` yielding `None` is the representable
/// "no native client behavior record" signal through this seam
/// (mirrors the `use_client` kernel's `has_native` predicate;
/// `GameEntity` carries no client field in this port, so the
/// entity-without-record sub-case has no other signal).
pub fn use_client_resolved(
    participant: Option<&UseParticipant>,
    services: Option<&dyn UseParticipantServices>,
) -> Result<Option<quake_contracts::identity::ActorId>, &'static str> {
    let participant = match participant {
        None => return Ok(None),
        Some(participant) => participant,
    };
    match participant {
        UseParticipant::Native { actor, has_client } => {
            if *has_client {
                Ok(Some(actor.clone()))
            } else {
                Ok(None)
            }
        }
        UseParticipant::Shared { actor } => {
            let services = match services {
                None => return Err(SHARED_ACTIVATOR_ERROR),
                Some(services) => services,
            };
            if !services.live(actor.clone()) || !services.is_player(actor.clone()) {
                return Ok(None);
            }
            match services.native(actor.clone()) {
                None => Err(CLIENT_RECORD_ERROR),
                Some(_) => Ok(Some(actor.clone())),
            }
        }
    }
}
