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
}
