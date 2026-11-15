// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified presentation audience filter.
//! Port of `unifiedPresentationFor` from
//! `src/app/bootstrap/simulation/network-unified.ts`: audience
//! projection does not execute server actions or expose another seat's
//! private UI.

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::session::{
    Q1AddonEvent, Q1CompositionEvent, Q1Event, Q2CompositionEvent, Q2CtfEvent, Q2PlayerEvent,
    Q2PresentationEvent, Q2RereleaseEvent, Q2WeaponEvent, Q3SourceEvent, SimulationPresentation,
    SimulationPresentationEvent,
};

fn own(actor: &ActorId, target: Option<&ActorId>) -> bool {
    target.is_none_or(|target| target.equals(actor))
}

fn q1_composition_actor(event: &Q1CompositionEvent) -> Option<&ActorId> {
    match event {
        Q1CompositionEvent::SourceLog { actor, .. }
        | Q1CompositionEvent::ClientLeft { actor, .. }
        | Q1CompositionEvent::CtfStatus { actor, .. }
        | Q1CompositionEvent::Prompt { actor, .. }
        | Q1CompositionEvent::ClearPrompt { actor } => Some(actor),
        Q1CompositionEvent::Client { client } => Some(&client.actor),
        _ => None,
    }
}

fn q1_addon_player(event: &Q1AddonEvent) -> Option<Option<&ActorId>> {
    match event {
        Q1AddonEvent::RuneCollected { player, .. } => Some(Some(player)),
        Q1AddonEvent::Fog { player, .. } => Some(player.as_ref()),
        Q1AddonEvent::PunchAngle { player, .. } | Q1AddonEvent::ViewRoll { player, .. } => Some(Some(player)),
        _ => None,
    }
}

/// `unifiedPresentationFor`.
pub fn unified_presentation_for(
    actor: &ActorId,
    client: &ClientId,
    value: &SimulationPresentation,
) -> bool {
    if let Some(recipient) = &value.recipient {
        if !recipient.equals(actor) {
            return false;
        }
    }
    match &value.event {
        SimulationPresentationEvent::PresentationOwner { .. }
        | SimulationPresentationEvent::DebugGraph { .. }
        | SimulationPresentationEvent::Q3Character { .. }
        | SimulationPresentationEvent::Music { .. }
        | SimulationPresentationEvent::Q1Level { .. }
        | SimulationPresentationEvent::Q1Session { .. }
        | SimulationPresentationEvent::Q1Sky { .. }
        | SimulationPresentationEvent::Q1Client { .. } => true,
        SimulationPresentationEvent::ViewReset { actor: target, .. } => own(actor, Some(target)),
        SimulationPresentationEvent::Q1Fog { event } => own(actor, event.player.as_ref()),
        SimulationPresentationEvent::Q1 { event } => match event {
            Q1Event::ServerCommand { .. } => false,
            Q1Event::Message { player, .. }
            | Q1Event::Camera { player, .. }
            | Q1Event::Weapon { player, .. }
            | Q1Event::TeleportPlayer { player, .. }
            | Q1Event::Powerup { player, .. } => own(actor, Some(player)),
            Q1Event::Achievement { player, .. } => own(actor, player.as_ref()),
            _ => true,
        },
        SimulationPresentationEvent::Q1Composition { event } => match event {
            Q1CompositionEvent::SourceLog { .. } | Q1CompositionEvent::DeveloperMessage { .. } => false,
            Q1CompositionEvent::Addon { event } => match q1_addon_player(event) {
                Some(target) => own(actor, target),
                None if matches!(event, Q1AddonEvent::DeveloperMessage { .. }) => false,
                None => true,
            },
            Q1CompositionEvent::CtfStatus { actor: target, .. }
            | Q1CompositionEvent::Prompt { actor: target, .. }
            | Q1CompositionEvent::ClearPrompt { actor: target } => own(actor, Some(target)),
            Q1CompositionEvent::Client { .. }
            | Q1CompositionEvent::ClientLeft { .. }
            | Q1CompositionEvent::CtfCapture { .. }
            | Q1CompositionEvent::LevelPresentation { .. } => {
                let _ = q1_composition_actor(event);
                true
            }
        },
        SimulationPresentationEvent::Q2 { event } => match event {
            Q2PresentationEvent::Pickup { player, .. } => own(actor, Some(player)),
            Q2PresentationEvent::Centerprint { actor: target, .. }
            | Q2PresentationEvent::DamageIndicator { actor: target, .. } => own(actor, Some(target)),
            Q2PresentationEvent::Print { actor: target, .. } => own(actor, target.as_ref()),
            _ => true,
        },
        SimulationPresentationEvent::Q2Player { event } => match event {
            Q2PlayerEvent::Stufftext { .. } | Q2PlayerEvent::LoadMenu { .. } | Q2PlayerEvent::Trail { .. } => false,
            Q2PlayerEvent::Userinfo { .. } => true,
            Q2PlayerEvent::Print { target, .. } => own(actor, target.as_ref()),
            Q2PlayerEvent::View { actor: target, .. }
            | Q2PlayerEvent::Scoreboard { actor: target, .. }
            | Q2PlayerEvent::Inventory { actor: target, .. }
            | Q2PlayerEvent::Help { actor: target, .. }
            | Q2PlayerEvent::Chase { actor: target, .. } => own(actor, Some(target)),
        },
        SimulationPresentationEvent::Q2Composition { event } => match event {
            Q2CompositionEvent::Kick { .. } => false,
            Q2CompositionEvent::MissionpackEntity { .. } => true,
            Q2CompositionEvent::MissionpackPlayer { event } => own(actor, Some(match event {
                quake_contracts::session::Q2MissionPackPlayerEffect::TrackerPain { actor, .. }
                | quake_contracts::session::Q2MissionPackPlayerEffect::NukeBlind { actor, .. }
                | quake_contracts::session::Q2MissionPackPlayerEffect::Ir { actor, .. } => actor,
                quake_contracts::session::Q2MissionPackPlayerEffect::SphereCamera { actor, .. } => actor,
            })),
            Q2CompositionEvent::GrapplePrediction { actor: target, .. } => own(actor, Some(target)),
            Q2CompositionEvent::Ctf { event } => match event {
                Q2CtfEvent::GrappleCable { .. } | Q2CtfEvent::MatchStatus { .. } => true,
                Q2CtfEvent::Scoreboard { actor: target, .. }
                | Q2CtfEvent::Hud { actor: target, .. }
                | Q2CtfEvent::Menu { actor: target, .. }
                | Q2CtfEvent::AdminSettings { actor: target, .. } => own(actor, Some(target)),
            },
            Q2CompositionEvent::Lmctf { event } => {
                use quake_contracts::session::LmctfEvent;
                match event {
                    LmctfEvent::ScoreLog { .. } => false,
                    LmctfEvent::GrappleCable { .. } => true,
                    LmctfEvent::Menu { actor: target, .. }
                    | LmctfEvent::Scoreboard { actor: target, .. }
                    | LmctfEvent::Hud { actor: target, .. } => own(actor, Some(target)),
                }
            }
        },
        SimulationPresentationEvent::Q2Rerelease { event } => match event {
            Q2RereleaseEvent::Autosave | Q2RereleaseEvent::RestartLevel { .. } => false,
            Q2RereleaseEvent::Alpha { .. }
            | Q2RereleaseEvent::DynamicLight { .. }
            | Q2RereleaseEvent::PlayerDogtag { .. }
            | Q2RereleaseEvent::Flashlight { .. } => true,
            Q2RereleaseEvent::LocalizedPrint { actor: target, .. } => own(actor, target.as_ref()),
            Q2RereleaseEvent::MissionObjective { actor: target, .. }
            | Q2RereleaseEvent::MissionStatus { actor: target, .. }
            | Q2RereleaseEvent::ScreenBlend { actor: target, .. }
            | Q2RereleaseEvent::HelpComputer { actor: target, .. }
            | Q2RereleaseEvent::Fog { actor: target, .. }
            | Q2RereleaseEvent::Poi { actor: target, .. }
            | Q2RereleaseEvent::RemovePoi { actor: target, .. }
            | Q2RereleaseEvent::KeyedPoi { actor: target, .. }
            | Q2RereleaseEvent::DirectionalDamage { actor: target, .. }
            | Q2RereleaseEvent::HelpPath { actor: target, .. }
            | Q2RereleaseEvent::CoopRespawn { actor: target, .. }
            | Q2RereleaseEvent::Healthbar { actor: target, .. }
            | Q2RereleaseEvent::ItemVisibility { actor: target, .. } => own(actor, Some(target)),
            Q2RereleaseEvent::DebugShapes { .. }
            | Q2RereleaseEvent::WorldText { .. }
            | Q2RereleaseEvent::EndOfUnit { .. }
            | Q2RereleaseEvent::Story { .. }
            | Q2RereleaseEvent::Achievement { .. }
            | Q2RereleaseEvent::Sky { .. } => true,
        },
        SimulationPresentationEvent::Q3Source { event } => match event {
            Q3SourceEvent::ConsoleCommand { .. } | Q3SourceEvent::DropClient { .. } | Q3SourceEvent::Log { .. } => false,
            Q3SourceEvent::ServerCommand { client: target, .. } => *target < 0.0 || *target as u32 == client.slot(),
            _ => true,
        },
        SimulationPresentationEvent::Q2Weapon { event } => match event {
            Q2WeaponEvent::ViewWeapon { actor: target, .. } => own(actor, Some(target)),
            _ => true,
        },
    }
}

// ---------------------------------------------------------------------------
// Unified host projection helpers. Ports of `createUnifiedApplicationServerHost`
// pieces in `src/app/bootstrap/simulation/network-unified.ts` that do not
// depend on the authoritative simulation (input bounds, audience gating,
// resource keys, frame assembly).

use quake_contracts::protocol::{UnifiedUserCommand, UserCommand};
use quake_contracts::session::{EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload};
use quake_network::unified_resource::unified_resource_id;

/// `UserCommand` → `UnifiedUserCommand` (identical payload structs,
// different host enums).
pub fn to_unified(command: &UserCommand) -> UnifiedUserCommand {
    match command {
        UserCommand::Q1Netquake(value) => UnifiedUserCommand::Q1Netquake(value.clone()),
        UserCommand::Q1Quakeworld(value) => UnifiedUserCommand::Q1Quakeworld(value.clone()),
        UserCommand::Q2Classic(value) => UnifiedUserCommand::Q2Classic(value.clone()),
        UserCommand::Q2Rerelease(value) => UnifiedUserCommand::Q2Rerelease(value.clone()),
        UserCommand::Q3(value) => UnifiedUserCommand::Q3(value.clone()),
    }
}

/// `unifiedCommandInBounds` (`unified-control.ts`).
pub fn command_in_bounds(command: &UserCommand) -> bool {
    quake_contracts::protocol::unified_command_in_bounds(&to_unified(command))
}

/// `input` sequence guard (`createUnifiedApplicationServerHost.input`).
pub fn input_sequence_valid(sequence: f64) -> bool {
    sequence.is_finite()
        && sequence >= 0.0
        && sequence.fract() == 0.0
        && sequence <= 9_007_199_254_740_991.0
}

/// `permitted` (`network-unified.ts`): seat-scoped events never leave the
/// host; client-scoped events only reach their owner; transition/damage
/// simulation payloads and command/disconnect messages are host-only.
pub fn event_permitted(client: &ClientId, event: &SimulationEvent) -> bool {
    match &event.audience {
        EventAudience::Seat { .. } => return false,
        EventAudience::Client { client: target } => {
            if target != client {
                return false;
            }
        }
        EventAudience::World => {}
    }
    match &event.payload {
        SimulationEventPayload::Transition { .. } | SimulationEventPayload::Damage { .. } => false,
        SimulationEventPayload::Sound { .. } => true,
        SimulationEventPayload::Message { event, .. } => match event {
            NetworkEvent::CommandText { .. } | NetworkEvent::Disconnect { .. } => false,
            _ => true,
        },
    }
}

/// `UnifiedResourceKey` (`unified-frame-codec.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedResourceKey {
    pub content: String,
    pub path: String,
    pub digest: String,
    pub byte_length: i64,
}

fn valid_resource_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Resource key construction (`unified-control.ts` `key` validation).
pub fn resource_key(
    content: impl Into<String>,
    path: impl Into<String>,
    digest: impl Into<String>,
    byte_length: i64,
) -> Result<UnifiedResourceKey, String> {
    let key = UnifiedResourceKey {
        content: content.into(),
        path: path.into(),
        digest: digest.into(),
        byte_length,
    };
    if valid_resource_path(&key.path) {
        Ok(key)
    } else {
        Err("invalid resource member".to_string())
    }
}

/// `unifiedResourceId` (`unified-content.ts`).
pub fn resource_id(key: &UnifiedResourceKey) -> Result<String, String> {
    unified_resource_id(&key.content, &key.path, &key.digest, key.byte_length)
}

/// `presentationEvents` (`network-unified.ts`): audience-filter, then
/// redact the Q3 server-command client index and Q1 client userinfo.
pub fn redact_presentation_events(
    actor: &ActorId,
    client: &ClientId,
    events: &[SimulationPresentation],
) -> Vec<SimulationPresentation> {
    events
        .iter()
        .filter(|value| unified_presentation_for(actor, client, value))
        .map(|value| match &value.event {
            SimulationPresentationEvent::Q3Source {
                event: Q3SourceEvent::ServerCommand { text, .. },
            } => {
                let mut copy = value.clone();
                copy.event = SimulationPresentationEvent::Q3Source {
                    event: Q3SourceEvent::ServerCommand {
                        client: -1.0,
                        text: text.clone(),
                    },
                };
                copy
            }
            SimulationPresentationEvent::Q1Composition {
                event: Q1CompositionEvent::Client { client: snapshot },
            } => {
                let mut copy = value.clone();
                let mut snapshot = snapshot.clone();
                snapshot.userinfo = Vec::new();
                copy.event = SimulationPresentationEvent::Q1Composition {
                    event: Q1CompositionEvent::Client { client: snapshot },
                };
                copy
            }
            _ => value.clone(),
        })
        .collect()
}

/// `UnifiedPresentationFrame` (`unified-types.ts`): the per-player
/// projection carried by every unified exchange. Component, prediction,
/// model, character and world-text projections are simulation-owned in
/// TS; here they travel as audience-filtered presentation events.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedPresentationFrame {
    pub epoch: u32,
    pub acknowledged_input: f64,
    pub frame: u64,
    pub events: Vec<SimulationEvent>,
    pub presentations: Vec<SimulationPresentation>,
}

/// `frame` (`network-unified.ts`): filter simulation events by audience,
/// filter and redact presentation events.
pub fn assemble_frame(
    actor: &ActorId,
    client: &ClientId,
    epoch: u32,
    acknowledged_input: f64,
    frame: u64,
    output_events: &[SimulationEvent],
    presentation_events: &[SimulationPresentation],
) -> UnifiedPresentationFrame {
    UnifiedPresentationFrame {
        epoch,
        acknowledged_input,
        frame,
        events: output_events
            .iter()
            .filter(|event| event_permitted(client, event))
            .cloned()
            .collect(),
        presentations: redact_presentation_events(actor, client, presentation_events),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::session::{Q1Event, SimulationPresentationEvent};

    fn presentation(event: SimulationPresentationEvent) -> SimulationPresentation {
        SimulationPresentation {
            sequence: 1,
            content: "q1:base".to_string(),
            seconds: 0.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event,
        }
    }

    #[test]
    fn recipient_rejects_other_actor() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let mut value = presentation(SimulationPresentationEvent::PresentationOwner {
            event: quake_contracts::session::PresentationOwnerEvent::Retired {
                owner: quake_contracts::presentation::PresentationOwner { provider: "q1:base".to_string(), generation: 1 },
            },
        });
        value.recipient = Some(owner.actor(0, 1));
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &value));
    }

    #[test]
    fn server_command_and_log_hide_private_events() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let server_command = presentation(SimulationPresentationEvent::Q1 {
            event: Q1Event::ServerCommand { text: "stuff 1".to_string() },
        });
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &server_command));

        let log = presentation(SimulationPresentationEvent::Q3Source {
            event: Q3SourceEvent::Log { text: "private".to_string() },
        });
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &log));
    }

    #[test]
    fn q1_targeted_events_compare_actor() {
        let owner = create_identity_owner("test");
        let first = owner.actor(0, 0);
        let second = owner.actor(0, 1);
        let message = presentation(SimulationPresentationEvent::Q1 {
            event: Q1Event::Message { player: second.clone(), text: "hi".to_string(), center: false, args: None, parts: None },
        });
        assert!(!unified_presentation_for(&first, &owner.client(0, 0), &message));
        assert!(unified_presentation_for(&second, &owner.client(0, 1), &message));
    }

    #[test]
    fn input_bounds_follow_family() {
        use quake_contracts::protocol::{Q3UserCommand, UserCommand};
        let q3 = |forward: f64| {
            UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 100.0,
                angle_words: [0, 0, 0],
                buttons: 0.0,
                weapon: 0.0,
                forward_move: forward,
                right_move: 0.0,
                up_move: 0.0,
            })
        };
        assert!(command_in_bounds(&q3(127.0)));
        assert!(command_in_bounds(&q3(-128.0)));
        assert!(!command_in_bounds(&q3(128.0)));
        assert!(!command_in_bounds(&q3(0.5)));
        assert!(input_sequence_valid(0.0));
        assert!(input_sequence_valid(42.0));
        assert!(!input_sequence_valid(-1.0));
        assert!(!input_sequence_valid(1.5));
        assert!(!input_sequence_valid(f64::NAN));
        assert!(!input_sequence_valid(f64::INFINITY));
    }

    #[test]
    fn permitted_hides_seat_and_host_only_payloads() {
        use quake_contracts::gameplay::TransitionDecision;
        use quake_contracts::identity::create_identity_owner;
        use quake_contracts::math::Vec3;
        use quake_contracts::session::{EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload};
        use quake_contracts::time::SourceTime;

        let owner = create_identity_owner("test");
        let client = owner.client(0, 0);
        let other = owner.client(0, 1);
        let world_sound = SimulationEvent {
            sequence: 1,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Sound {
                resource: "resource:unified:abc".to_string(),
                actor: None,
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                channel: 3.0,
                volume: 1.0,
                attenuation: 1.0,
            },
        };
        assert!(event_permitted(&client, &world_sound));

        let mut seat = world_sound.clone();
        seat.audience = EventAudience::Seat { seat: owner.seat(0) };
        assert!(!event_permitted(&client, &seat));

        let mut foreign = world_sound.clone();
        foreign.audience = EventAudience::Client { client: other };
        assert!(!event_permitted(&client, &foreign));

        let own = SimulationEvent {
            sequence: 2,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::Client { client: client.clone() },
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::Print { level: 0, text: "hi".to_string() },
                source_presentation_sequence: None,
            },
        };
        assert!(event_permitted(&client, &own));

        let command_text = SimulationEvent {
            sequence: 3,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::Client { client: client.clone() },
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::CommandText { text: "quit".to_string() },
                source_presentation_sequence: None,
            },
        };
        assert!(!event_permitted(&client, &command_text));

        let transition = SimulationEvent {
            sequence: 4,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Transition {
                decision: TransitionDecision::Round { winner: None },
            },
        };
        assert!(!event_permitted(&client, &transition));
    }

    #[test]
    fn resource_key_and_id_round_trip() {
        let key = resource_key(
            "deadbeef",
            "maps/q2dm1.bsp",
            "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9",
            0,
        )
        .unwrap();
        assert!(resource_id(&key).unwrap().starts_with("resource:unified:"));
        assert!(resource_key("c", "../escape", "d", 0).is_err());
        assert!(resource_key("c", "a//b", "d", 0).is_err());
        assert!(resource_key("c", "C:/x", "d", 0).is_err());
    }

    #[test]
    fn server_command_redaction_spreads_to_all_clients() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let client = owner.client(0, 0);
        let value = presentation(SimulationPresentationEvent::Q3Source {
            event: Q3SourceEvent::ServerCommand { client: 2.0, text: "cfg x".to_string() },
        });
        let redacted = redact_presentation_events(&actor, &client, &[value]);
        assert_eq!(redacted.len(), 1);
        match &redacted[0].event {
            SimulationPresentationEvent::Q3Source { event: Q3SourceEvent::ServerCommand { client, .. } } => {
                assert_eq!(*client, -1.0);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
