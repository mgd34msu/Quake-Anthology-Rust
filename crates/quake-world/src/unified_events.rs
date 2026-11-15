// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified simulation-event codec.
//! Port of `readUnifiedSimulationEvent`/`writeUnifiedSimulationEvent`
//! in `src/app/bootstrap/network/unified-event-codec.ts`.
//!
//! The presentation-event codec (`readUnifiedPresentationEvents`) stays
//! host-bound until the presentation contract layer ports.

use serde_json::{json, Value};

use quake_contracts::gameplay::{
    ArmorState, AttackProvenance, AttackProvenanceCause, DamageDecision, DamageDecisionFeedback,
    DamageMutation, DamageOutcome, DamageRequest, PoweredProtectionState, RegularArmorState,
    TransitionDecision,
};
use quake_contracts::identity::{ActorId, ClientId, IdentityOwner, SeatId};
use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::player::{Q2PlayerView, Q2ScoreRow, Q2ViewTimer};
use quake_contracts::session::{
    CtfStatus, DebugGraphEvent, DebugLine, EventAudience, LmctfEvent, LmctfScoreRow, ModuleRecord,
    MusicEvent, NetworkEvent, PresentationOwnerEvent, Q1AddonEvent, Q1BeamStyle, Q1CharacterAttack,
    Q1ClientMetadataEvent, Q1ClientSnapshot, Q1CompositionEvent, Q1Effect, Q1Event, Q1FogEvent,
    Q1FogTransition, Q1IntermissionResult, Q1MessageArg, Q1MessagePart, Q1Powerup, Q1SessionEvent,
    Q1SkyEvent, Q1SoundChannel, Q1Weapon, Q1SourceFinale, Q2CtfAdminSettings, Q2CtfEvent, Q2CtfScoreRow, Q2CompositionEvent,
    Q2Fog, Q2FogState, Q2HeightFog, Q2LightCone, Q2MissionPackEntityEvent, Q2MissionPackPlayerEffect,
    Q2PlayerEvent, Q2PresentationEvent, Q2PresentationSoundLoop, Q2RereleaseEvent, Q2RereleaseLevelEntry,
    Q2WeaponEvent, Q3AbiProfile, Q3CharacterEvent, Q3Sequence, Q3SourceEntityState, Q3SourceEvent,
    Q3Trajectory, SimulationEvent, SimulationEventPayload, SimulationPresentation,
    SimulationPresentationEvent, ViewResetReason, WorldTextInput, WorldTextOrientation,
};
use quake_contracts::time::SourceTime;
use quake_persistence::save_value::{namespaced, SaveFormatError, SaveReader};

pub const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

pub fn error(message: impl Into<String>) -> SaveFormatError {
    SaveFormatError {
        path: "unified-event".to_string(),
        message: message.into(),
    }
}

fn read_vector(reader: &SaveReader<'_>) -> Result<Vec3, SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.finite()? as f32,
        y: reader.field("y")?.finite()? as f32,
        z: reader.field("z")?.finite()? as f32,
    })
}

fn wire_vector(value: &Vec3) -> Value {
    json!({ "x": value.x, "y": value.y, "z": value.z })
}

fn read_actor(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<ActorId, SaveFormatError> {
    Ok(owner.actor(
        reader.field("slot")?.integer(0)? as u32,
        reader.field("generation")?.integer(0)? as u32,
    ))
}

pub fn wire_actor(actor: &ActorId) -> Value {
    json!({ "slot": actor.slot(), "generation": actor.generation() })
}

fn read_optional_actor(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Option<ActorId>, SaveFormatError> {
    reader.nullable(|value| read_actor(&value, owner))
}

fn optional_field<'a>(
    reader: &'a SaveReader<'a>,
    name: &str,
) -> Result<Option<SaveReader<'a>>, SaveFormatError> {
    let value = reader.field(name)?;
    Ok(if value.raw().is_none() { None } else { Some(value) })
}

fn read_resource_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    let rest = value.strip_prefix("resource:").ok_or_else(|| error("expected negotiated unified resource identity"))?;
    let hex = rest.strip_prefix("unified:").ok_or_else(|| error("expected negotiated unified resource identity"))?;
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return Err(error("expected negotiated unified resource identity"));
    }
    Ok(value)
}

fn read_source_time(reader: &SaveReader<'_>) -> Result<SourceTime, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["seconds", "milliseconds"])?.as_str() {
        "seconds" => SourceTime::Seconds(reader.field("value")?.finite()?),
        _ => SourceTime::Milliseconds(reader.field("value")?.finite()?),
    })
}

fn write_source_time(time: &SourceTime) -> Value {
    match time {
        SourceTime::Seconds(value) => json!({ "kind": "seconds", "value": value }),
        SourceTime::Milliseconds(value) => json!({ "kind": "milliseconds", "value": value }),
    }
}

fn read_audience(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<EventAudience, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["world", "seat", "client"])?.as_str() {
        "world" => EventAudience::World,
        "seat" => EventAudience::Seat {
            seat: owner.seat(reader.field("seat")?.field("index")?.integer(0)? as u32),
        },
        _ => EventAudience::Client {
            client: owner.client(
                reader.field("client")?.field("slot")?.integer(0)? as u32,
                reader.field("client")?.field("generation")?.integer(0)? as u32,
            ),
        },
    })
}

fn write_audience(audience: &EventAudience) -> Value {
    match audience {
        EventAudience::World => json!({ "kind": "world" }),
        EventAudience::Seat { seat } => json!({ "kind": "seat", "seat": { "index": seat.index() } }),
        EventAudience::Client { client } => {
            json!({ "kind": "client", "client": { "slot": client.slot(), "generation": client.generation() } })
        }
    }
}

fn read_native_cause(reader: &SaveReader<'_>) -> Result<quake_contracts::gameplay::Q2NativeCause, SaveFormatError> {
    Ok(match reader.field("edition")?.choice(&["classic", "rerelease"])?.as_str() {
        "classic" => quake_contracts::gameplay::Q2NativeCause::Classic {
            game: reader.field("game")?.choice(&["base", "xatrix", "rogue", "ctf"])?,
            value: reader.field("value")?.finite()?,
        },
        _ => quake_contracts::gameplay::Q2NativeCause::Rerelease {
            id: reader.field("id")?.finite()? as i64,
            friendly_fire: reader.field("friendlyFire")?.boolean()?,
            no_point_loss: reader.field("noPointLoss")?.boolean()?,
        },
    })
}

fn read_cause(reader: &SaveReader<'_>) -> Result<AttackProvenanceCause, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["q1", "q2", "q3", "environment"])?.as_str() {
        "q1" => AttackProvenanceCause::Q1 {
            death_type: reader.field("deathType")?.string()?,
            armor_effect: reader.field("armorEffect")?.nullable(|value| value.choice(&["bypass", "half-effectiveness"]))?,
        },
        "q2" => AttackProvenanceCause::Q2 {
            means_of_death: reader.field("meansOfDeath")?.finite()? as i32,
            damage_flags: reader.field("damageFlags")?.finite()? as i32,
            native: match reader.field("native") {
                Ok(native) => native.nullable(|value| read_native_cause(&value))?,
                Err(_) => None,
            },
        },
        "q3" => AttackProvenanceCause::Q3 {
            means_of_death: reader.field("meansOfDeath")?.finite()? as i32,
            damage_flags: reader.field("damageFlags")?.finite()? as i32,
        },
        _ => AttackProvenanceCause::Environment {
            hazard: reader
                .field("hazard")?
                .choice(&["fall", "drown", "lava", "slime", "crush", "trigger"])?,
        },
    })
}

fn write_cause(cause: &AttackProvenanceCause) -> Value {
    match cause {
        AttackProvenanceCause::Q1 { death_type, armor_effect } => {
            let mut value = json!({ "kind": "q1", "deathType": death_type });
            if let Some(effect) = armor_effect {
                value["armorEffect"] = json!(effect);
            }
            value
        }
        AttackProvenanceCause::Q2 { means_of_death, damage_flags, native } => {
            let mut value = json!({ "kind": "q2", "meansOfDeath": means_of_death, "damageFlags": damage_flags });
            if let Some(native) = native {
                value["native"] = match native {
                    quake_contracts::gameplay::Q2NativeCause::Classic { game, value } => {
                        json!({ "edition": "classic", "game": game, "value": value })
                    }
                    quake_contracts::gameplay::Q2NativeCause::Rerelease { id, friendly_fire, no_point_loss } => json!({
                        "edition": "rerelease", "id": id, "friendlyFire": friendly_fire, "noPointLoss": no_point_loss,
                    }),
                };
            }
            value
        }
        AttackProvenanceCause::Q3 { means_of_death, damage_flags } => {
            json!({ "kind": "q3", "meansOfDeath": means_of_death, "damageFlags": damage_flags })
        }
        AttackProvenanceCause::Environment { hazard } => {
            json!({ "kind": "environment", "hazard": hazard })
        }
    }
}

fn read_provenance(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<AttackProvenance, SaveFormatError> {
    Ok(AttackProvenance {
        sequence: reader.field("sequence")?.finite()? as i64,
        time: read_source_time(&reader.field("time")?)?,
        attacker: read_optional_actor(&reader.field("attacker")?, owner)?,
        inflictor: read_optional_actor(&reader.field("inflictor")?, owner)?,
        originating_projectile: match optional_field(reader, "originatingProjectile")? {
            Some(value) => value.nullable(|item| read_actor(&item, owner))?,
            None => None,
        },
        weapon: reader.field("weapon")?.nullable(|value| namespaced(&value))?,
        weapon_provider: namespaced(&reader.field("weaponProvider")?)?,
        damage_powerup_owner: match optional_field(reader, "damagePowerupOwner")? {
            Some(value) => value.nullable(|item| namespaced(&item))?,
            None => None,
        },
        combat_provider: namespaced(&reader.field("combatProvider")?)?,
        inventory_provider: namespaced(&reader.field("inventoryProvider")?)?,
        movement_provider: namespaced(&reader.field("movementProvider")?)?,
        cause: read_cause(&reader.field("cause")?)?,
    })
}

fn write_provenance(provenance: &AttackProvenance) -> Value {
    let mut value = json!({
        "sequence": provenance.sequence,
        "time": write_source_time(&provenance.time),
        "attacker": provenance.attacker.as_ref().map(wire_actor),
        "inflictor": provenance.inflictor.as_ref().map(wire_actor),
        "weapon": provenance.weapon,
        "weaponProvider": provenance.weapon_provider,
        "combatProvider": provenance.combat_provider,
        "inventoryProvider": provenance.inventory_provider,
        "movementProvider": provenance.movement_provider,
        "cause": write_cause(&provenance.cause),
    });
    if let Some(projectile) = &provenance.originating_projectile {
        value["originatingProjectile"] = wire_actor(projectile);
    }
    if let Some(owner) = &provenance.damage_powerup_owner {
        value["damagePowerupOwner"] = json!(owner);
    }
    value
}

fn read_armor_state(reader: &SaveReader<'_>) -> Result<ArmorState, SaveFormatError> {
    let regular_reader = reader.field("regular")?;
    let regular = match regular_reader.field("kind")?.choice(&["none", "q1", "q2", "q3", "source"])?.as_str() {
        "none" => RegularArmorState::None,
        "q1" => RegularArmorState::Q1 {
            points: regular_reader.field("points")?.finite()?,
            absorption: regular_reader.field("absorption")?.finite()?,
            item: namespaced(&regular_reader.field("item")?)?,
        },
        "q2" => RegularArmorState::Q2 {
            points: regular_reader.field("points")?.finite()?,
            normal_protection: regular_reader.field("normalProtection")?.finite()?,
            energy_protection: regular_reader.field("energyProtection")?.finite()?,
            item: namespaced(&regular_reader.field("item")?)?,
        },
        "q3" => RegularArmorState::Q3 {
            points: regular_reader.field("points")?.finite()?,
            protection: regular_reader.field("protection")?.finite()?,
        },
        _ => RegularArmorState::Source {
            points: regular_reader.field("points")?.finite()?,
            item: regular_reader.field("item")?.nullable(|value| namespaced(&value))?,
        },
    };
    let powered_reader = reader.field("powered")?;
    let powered = match powered_reader.field("kind")?.choice(&["none", "screen", "shield"])?.as_str() {
        "none" => PoweredProtectionState::None,
        "screen" => PoweredProtectionState::Screen { cells: powered_reader.field("cells")?.finite()? },
        _ => PoweredProtectionState::Shield { cells: powered_reader.field("cells")?.finite()? },
    };
    Ok(ArmorState { regular, powered })
}

fn write_armor_state(armor: &ArmorState) -> Value {
    let regular = match &armor.regular {
        RegularArmorState::None => json!({ "kind": "none" }),
        RegularArmorState::Q1 { points, absorption, item } => json!({ "kind": "q1", "points": points, "absorption": absorption, "item": item }),
        RegularArmorState::Q2 { points, normal_protection, energy_protection, item } => json!({
            "kind": "q2", "points": points, "normalProtection": normal_protection, "energyProtection": energy_protection, "item": item,
        }),
        RegularArmorState::Q3 { points, protection } => json!({ "kind": "q3", "points": points, "protection": protection }),
        RegularArmorState::Source { points, item } => json!({ "kind": "source", "points": points, "item": item }),
    };
    let powered = match &armor.powered {
        PoweredProtectionState::None => json!({ "kind": "none" }),
        PoweredProtectionState::Screen { cells } => json!({ "kind": "screen", "cells": cells }),
        PoweredProtectionState::Shield { cells } => json!({ "kind": "shield", "cells": cells }),
    };
    json!({ "regular": regular, "powered": powered })
}

fn read_mutation(reader: &SaveReader<'_>) -> Result<DamageMutation, SaveFormatError> {
    match reader.field("kind")?.choice(&["health", "armor", "source-velocity", "impulse"])?.as_str() {
        "health" => Ok(DamageMutation::Health {
            before: reader.field("before")?.finite()?,
            after: reader.field("after")?.finite()?,
        }),
        "armor" => Ok(DamageMutation::Armor {
            before: read_armor_state(&reader.field("before")?)?,
            after: read_armor_state(&reader.field("after")?)?,
        }),
        "source-velocity" => Ok(DamageMutation::SourceVelocity {
            before: read_vector(&reader.field("before")?)?,
            after: read_vector(&reader.field("after")?)?,
            movement_provider: namespaced(&reader.field("movementProvider")?)?,
        }),
        _ => Ok(DamageMutation::Impulse {
            impulse: read_vector(&reader.field("impulse")?)?,
            movement_provider: namespaced(&reader.field("movementProvider")?)?,
        }),
    }
}

fn write_mutation(mutation: &DamageMutation) -> Value {
    match mutation {
        DamageMutation::Health { before, after } => json!({ "kind": "health", "before": before, "after": after }),
        DamageMutation::Armor { before, after } => {
            json!({ "kind": "armor", "before": write_armor_state(before), "after": write_armor_state(after) })
        }
        DamageMutation::SourceVelocity { before, after, movement_provider } => json!({
            "kind": "source-velocity", "before": wire_vector(before), "after": wire_vector(after), "movementProvider": movement_provider,
        }),
        DamageMutation::Impulse { impulse, movement_provider } => json!({
            "kind": "impulse", "impulse": wire_vector(impulse), "movementProvider": movement_provider,
        }),
    }
}

fn read_damage_request(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<DamageRequest, SaveFormatError> {
    Ok(DamageRequest {
        attack: read_provenance(&reader.field("attack")?, owner)?,
        target: read_actor(&reader.field("target")?, owner)?,
        amount: reader.field("amount")?.finite()?,
        knockback: reader.field("knockback")?.finite()?,
        direction: read_vector(&reader.field("direction")?)?,
        point: read_vector(&reader.field("point")?)?,
        normal: read_vector(&reader.field("normal")?)?,
        delivery: reader.field("delivery")?.choice(&["direct", "radius"])?,
    })
}

fn write_damage_request(request: &DamageRequest) -> Value {
    json!({
        "attack": write_provenance(&request.attack),
        "target": wire_actor(&request.target),
        "amount": request.amount,
        "knockback": request.knockback,
        "direction": wire_vector(&request.direction),
        "point": wire_vector(&request.point),
        "normal": wire_vector(&request.normal),
        "delivery": request.delivery,
    })
}

fn read_decision(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<DamageDecision, SaveFormatError> {
    let feedback = match optional_field(reader, "feedback")? {
        Some(feedback_reader) => feedback_reader.nullable(|value| {
            Ok(match value.field("kind")?.choice(&["q2", "q3"])?.as_str() {
                "q2" => DamageDecisionFeedback::Q2 {
                    power_armor: value.field("powerArmor")?.finite()?,
                    armor: value.field("armor")?.finite()?,
                    blood: value.field("blood")?.finite()?,
                    knockback: value.field("knockback")?.finite()?,
                },
                _ => DamageDecisionFeedback::Q3 {
                    knockback: value.field("knockback")?.finite()?,
                    battlesuit: value.field("battlesuit")?.boolean()?,
                },
            })
        })?,
        None => None,
    };
    Ok(DamageDecision {
        request: read_damage_request(&reader.field("request")?, owner)?,
        mutations: reader.field("mutations")?.list(|item| read_mutation(&item))?,
        applied_damage: reader.field("appliedDamage")?.finite()?,
        reaction: reader.field("reaction")?.choice(&["none", "pain", "death"])?,
        feedback,
    })
}

fn write_decision(decision: &DamageDecision) -> Value {
    let mut value = json!({
        "request": write_damage_request(&decision.request),
        "mutations": decision.mutations.iter().map(write_mutation).collect::<Vec<_>>(),
        "appliedDamage": decision.applied_damage,
        "reaction": decision.reaction,
    });
    if let Some(feedback) = &decision.feedback {
        value["feedback"] = match feedback {
            DamageDecisionFeedback::Q2 { power_armor, armor, blood, knockback } => json!({
                "kind": "q2", "powerArmor": power_armor, "armor": armor, "blood": blood, "knockback": knockback,
            }),
            DamageDecisionFeedback::Q3 { knockback, battlesuit } => json!({
                "kind": "q3", "knockback": knockback, "battlesuit": battlesuit,
            }),
        };
    }
    value
}

fn read_outcome(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<DamageOutcome, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["stale-target", "committed"])?.as_str() {
        "stale-target" => DamageOutcome::StaleTarget {
            request: read_damage_request(&reader.field("request")?, owner)?,
        },
        _ => DamageOutcome::Committed {
            decision: read_decision(&reader.field("decision")?, owner)?,
            survived: reader.field("survived")?.boolean()?,
        },
    })
}

fn write_outcome(outcome: &DamageOutcome) -> Value {
    match outcome {
        DamageOutcome::StaleTarget { request } => {
            json!({ "kind": "stale-target", "request": write_damage_request(request) })
        }
        DamageOutcome::Committed { decision, survived } => json!({
            "kind": "committed", "decision": write_decision(decision), "survived": survived,
        }),
    }
}

fn read_transition_decision(reader: &SaveReader<'_>) -> Result<TransitionDecision, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["stay", "round", "travel", "campaign-complete"])?.as_str() {
        "stay" => TransitionDecision::Stay {
            blocked: reader
                .field("blocked")?
                .list(|item| namespaced(&item))?,
        },
        "round" => TransitionDecision::Round {
            winner: reader.field("winner")?.nullable(|value| value.string())?,
        },
        "travel" => TransitionDecision::Travel {
            map: namespaced(&reader.field("map")?)?,
            spawn_point: reader.field("spawnPoint")?.string()?,
            complete_campaign: reader.field("completeCampaign")?.boolean()?,
        },
        _ => TransitionDecision::CampaignComplete {
            campaign: namespaced(&reader.field("campaign")?)?,
        },
    })
}

fn write_transition_decision(decision: &TransitionDecision) -> Value {
    match decision {
        TransitionDecision::Stay { blocked } => json!({ "kind": "stay", "blocked": blocked }),
        TransitionDecision::Round { winner } => json!({ "kind": "round", "winner": winner }),
        TransitionDecision::Travel { map, spawn_point, complete_campaign } => json!({
            "kind": "travel", "map": map, "spawnPoint": spawn_point, "completeCampaign": complete_campaign,
        }),
        TransitionDecision::CampaignComplete { campaign } => json!({ "kind": "campaign-complete", "campaign": campaign }),
    }
}

fn read_network_event(reader: &SaveReader<'_>) -> Result<NetworkEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&[
        "print", "center-print", "command-text", "config-string", "sound", "q1-damage",
        "q1-particle", "q2-layout", "q2-inventory", "q2-muzzle-flash", "q3-server-command", "disconnect",
    ])?.as_str() {
        "print" => NetworkEvent::Print {
            level: reader.field("level")?.finite()? as i32,
            text: reader.field("text")?.string()?,
        },
        "center-print" => NetworkEvent::CenterPrint { text: reader.field("text")?.string()? },
        "command-text" => NetworkEvent::CommandText { text: reader.field("text")?.string()? },
        "config-string" => NetworkEvent::ConfigString {
            index: reader.field("index")?.finite()? as i32,
            value: reader.field("value")?.string()?,
        },
        "sound" => NetworkEvent::Sound {
            entity_number: reader.field("entityNumber")?.finite()? as i32,
            channel: reader.field("channel")?.finite()? as i32,
            sound_index: reader.field("soundIndex")?.finite()? as i32,
            origin: reader.field("origin")?.nullable(|value| read_vector(&value))?,
            volume: reader.field("volume")?.finite()?,
            attenuation: reader.field("attenuation")?.finite()?,
            delay_seconds: reader.field("delaySeconds")?.finite()?,
        },
        "q1-damage" => NetworkEvent::Q1Damage {
            armor: reader.field("armor")?.finite()?,
            blood: reader.field("blood")?.finite()?,
            source: read_vector(&reader.field("source")?)?,
        },
        "q1-particle" => NetworkEvent::Q1Particle {
            origin: read_vector(&reader.field("origin")?)?,
            direction: read_vector(&reader.field("direction")?)?,
            count: reader.field("count")?.finite()? as i64,
            color: reader.field("color")?.finite()? as i64,
        },
        "q2-layout" => NetworkEvent::Q2Layout { program: reader.field("program")?.string()? },
        "q2-inventory" => NetworkEvent::Q2Inventory {
            counts: reader.field("counts")?.list(|item| item.finite())?,
        },
        "q2-muzzle-flash" => NetworkEvent::Q2MuzzleFlash {
            entity_number: reader.field("entityNumber")?.finite()? as i32,
            flash: reader.field("flash")?.finite()? as i32,
            monster: reader.field("monster")?.boolean()?,
        },
        "q3-server-command" => NetworkEvent::Q3ServerCommand {
            sequence: reader.field("sequence")?.finite()? as i64,
            text: reader.field("text")?.string()?,
        },
        _ => NetworkEvent::Disconnect { reason: reader.field("reason")?.string()? },
    })
}

fn write_network_event(event: &NetworkEvent) -> Value {
    match event {
        NetworkEvent::Print { level, text } => json!({ "kind": "print", "level": level, "text": text }),
        NetworkEvent::CenterPrint { text } => json!({ "kind": "center-print", "text": text }),
        NetworkEvent::CommandText { text } => json!({ "kind": "command-text", "text": text }),
        NetworkEvent::ConfigString { index, value } => json!({ "kind": "config-string", "index": index, "value": value }),
        NetworkEvent::Sound { entity_number, channel, sound_index, origin, volume, attenuation, delay_seconds } => json!({
            "kind": "sound", "entityNumber": entity_number, "channel": channel, "soundIndex": sound_index,
            "origin": origin.as_ref().map(wire_vector), "volume": volume, "attenuation": attenuation, "delaySeconds": delay_seconds,
        }),
        NetworkEvent::Q1Damage { armor, blood, source } => json!({ "kind": "q1-damage", "armor": armor, "blood": blood, "source": wire_vector(source) }),
        NetworkEvent::Q1Particle { origin, direction, count, color } => json!({
            "kind": "q1-particle", "origin": wire_vector(origin), "direction": wire_vector(direction), "count": count, "color": color,
        }),
        NetworkEvent::Q2Layout { program } => json!({ "kind": "q2-layout", "program": program }),
        NetworkEvent::Q2Inventory { counts } => json!({ "kind": "q2-inventory", "counts": counts }),
        NetworkEvent::Q2MuzzleFlash { entity_number, flash, monster } => json!({
            "kind": "q2-muzzle-flash", "entityNumber": entity_number, "flash": flash, "monster": monster,
        }),
        NetworkEvent::Q3ServerCommand { sequence, text } => json!({ "kind": "q3-server-command", "sequence": sequence, "text": text }),
        NetworkEvent::Disconnect { reason } => json!({ "kind": "disconnect", "reason": reason }),
    }
}

fn read_payload(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<SimulationEventPayload, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["sound", "damage", "transition", "message"])?.as_str() {
        "sound" => SimulationEventPayload::Sound {
            resource: read_resource_id(&reader.field("resource")?)?,
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            channel: reader.field("channel")?.finite()?,
            volume: reader.field("volume")?.finite()?,
            attenuation: reader.field("attenuation")?.finite()?,
        },
        "damage" => SimulationEventPayload::Damage {
            outcome: read_outcome(&reader.field("outcome")?, owner)?,
        },
        "transition" => SimulationEventPayload::Transition {
            decision: read_transition_decision(&reader.field("decision")?)?,
        },
        _ => SimulationEventPayload::Message {
            event: read_network_event(&reader.field("event")?)?,
            source_presentation_sequence: match optional_field(reader, "sourcePresentationSequence")? {
                Some(value) => value.nullable(|item| item.finite().map(|number| number as i64))?,
                None => None,
            },
        },
    })
}

fn write_payload(payload: &SimulationEventPayload) -> Value {
    match payload {
        SimulationEventPayload::Sound { resource, actor, origin, channel, volume, attenuation } => json!({
            "kind": "sound", "resource": resource, "actor": actor.as_ref().map(wire_actor),
            "origin": wire_vector(origin), "channel": channel, "volume": volume, "attenuation": attenuation,
        }),
        SimulationEventPayload::Damage { outcome } => json!({ "kind": "damage", "outcome": write_outcome(outcome) }),
        SimulationEventPayload::Transition { decision } => json!({ "kind": "transition", "decision": write_transition_decision(decision) }),
        SimulationEventPayload::Message { event, source_presentation_sequence } => {
            let mut value = json!({ "kind": "message", "event": write_network_event(event) });
            if let Some(sequence) = source_presentation_sequence {
                value["sourcePresentationSequence"] = json!(sequence);
            }
            value
        }
    }
}

/// `readUnifiedSimulationEvent`.
pub fn read_unified_simulation_event(
    reader: &SaveReader<'_>,
    owner: &IdentityOwner,
) -> Result<SimulationEvent, SaveFormatError> {
    Ok(SimulationEvent {
        sequence: reader.field("sequence")?.finite()? as i64,
        time: read_source_time(&reader.field("time")?)?,
        audience: read_audience(&reader.field("audience")?, owner)?,
        payload: read_payload(&reader.field("payload")?, owner)?,
    })
}

/// `writeUnifiedSimulationEvent`.
pub fn write_unified_simulation_event(event: &SimulationEvent) -> Value {
    json!({
        "sequence": event.sequence,
        "time": write_source_time(&event.time),
        "audience": write_audience(&event.audience),
        "payload": write_payload(&event.payload),
    })
}

/// `encodeUnifiedEvents`: bounded envelope.
pub fn encode_unified_events(events: &[SimulationEvent]) -> Result<Vec<u8>, SaveFormatError> {
    if events.len() > 65536 {
        return Err(error("Too many unified events"));
    }
    let bytes = serde_json::to_vec(&events.iter().map(write_unified_simulation_event).collect::<Vec<_>>())
        .map_err(|cause| error(cause.to_string()))?;
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(error("Unified events exceed byte limit"));
    }
    Ok(bytes)
}

/// `decodeUnifiedEvents`.
pub fn decode_unified_events(bytes: &[u8], owner: &IdentityOwner) -> Result<Vec<SimulationEvent>, SaveFormatError> {
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(error("Unified events exceed byte limit"));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|cause| error(format!("invalid unified events json: {cause}")))?;
    let reader = SaveReader::new(&value);
    reader
        .list(|item| read_unified_simulation_event(&item, owner))
}

fn read_vec4(reader: &SaveReader<'_>) -> Result<Vec4, SaveFormatError> {
    Ok(Vec4 {
        x: reader.field("x")?.finite()? as f32,
        y: reader.field("y")?.finite()? as f32,
        z: reader.field("z")?.finite()? as f32,
        w: reader.field("w")?.finite()? as f32,
    })
}

fn wire_vec4(value: &Vec4) -> Value {
    json!({ "x": value.x, "y": value.y, "z": value.z, "w": value.w })
}

fn read_q1_sound_channel(reader: &SaveReader<'_>) -> Result<Q1SoundChannel, SaveFormatError> {
    match reader.raw() {
        Some(Value::String(text)) => Ok(match text.as_str() {
            "auto" => Q1SoundChannel::Auto,
            "weapon" => Q1SoundChannel::Weapon,
            "voice" => Q1SoundChannel::Voice,
            "item" => Q1SoundChannel::Item,
            "body" => Q1SoundChannel::Body,
            _ => return reader.fail("unknown event variant"),
        }),
        Some(Value::Number(number)) => match number.as_f64().unwrap_or(0.0) as i64 {
            slot @ (-1 | 5 | 6 | 7) => Ok(Q1SoundChannel::Slot(slot)),
            _ => reader.fail("unknown event variant"),
        },
        _ => reader.fail("unknown event variant"),
    }
}

fn write_q1_sound_channel(channel: &Q1SoundChannel) -> Value {
    match channel {
        Q1SoundChannel::Auto => json!("auto"),
        Q1SoundChannel::Weapon => json!("weapon"),
        Q1SoundChannel::Voice => json!("voice"),
        Q1SoundChannel::Item => json!("item"),
        Q1SoundChannel::Body => json!("body"),
        Q1SoundChannel::Slot(slot) => json!(slot),
    }
}

fn read_q1_beam_style(reader: &SaveReader<'_>) -> Result<Q1BeamStyle, SaveFormatError> {
    Ok(match reader.choice(&["lightning1", "lightning2", "lightning3", "grapple"])?.as_str() {
        "lightning1" => Q1BeamStyle::Lightning1,
        "lightning2" => Q1BeamStyle::Lightning2,
        "lightning3" => Q1BeamStyle::Lightning3,
        _ => Q1BeamStyle::Grapple,
    })
}

fn write_q1_beam_style(style: &Q1BeamStyle) -> Value {
    json!(match style {
        Q1BeamStyle::Lightning1 => "lightning1",
        Q1BeamStyle::Lightning2 => "lightning2",
        Q1BeamStyle::Lightning3 => "lightning3",
        Q1BeamStyle::Grapple => "grapple",
    })
}

fn read_q1_effect(reader: &SaveReader<'_>) -> Result<Q1Effect, SaveFormatError> {
    Ok(match reader.choice(&[
        "blood", "gunshot", "spike", "superspike", "explosion", "teleport", "muzzleflash",
        "pickup", "lava-splash", "tar-explosion", "meat-spray", "wizard-spike", "knight-spike",
    ])?.as_str() {
        "blood" => Q1Effect::Blood,
        "gunshot" => Q1Effect::Gunshot,
        "spike" => Q1Effect::Spike,
        "superspike" => Q1Effect::Superspike,
        "explosion" => Q1Effect::Explosion,
        "teleport" => Q1Effect::Teleport,
        "muzzleflash" => Q1Effect::Muzzleflash,
        "pickup" => Q1Effect::Pickup,
        "lava-splash" => Q1Effect::LavaSplash,
        "tar-explosion" => Q1Effect::TarExplosion,
        "meat-spray" => Q1Effect::MeatSpray,
        "wizard-spike" => Q1Effect::WizardSpike,
        _ => Q1Effect::KnightSpike,
    })
}

fn write_q1_effect(effect: &Q1Effect) -> Value {
    json!(match effect {
        Q1Effect::Blood => "blood",
        Q1Effect::Gunshot => "gunshot",
        Q1Effect::Spike => "spike",
        Q1Effect::Superspike => "superspike",
        Q1Effect::Explosion => "explosion",
        Q1Effect::Teleport => "teleport",
        Q1Effect::Muzzleflash => "muzzleflash",
        Q1Effect::Pickup => "pickup",
        Q1Effect::LavaSplash => "lava-splash",
        Q1Effect::TarExplosion => "tar-explosion",
        Q1Effect::MeatSpray => "meat-spray",
        Q1Effect::WizardSpike => "wizard-spike",
        Q1Effect::KnightSpike => "knight-spike",
    })
}

fn read_q1_weapon(reader: &SaveReader<'_>) -> Result<Q1Weapon, SaveFormatError> {
    Ok(match reader.choice(&[
        "axe", "shotgun", "supershotgun", "nailgun", "supernailgun", "grenadelauncher",
        "rocketlauncher", "lightning", "hipnotic:laser", "hipnotic:mjolnir",
        "hipnotic:proximity", "rogue:lava-nailgun", "rogue:lava-supernailgun",
        "rogue:multi-grenade", "rogue:multi-rocket", "rogue:plasma", "rogue:grapple",
        "mg3:laser", "mg3:mjolnir", "ctf:grapple",
    ])?.as_str() {
        "axe" => Q1Weapon::Axe,
        "shotgun" => Q1Weapon::Shotgun,
        "supershotgun" => Q1Weapon::Supershotgun,
        "nailgun" => Q1Weapon::Nailgun,
        "supernailgun" => Q1Weapon::Supernailgun,
        "grenadelauncher" => Q1Weapon::Grenadelauncher,
        "rocketlauncher" => Q1Weapon::Rocketlauncher,
        "lightning" => Q1Weapon::Lightning,
        "hipnotic:laser" => Q1Weapon::HipnoticLaser,
        "hipnotic:mjolnir" => Q1Weapon::HipnoticMjolnir,
        "hipnotic:proximity" => Q1Weapon::HipnoticProximity,
        "rogue:lava-nailgun" => Q1Weapon::RogueLavaNailgun,
        "rogue:lava-supernailgun" => Q1Weapon::RogueLavaSupernailgun,
        "rogue:multi-grenade" => Q1Weapon::RogueMultiGrenade,
        "rogue:multi-rocket" => Q1Weapon::RogueMultiRocket,
        "rogue:plasma" => Q1Weapon::RoguePlasma,
        "rogue:grapple" => Q1Weapon::RogueGrapple,
        "mg3:laser" => Q1Weapon::Mg3Laser,
        "mg3:mjolnir" => Q1Weapon::Mg3Mjolnir,
        _ => Q1Weapon::CtfGrapple,
    })
}

fn write_q1_weapon(weapon: &Q1Weapon) -> Value {
    json!(match weapon {
        Q1Weapon::Axe => "axe",
        Q1Weapon::Shotgun => "shotgun",
        Q1Weapon::Supershotgun => "supershotgun",
        Q1Weapon::Nailgun => "nailgun",
        Q1Weapon::Supernailgun => "supernailgun",
        Q1Weapon::Grenadelauncher => "grenadelauncher",
        Q1Weapon::Rocketlauncher => "rocketlauncher",
        Q1Weapon::Lightning => "lightning",
        Q1Weapon::HipnoticLaser => "hipnotic:laser",
        Q1Weapon::HipnoticMjolnir => "hipnotic:mjolnir",
        Q1Weapon::HipnoticProximity => "hipnotic:proximity",
        Q1Weapon::RogueLavaNailgun => "rogue:lava-nailgun",
        Q1Weapon::RogueLavaSupernailgun => "rogue:lava-supernailgun",
        Q1Weapon::RogueMultiGrenade => "rogue:multi-grenade",
        Q1Weapon::RogueMultiRocket => "rogue:multi-rocket",
        Q1Weapon::RoguePlasma => "rogue:plasma",
        Q1Weapon::RogueGrapple => "rogue:grapple",
        Q1Weapon::Mg3Laser => "mg3:laser",
        Q1Weapon::Mg3Mjolnir => "mg3:mjolnir",
        Q1Weapon::CtfGrapple => "ctf:grapple",
    })
}

fn read_q1_powerup(reader: &SaveReader<'_>) -> Result<Q1Powerup, SaveFormatError> {
    Ok(match reader.choice(&[
        "quad", "invulnerability", "invisibility", "suit", "hipnotic:wetsuit",
        "hipnotic:empathy", "rogue:shield", "rogue:antigrav", "mg3:lavasuit",
        "q3:haste", "q3:regen", "q3:flight",
    ])?.as_str() {
        "quad" => Q1Powerup::Quad,
        "invulnerability" => Q1Powerup::Invulnerability,
        "invisibility" => Q1Powerup::Invisibility,
        "suit" => Q1Powerup::Suit,
        "hipnotic:wetsuit" => Q1Powerup::HipnoticWetsuit,
        "hipnotic:empathy" => Q1Powerup::HipnoticEmpathy,
        "rogue:shield" => Q1Powerup::RogueShield,
        "rogue:antigrav" => Q1Powerup::RogueAntigrav,
        "mg3:lavasuit" => Q1Powerup::Mg3Lavasuit,
        "q3:haste" => Q1Powerup::Q3Haste,
        "q3:regen" => Q1Powerup::Q3Regen,
        _ => Q1Powerup::Q3Flight,
    })
}

fn write_q1_powerup(powerup: &Q1Powerup) -> Value {
    json!(match powerup {
        Q1Powerup::Quad => "quad",
        Q1Powerup::Invulnerability => "invulnerability",
        Q1Powerup::Invisibility => "invisibility",
        Q1Powerup::Suit => "suit",
        Q1Powerup::HipnoticWetsuit => "hipnotic:wetsuit",
        Q1Powerup::HipnoticEmpathy => "hipnotic:empathy",
        Q1Powerup::RogueShield => "rogue:shield",
        Q1Powerup::RogueAntigrav => "rogue:antigrav",
        Q1Powerup::Mg3Lavasuit => "mg3:lavasuit",
        Q1Powerup::Q3Haste => "q3:haste",
        Q1Powerup::Q3Regen => "q3:regen",
        Q1Powerup::Q3Flight => "q3:flight",
    })
}

fn read_q1_attack(reader: &SaveReader<'_>) -> Result<Q1CharacterAttack, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "axe" => Q1CharacterAttack::Axe {
            variant: reader.field("variant")?.choice_i64(&[0, 1, 2, 3])?,
        },
        "shotgun" => Q1CharacterAttack::Shotgun,
        "rocket" => Q1CharacterAttack::Rocket,
        "nail" => Q1CharacterAttack::Nail,
        "lightning" => Q1CharacterAttack::Lightning,
        _ => return reader.fail("unknown event variant"),
    })
}

fn write_q1_attack(attack: &Q1CharacterAttack) -> Value {
    match attack {
        Q1CharacterAttack::Axe { variant } => json!({ "kind": "axe", "variant": variant }),
        Q1CharacterAttack::Shotgun => json!({ "kind": "shotgun" }),
        Q1CharacterAttack::Rocket => json!({ "kind": "rocket" }),
        Q1CharacterAttack::Nail => json!({ "kind": "nail" }),
        Q1CharacterAttack::Lightning => json!({ "kind": "lightning" }),
    }
}

fn read_q1_message_arg(reader: &SaveReader<'_>) -> Result<Q1MessageArg, SaveFormatError> {
    match reader.raw() {
        Some(Value::String(text)) => Ok(Q1MessageArg::Text(text.clone())),
        Some(Value::Number(_)) => Ok(Q1MessageArg::Number(reader.finite()?)),
        _ => reader.fail("unknown event variant"),
    }
}

fn write_q1_message_arg(arg: &Q1MessageArg) -> Value {
    match arg {
        Q1MessageArg::Text(text) => json!(text),
        Q1MessageArg::Number(value) => json!(value),
    }
}

fn read_q1_message_part(reader: &SaveReader<'_>) -> Result<Q1MessagePart, SaveFormatError> {
    Ok(Q1MessagePart {
        text: reader.field("text")?.string()?,
        args: match optional_field(reader, "args")? {
            Some(value) => Some(value.list(|item| read_q1_message_arg(&item))?),
            None => None,
        },
    })
}

fn write_q1_message_part(part: &Q1MessagePart) -> Value {
    let mut value = json!({ "text": part.text });
    if let Some(args) = &part.args {
        value["args"] = Value::Array(args.iter().map(write_q1_message_arg).collect());
    }
    value
}

/// `readEventQ1Event`.
pub fn read_q1_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q1Event, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "stop-sound" => Q1Event::StopSound {
            actor: read_actor(&reader.field("actor")?, owner)?,
            channel: reader.field("channel")?.finite()?,
        },
        "sound" => Q1Event::Sound {
            origin: match optional_field(reader, "origin")? {
                Some(value) => Some(read_vector(&value)?),
                None => None,
            },
            actor: read_actor(&reader.field("actor")?, owner)?,
            path: reader.field("path")?.string()?,
            channel: read_q1_sound_channel(&reader.field("channel")?)?,
            attenuation: reader.field("attenuation")?.finite()?,
            volume: reader.field("volume")?.finite()?,
        },
        "ambient" => Q1Event::Ambient {
            origin: read_vector(&reader.field("origin")?)?,
            path: reader.field("path")?.string()?,
            volume: reader.field("volume")?.finite()?,
            attenuation: reader.field("attenuation")?.finite()?,
        },
        "message" => Q1Event::Message {
            player: read_actor(&reader.field("player")?, owner)?,
            text: reader.field("text")?.string()?,
            center: reader.field("center")?.boolean()?,
            args: match optional_field(reader, "args")? {
                Some(value) => Some(value.list(|item| read_q1_message_arg(&item))?),
                None => None,
            },
            parts: match optional_field(reader, "parts")? {
                Some(value) => Some(value.list(|item| read_q1_message_part(&item))?),
                None => None,
            },
        },
        "effect" => Q1Event::Effect {
            effect: read_q1_effect(&reader.field("effect")?)?,
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            amount: reader.field("amount")?.finite()?,
            muzzle: match optional_field(reader, "muzzle")? {
                Some(value) => Some((read_vector(&value.field("origin")?)?, read_vector(&value.field("angles")?)?)),
                None => None,
            },
        },
        "colored-explosion" => Q1Event::ColoredExplosion {
            origin: read_vector(&reader.field("origin")?)?,
            color_start: reader.field("colorStart")?.finite()?,
            color_length: reader.field("colorLength")?.finite()?,
        },
        "static-model" => Q1Event::StaticModel {
            path: reader.field("path")?.string()?,
            frame: reader.field("frame")?.finite()?,
            color_map: reader.field("colorMap")?.finite()?,
            skin: reader.field("skin")?.finite()?,
            origin: read_vector(&reader.field("origin")?)?,
            angles: read_vector(&reader.field("angles")?)?,
        },
        "particles" => Q1Event::Particles {
            origin: read_vector(&reader.field("origin")?)?,
            direction: read_vector(&reader.field("direction")?)?,
            color: reader.field("color")?.finite()?,
            count: reader.field("count")?.finite()?,
        },
        "server-command" => Q1Event::ServerCommand { text: reader.field("text")?.string()? },
        "camera" => Q1Event::Camera {
            player: read_actor(&reader.field("player")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            angles: read_vector(&reader.field("angles")?)?,
            view_offset: match optional_field(reader, "viewOffset")? {
                Some(value) => Some(read_vector(&value)?),
                None => None,
            },
        },
        "beam" => Q1Event::Beam {
            style: read_q1_beam_style(&reader.field("style")?)?,
            actor: read_actor(&reader.field("actor")?, owner)?,
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
        },
        "lightstyle" => Q1Event::Lightstyle {
            style: reader.field("style")?.finite()?,
            pattern: reader.field("pattern")?.string()?,
        },
        "monster-total" => Q1Event::MonsterTotal { total: reader.field("total")?.finite()? },
        "secret" => Q1Event::Secret {
            actor: read_actor(&reader.field("actor")?, owner)?,
            total: reader.field("total")?.finite()?,
            found: reader.field("found")?.finite()?,
        },
        "monster-killed" => Q1Event::MonsterKilled {
            actor: read_actor(&reader.field("actor")?, owner)?,
            total: reader.field("total")?.finite()?,
            found: reader.field("found")?.finite()?,
        },
        "weapon" => Q1Event::Weapon {
            player: read_actor(&reader.field("player")?, owner)?,
            weapon: read_q1_weapon(&reader.field("weapon")?)?,
            view_model: reader.field("viewModel")?.string()?,
            frame: reader.field("frame")?.finite()?,
            punch: reader.field("punch")?.finite()?,
            attack: match optional_field(reader, "attack")? {
                Some(value) => Some(read_q1_attack(&value)?),
                None => None,
            },
        },
        "teleport-player" => Q1Event::TeleportPlayer {
            player: read_actor(&reader.field("player")?, owner)?,
            angles: read_vector(&reader.field("angles")?)?,
            lock_until: reader.field("lockUntil")?.finite()?,
        },
        "powerup" => Q1Event::Powerup {
            player: read_actor(&reader.field("player")?, owner)?,
            powerup: read_q1_powerup(&reader.field("powerup")?)?,
            expires: reader.field("expires")?.finite()?,
        },
        "intermission" => Q1Event::Intermission {
            origin: read_vector(&reader.field("origin")?)?,
            angles: read_vector(&reader.field("angles")?)?,
            map: reader.field("map")?.string()?,
            exit_after: reader.field("exitAfter")?.finite()?,
            track: reader.field("track")?.finite()?,
        },
        "finale" => Q1Event::Finale {
            text: reader.field("text")?.string()?,
            stage: reader.field("stage")?.choice_i64(&[1, 2, 3, 4, 5, 6])?,
        },
        "achievement" => Q1Event::Achievement {
            player: read_optional_actor(&reader.field("player")?, owner)?,
            id: reader.field("id")?.string()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ1Event`.
pub fn write_q1_event(event: &Q1Event) -> Value {
    match event {
        Q1Event::StopSound { actor, channel } => json!({ "kind": "stop-sound", "actor": wire_actor(actor), "channel": channel }),
        Q1Event::Sound { origin, actor, path, channel, attenuation, volume } => {
            let mut value = json!({ "kind": "sound", "actor": wire_actor(actor), "path": path, "channel": write_q1_sound_channel(channel), "attenuation": attenuation, "volume": volume });
            if let Some(origin) = origin {
                value["origin"] = wire_vector(origin);
            }
            value
        }
        Q1Event::Ambient { origin, path, volume, attenuation } => json!({
            "kind": "ambient", "origin": wire_vector(origin), "path": path, "volume": volume, "attenuation": attenuation,
        }),
        Q1Event::Message { player, text, center, args, parts } => {
            let mut value = json!({ "kind": "message", "player": wire_actor(player), "text": text, "center": center });
            if let Some(args) = args {
                value["args"] = Value::Array(args.iter().map(write_q1_message_arg).collect());
            }
            if let Some(parts) = parts {
                value["parts"] = Value::Array(parts.iter().map(write_q1_message_part).collect());
            }
            value
        }
        Q1Event::Effect { effect, actor, origin, amount, muzzle } => {
            let mut value = json!({
                "kind": "effect", "effect": write_q1_effect(effect),
                "actor": actor.as_ref().map(wire_actor), "origin": wire_vector(origin), "amount": amount,
            });
            if let Some((origin, angles)) = muzzle {
                value["muzzle"] = json!({ "origin": wire_vector(origin), "angles": wire_vector(angles) });
            }
            value
        }
        Q1Event::ColoredExplosion { origin, color_start, color_length } => json!({
            "kind": "colored-explosion", "origin": wire_vector(origin), "colorStart": color_start, "colorLength": color_length,
        }),
        Q1Event::StaticModel { path, frame, color_map, skin, origin, angles } => json!({
            "kind": "static-model", "path": path, "frame": frame, "colorMap": color_map, "skin": skin,
            "origin": wire_vector(origin), "angles": wire_vector(angles),
        }),
        Q1Event::Particles { origin, direction, color, count } => json!({
            "kind": "particles", "origin": wire_vector(origin), "direction": wire_vector(direction), "color": color, "count": count,
        }),
        Q1Event::ServerCommand { text } => json!({ "kind": "server-command", "text": text }),
        Q1Event::Camera { player, origin, angles, view_offset } => {
            let mut value = json!({ "kind": "camera", "player": wire_actor(player), "origin": wire_vector(origin), "angles": wire_vector(angles) });
            if let Some(view_offset) = view_offset {
                value["viewOffset"] = wire_vector(view_offset);
            }
            value
        }
        Q1Event::Beam { style, actor, start, end } => json!({
            "kind": "beam", "style": write_q1_beam_style(style), "actor": wire_actor(actor),
            "start": wire_vector(start), "end": wire_vector(end),
        }),
        Q1Event::Lightstyle { style, pattern } => json!({ "kind": "lightstyle", "style": style, "pattern": pattern }),
        Q1Event::MonsterTotal { total } => json!({ "kind": "monster-total", "total": total }),
        Q1Event::Secret { actor, total, found } => json!({ "kind": "secret", "actor": wire_actor(actor), "total": total, "found": found }),
        Q1Event::MonsterKilled { actor, total, found } => json!({ "kind": "monster-killed", "actor": wire_actor(actor), "total": total, "found": found }),
        Q1Event::Weapon { player, weapon, view_model, frame, punch, attack } => {
            let mut value = json!({
                "kind": "weapon", "player": wire_actor(player), "weapon": write_q1_weapon(weapon),
                "viewModel": view_model, "frame": frame, "punch": punch,
            });
            if let Some(attack) = attack {
                value["attack"] = write_q1_attack(attack);
            }
            value
        }
        Q1Event::TeleportPlayer { player, angles, lock_until } => json!({
            "kind": "teleport-player", "player": wire_actor(player), "angles": wire_vector(angles), "lockUntil": lock_until,
        }),
        Q1Event::Powerup { player, powerup, expires } => json!({
            "kind": "powerup", "player": wire_actor(player), "powerup": write_q1_powerup(powerup), "expires": expires,
        }),
        Q1Event::Intermission { origin, angles, map, exit_after, track } => json!({
            "kind": "intermission", "origin": wire_vector(origin), "angles": wire_vector(angles),
            "map": map, "exitAfter": exit_after, "track": track,
        }),
        Q1Event::Finale { text, stage } => json!({ "kind": "finale", "text": text, "stage": stage }),
        Q1Event::Achievement { player, id } => json!({ "kind": "achievement", "player": player.as_ref().map(wire_actor), "id": id }),
    }
}

fn read_q2_view_timer(reader: &SaveReader<'_>) -> Result<Option<Q2ViewTimer>, SaveFormatError> {
    reader.nullable(|value| {
        Ok(Q2ViewTimer {
            item: namespaced(&value.field("item")?)?,
            seconds: value.field("seconds")?.finite()?,
        })
    })
}

fn write_q2_view_timer(timer: &Q2ViewTimer) -> Value {
    json!({ "item": timer.item, "seconds": timer.seconds })
}

fn read_q2_player_view(reader: &SaveReader<'_>) -> Result<Q2PlayerView, SaveFormatError> {
    Ok(Q2PlayerView {
        angles: read_vector(&reader.field("angles")?)?,
        offset: read_vector(&reader.field("offset")?)?,
        kick_angles: read_vector(&reader.field("kickAngles")?)?,
        gun_angles: read_vector(&reader.field("gunAngles")?)?,
        gun_offset: read_vector(&reader.field("gunOffset")?)?,
        blend: read_vec4(&reader.field("blend")?)?,
        fov: reader.field("fov")?.finite()?,
        underwater: reader.field("underwater")?.boolean()?,
        flashes: reader.field("flashes")?.finite()?,
        health: reader.field("health")?.finite()?,
        armor: reader.field("armor")?.finite()?,
        ammo: reader.field("ammo")?.finite()?,
        score: reader.field("score")?.finite()?,
        selected_item: reader.field("selectedItem")?.nullable(|value| namespaced(&value))?,
        timer: read_q2_view_timer(&reader.field("timer")?)?,
        spectator: reader.field("spectator")?.boolean()?,
        layouts: reader.field("layouts")?.finite()?,
        help_icon: match optional_field(reader, "helpIcon")? {
            Some(value) => Some(value.boolean()?),
            None => None,
        },
    })
}

fn write_q2_player_view(view: &Q2PlayerView) -> Value {
    let mut value = json!({
        "angles": wire_vector(&view.angles), "offset": wire_vector(&view.offset),
        "kickAngles": wire_vector(&view.kick_angles), "gunAngles": wire_vector(&view.gun_angles),
        "gunOffset": wire_vector(&view.gun_offset), "blend": wire_vec4(&view.blend),
        "fov": view.fov, "underwater": view.underwater, "flashes": view.flashes,
        "health": view.health, "armor": view.armor, "ammo": view.ammo, "score": view.score,
        "selectedItem": view.selected_item, "timer": view.timer.as_ref().map(write_q2_view_timer),
        "spectator": view.spectator, "layouts": view.layouts,
    });
    if let Some(help_icon) = view.help_icon {
        value["helpIcon"] = json!(help_icon);
    }
    value
}

fn read_q2_score_row(reader: &SaveReader<'_>) -> Result<Q2ScoreRow, SaveFormatError> {
    Ok(Q2ScoreRow {
        slot: reader.field("slot")?.finite()? as i64,
        name: reader.field("name")?.string()?,
        score: reader.field("score")?.finite()?,
        ping: reader.field("ping")?.finite()?,
        minutes: reader.field("minutes")?.finite()?,
        spectator: reader.field("spectator")?.boolean()?,
    })
}

fn write_q2_score_row(row: &Q2ScoreRow) -> Value {
    json!({ "slot": row.slot, "name": row.name, "score": row.score, "ping": row.ping, "minutes": row.minutes, "spectator": row.spectator })
}

fn read_inventory_entry(reader: &SaveReader<'_>) -> Result<quake_contracts::gameplay::InventoryEntry, SaveFormatError> {
    Ok(quake_contracts::gameplay::InventoryEntry {
        item: namespaced(&reader.field("item")?)?,
        count: reader.field("count")?.finite()? as i32,
        capacity: reader.field("capacity")?.finite()? as i32,
        count_policy: match optional_field(reader, "countPolicy")? {
            Some(value) => {
                let policy = match value.field("kind")?.string()?.as_str() {
                    "stack" => quake_contracts::gameplay::InventoryCountPolicy::Stack,
                    "source-counter" => {
                        let arithmetic = match value.field("arithmetic")?.choice(&["binary32", "binary64", "int32"])?.as_str() {
                            "binary32" => quake_contracts::gameplay::SourceArithmetic::Binary32,
                            "binary64" => quake_contracts::gameplay::SourceArithmetic::Binary64,
                            _ => quake_contracts::gameplay::SourceArithmetic::Int32,
                        };
                        quake_contracts::gameplay::InventoryCountPolicy::SourceCounter { arithmetic }
                    }
                    _ => return value.fail("unknown event variant"),
                };
                Some(policy)
            }
            None => None,
        },
    })
}

fn write_inventory_entry(entry: &quake_contracts::gameplay::InventoryEntry) -> Value {
    let mut value = json!({ "item": entry.item, "count": entry.count, "capacity": entry.capacity });
    if let Some(policy) = &entry.count_policy {
        value["countPolicy"] = match policy {
            quake_contracts::gameplay::InventoryCountPolicy::Stack => json!({ "kind": "stack" }),
            quake_contracts::gameplay::InventoryCountPolicy::SourceCounter { arithmetic } => json!({
                "kind": "source-counter",
                "arithmetic": match arithmetic {
                    quake_contracts::gameplay::SourceArithmetic::Binary32 => "binary32",
                    quake_contracts::gameplay::SourceArithmetic::Binary64 => "binary64",
                    quake_contracts::gameplay::SourceArithmetic::Int32 => "int32",
                },
            }),
        };
    }
    value
}

/// `readEventQ2PlayerEvent`.
pub fn read_q2_player_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2PlayerEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "print" => Q2PlayerEvent::Print {
            target: read_optional_actor(&reader.field("target")?, owner)?,
            level: reader.field("level")?.choice(&["low", "medium", "high", "chat"])?,
            text: reader.field("text")?.string()?,
        },
        "userinfo" => Q2PlayerEvent::Userinfo {
            actor: read_actor(&reader.field("actor")?, owner)?,
            slot: reader.field("slot")?.finite()? as i64,
            name: reader.field("name")?.string()?,
            skin: reader.field("skin")?.string()?,
        },
        "stufftext" => Q2PlayerEvent::Stufftext {
            actor: read_actor(&reader.field("actor")?, owner)?,
            text: reader.field("text")?.string()?,
        },
        "view" => Q2PlayerEvent::View {
            actor: read_actor(&reader.field("actor")?, owner)?,
            view: read_q2_player_view(&reader.field("view")?)?,
        },
        "scoreboard" => Q2PlayerEvent::Scoreboard {
            actor: read_actor(&reader.field("actor")?, owner)?,
            rows: reader.field("rows")?.list(|item| read_q2_score_row(&item))?,
            killer: read_optional_actor(&reader.field("killer")?, owner)?,
            reliable: reader.field("reliable")?.boolean()?,
        },
        "inventory" => Q2PlayerEvent::Inventory {
            actor: read_actor(&reader.field("actor")?, owner)?,
            entries: reader.field("entries")?.list(|item| read_inventory_entry(&item))?,
            visible: match optional_field(reader, "visible")? {
                Some(value) => Some(value.boolean()?),
                None => None,
            },
            selected: match optional_field(reader, "selected")? {
                Some(value) => value.nullable(|item| namespaced(&item))?,
                None => None,
            },
            labels: match optional_field(reader, "labels")? {
                Some(value) => value.list(|item| {
                    Ok((namespaced(&item.field("item")?)?, item.field("name")?.string()?))
                })?,
                None => Vec::new(),
            },
        },
        "help" => Q2PlayerEvent::Help {
            actor: read_actor(&reader.field("actor")?, owner)?,
            visible: reader.field("visible")?.boolean()?,
        },
        "load-menu" => Q2PlayerEvent::LoadMenu { actor: read_actor(&reader.field("actor")?, owner)? },
        "trail" => Q2PlayerEvent::Trail {
            actor: read_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            time: reader.field("time")?.finite()?,
        },
        "chase" => Q2PlayerEvent::Chase {
            actor: read_actor(&reader.field("actor")?, owner)?,
            target: read_optional_actor(&reader.field("target")?, owner)?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2PlayerEvent`.
pub fn write_q2_player_event(event: &Q2PlayerEvent) -> Value {
    match event {
        Q2PlayerEvent::Print { target, level, text } => json!({
            "kind": "print", "target": target.as_ref().map(wire_actor), "level": level, "text": text,
        }),
        Q2PlayerEvent::Userinfo { actor, slot, name, skin } => json!({
            "kind": "userinfo", "actor": wire_actor(actor), "slot": slot, "name": name, "skin": skin,
        }),
        Q2PlayerEvent::Stufftext { actor, text } => json!({ "kind": "stufftext", "actor": wire_actor(actor), "text": text }),
        Q2PlayerEvent::View { actor, view } => json!({ "kind": "view", "actor": wire_actor(actor), "view": write_q2_player_view(view) }),
        Q2PlayerEvent::Scoreboard { actor, rows, killer, reliable } => json!({
            "kind": "scoreboard", "actor": wire_actor(actor),
            "rows": rows.iter().map(write_q2_score_row).collect::<Vec<_>>(),
            "killer": killer.as_ref().map(wire_actor), "reliable": reliable,
        }),
        Q2PlayerEvent::Inventory { actor, entries, visible, selected, labels } => {
            let mut value = json!({
                "kind": "inventory", "actor": wire_actor(actor),
                "entries": entries.iter().map(write_inventory_entry).collect::<Vec<_>>(),
            });
            if let Some(visible) = visible {
                value["visible"] = json!(visible);
            }
            if let Some(selected) = selected {
                value["selected"] = json!(selected);
            }
            value["labels"] = Value::Array(labels.iter().map(|(item, name)| json!({ "item": item, "name": name })).collect());
            value
        }
        Q2PlayerEvent::Help { actor, visible } => json!({ "kind": "help", "actor": wire_actor(actor), "visible": visible }),
        Q2PlayerEvent::LoadMenu { actor } => json!({ "kind": "load-menu", "actor": wire_actor(actor) }),
        Q2PlayerEvent::Trail { actor, origin, time } => json!({
            "kind": "trail", "actor": wire_actor(actor), "origin": wire_vector(origin), "time": time,
        }),
        Q2PlayerEvent::Chase { actor, target } => json!({
            "kind": "chase", "actor": wire_actor(actor), "target": target.as_ref().map(wire_actor),
        }),
    }
}

/// `readEventQ3CharacterPresentationEvent`.
pub fn read_q3_character_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q3CharacterEvent, SaveFormatError> {
    Ok(Q3CharacterEvent {
        sequence: reader.field("sequence")?.finite()? as i64,
        time_milliseconds: reader.field("timeMilliseconds")?.finite()?,
        event: reader.field("event")?.finite()? as i64,
        parameter: reader.field("parameter")?.finite()? as i64,
        actor: read_actor(&reader.field("actor")?, owner)?,
    })
}

/// `writeEventQ3CharacterPresentationEvent`.
pub fn write_q3_character_event(event: &Q3CharacterEvent) -> Value {
    json!({
        "sequence": event.sequence, "timeMilliseconds": event.time_milliseconds,
        "event": event.event, "parameter": event.parameter, "actor": wire_actor(&event.actor),
    })
}

fn read_content_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    let parts: Vec<&str> = value.split(':').collect();
    let valid = parts.len() == 4
        && matches!(parts[0], "q1" | "q2" | "q3")
        && parts.iter().all(|part| !part.is_empty());
    if !valid {
        return reader.fail("invalid content identity");
    }
    Ok(value)
}

fn read_presentation_owner(reader: &SaveReader<'_>) -> Result<quake_contracts::presentation::PresentationOwner, SaveFormatError> {
    Ok(quake_contracts::presentation::PresentationOwner {
        provider: namespaced(&reader.field("provider")?)?,
        generation: reader.field("generation")?.integer(1)?,
    })
}

fn write_presentation_owner(owner: &quake_contracts::presentation::PresentationOwner) -> Value {
    json!({ "provider": owner.provider, "generation": owner.generation })
}

fn read_q1_fog(reader: &SaveReader<'_>) -> Result<quake_contracts::session::Q1Fog, SaveFormatError> {
    Ok(quake_contracts::session::Q1Fog {
        density: reader.field("density")?.finite()?,
        color: read_vector(&reader.field("color")?)?,
    })
}

fn write_q1_fog(fog: &quake_contracts::session::Q1Fog) -> Value {
    json!({ "density": fog.density, "color": wire_vector(&fog.color) })
}

fn read_q1_fog_transition(reader: &SaveReader<'_>) -> Result<quake_contracts::session::Q1FogTransition, SaveFormatError> {
    Ok(quake_contracts::session::Q1FogTransition {
        previous: read_q1_fog(&reader.field("previous")?)?,
        target: read_q1_fog(&reader.field("target")?)?,
        start: reader.field("start")?.finite()?,
        duration: reader.field("duration")?.finite()?,
    })
}

fn write_q1_fog_transition(transition: &quake_contracts::session::Q1FogTransition) -> Value {
    json!({
        "previous": write_q1_fog(&transition.previous),
        "target": write_q1_fog(&transition.target),
        "start": transition.start, "duration": transition.duration,
    })
}

fn source_client_integer(reader: &SaveReader<'_>, minimum: i64, maximum: i64) -> Result<i64, SaveFormatError> {
    let value = reader.integer(minimum)?;
    if value > maximum {
        return reader.fail("source client value out of range");
    }
    Ok(value)
}

fn read_q1_client_metadata(reader: &SaveReader<'_>) -> Result<quake_contracts::session::Q1ClientMetadataEvent, SaveFormatError> {
    use quake_contracts::session::{Q1ClientMetadataEvent, Q1ClientMetadataEventKind, Q1ClientMetadataValue};
    let kind = reader.field("kind")?.choice(&["name", "social", "player-info", "colors", "frags", "ping"])?;
    let slot = source_client_integer(&reader.field("slot")?, 0, 255)?;
    let text = matches!(kind.as_str(), "name" | "social" | "player-info");
    let value = if text {
        Q1ClientMetadataValue::Text(reader.field("value")?.string()?)
    } else {
        Q1ClientMetadataValue::Integer(source_client_integer(&reader.field("value")?, -32768, 32767)?)
    };
    let kind = match kind.as_str() {
        "name" => Q1ClientMetadataEventKind::Name,
        "social" => Q1ClientMetadataEventKind::Social,
        "player-info" => Q1ClientMetadataEventKind::PlayerInfo,
        "colors" => Q1ClientMetadataEventKind::Colors,
        "frags" => Q1ClientMetadataEventKind::Frags,
        _ => Q1ClientMetadataEventKind::Ping,
    };
    Ok(Q1ClientMetadataEvent { kind, slot, value })
}

fn write_q1_client_metadata(event: &quake_contracts::session::Q1ClientMetadataEvent) -> Value {
    use quake_contracts::session::{Q1ClientMetadataEventKind, Q1ClientMetadataValue};
    let kind = match event.kind {
        Q1ClientMetadataEventKind::Name => "name",
        Q1ClientMetadataEventKind::Social => "social",
        Q1ClientMetadataEventKind::PlayerInfo => "player-info",
        Q1ClientMetadataEventKind::Colors => "colors",
        Q1ClientMetadataEventKind::Frags => "frags",
        Q1ClientMetadataEventKind::Ping => "ping",
    };
    let value = match &event.value {
        Q1ClientMetadataValue::Text(text) => json!(text),
        Q1ClientMetadataValue::Integer(number) => json!(number),
    };
    json!({ "kind": kind, "slot": event.slot, "value": value })
}

fn read_music_event(reader: &SaveReader<'_>) -> Result<MusicEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.choice(&["cd-track", "pause"])?.as_str() {
        "cd-track" => MusicEvent::CdTrack { track: reader.field("track")?.finite()? },
        _ => MusicEvent::Pause { paused: reader.field("paused")?.boolean()? },
    })
}

fn write_music_event(event: &MusicEvent) -> Value {
    match event {
        MusicEvent::CdTrack { track } => json!({ "kind": "cd-track", "track": track }),
        MusicEvent::Pause { paused } => json!({ "kind": "pause", "paused": paused }),
    }
}

fn read_q1_intermission(reader: &SaveReader<'_>) -> Result<Q1IntermissionResult, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "waiting" => Q1IntermissionResult::Waiting,
        "travel" => Q1IntermissionResult::Travel { map: reader.field("map")?.string()? },
        "finale" => Q1IntermissionResult::Finale {
            text: reader.field("text")?.string()?,
            track: reader.field("track")?.finite()?,
        },
        "sell-screen" => Q1IntermissionResult::SellScreen,
        _ => return reader.fail("unknown event variant"),
    })
}

fn write_q1_intermission(result: &Q1IntermissionResult) -> Value {
    match result {
        Q1IntermissionResult::Waiting => json!({ "kind": "waiting" }),
        Q1IntermissionResult::Travel { map } => json!({ "kind": "travel", "map": map }),
        Q1IntermissionResult::Finale { text, track } => json!({ "kind": "finale", "text": text, "track": track }),
        Q1IntermissionResult::SellScreen => json!({ "kind": "sell-screen" }),
    }
}

fn read_trajectory(reader: &SaveReader<'_>) -> Result<Q3Trajectory, SaveFormatError> {
    Ok(Q3Trajectory {
        trajectory_type: reader.field("type")?.finite()?,
        time: reader.field("time")?.finite()?,
        duration: reader.field("duration")?.finite()?,
        base: read_vector(&reader.field("base")?)?,
        delta: read_vector(&reader.field("delta")?)?,
    })
}

fn write_trajectory(trajectory: &Q3Trajectory) -> Value {
    json!({
        "type": trajectory.trajectory_type, "time": trajectory.time,
        "duration": trajectory.duration, "base": wire_vector(&trajectory.base),
        "delta": wire_vector(&trajectory.delta),
    })
}

fn read_q3_entity_state(reader: &SaveReader<'_>) -> Result<Q3SourceEntityState, SaveFormatError> {
    Ok(Q3SourceEntityState {
        number: reader.field("number")?.finite()?,
        e_type: reader.field("eType")?.finite()?,
        e_flags: reader.field("eFlags")?.finite()?,
        pos: read_trajectory(&reader.field("pos")?)?,
        apos: read_trajectory(&reader.field("apos")?)?,
        time: reader.field("time")?.finite()?,
        time2: reader.field("time2")?.finite()?,
        origin: read_vector(&reader.field("origin")?)?,
        origin2: read_vector(&reader.field("origin2")?)?,
        angles: read_vector(&reader.field("angles")?)?,
        angles2: read_vector(&reader.field("angles2")?)?,
        other_entity_num: reader.field("otherEntityNum")?.finite()?,
        other_entity_num2: reader.field("otherEntityNum2")?.finite()?,
        ground_entity_num: reader.field("groundEntityNum")?.finite()?,
        constant_light: reader.field("constantLight")?.finite()?,
        loop_sound: reader.field("loopSound")?.finite()?,
        modelindex: reader.field("modelindex")?.finite()?,
        modelindex2: reader.field("modelindex2")?.finite()?,
        client_num: reader.field("clientNum")?.finite()?,
        frame: reader.field("frame")?.finite()?,
        solid: reader.field("solid")?.finite()?,
        event: reader.field("event")?.finite()?,
        event_parm: reader.field("eventParm")?.finite()?,
        powerups: reader.field("powerups")?.finite()?,
        weapon: reader.field("weapon")?.finite()?,
        legs_anim: reader.field("legsAnim")?.finite()?,
        torso_anim: reader.field("torsoAnim")?.finite()?,
        generic1: reader.field("generic1")?.finite()?,
    })
}

fn write_q3_entity_state(state: &Q3SourceEntityState) -> Value {
    json!({
        "number": state.number, "eType": state.e_type, "eFlags": state.e_flags,
        "pos": write_trajectory(&state.pos), "apos": write_trajectory(&state.apos),
        "time": state.time, "time2": state.time2,
        "origin": wire_vector(&state.origin), "origin2": wire_vector(&state.origin2),
        "angles": wire_vector(&state.angles), "angles2": wire_vector(&state.angles2),
        "otherEntityNum": state.other_entity_num, "otherEntityNum2": state.other_entity_num2,
        "groundEntityNum": state.ground_entity_num, "constantLight": state.constant_light,
        "loopSound": state.loop_sound, "modelindex": state.modelindex,
        "modelindex2": state.modelindex2, "clientNum": state.client_num,
        "frame": state.frame, "solid": state.solid, "event": state.event,
        "eventParm": state.event_parm, "powerups": state.powerups, "weapon": state.weapon,
        "legsAnim": state.legs_anim, "torsoAnim": state.torso_anim, "generic1": state.generic1,
    })
}

const Q3_PLAYER_STATE_BYTES: usize = 468;

fn read_q3_player_byte(raw: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap())
}

fn read_q3_player_vector(raw: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(raw[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(raw[offset + 8..offset + 12].try_into().unwrap()),
    }
}

fn read_q3_player_slots(raw: &[u8], offset: usize) -> Vec<i32> {
    (0..16).map(|index| read_q3_player_byte(raw, offset + index * 4)).collect()
}

/// `readSourcePlayerState`: 468-byte modern `playerState_t` record.
pub fn read_q3_player_state_bytes(reader: &SaveReader<'_>) -> Result<quake_contracts::protocol::Q3PlayerState, SaveFormatError> {
    let raw = reader.list(|item| source_client_integer(&item, 0, 255).map(|value| value as u8))?;
    if raw.len() != Q3_PLAYER_STATE_BYTES {
        return reader.fail("invalid source player state record length");
    }
    let state = quake_contracts::protocol::Q3PlayerState {
        command_time_milliseconds: read_q3_player_byte(&raw, 0),
        movement_type: read_q3_player_byte(&raw, 4),
        bob_cycle: read_q3_player_byte(&raw, 8),
        movement_flags: read_q3_player_byte(&raw, 12),
        movement_time_milliseconds: read_q3_player_byte(&raw, 16),
        origin: read_q3_player_vector(&raw, 20),
        velocity: read_q3_player_vector(&raw, 32),
        weapon_time_milliseconds: read_q3_player_byte(&raw, 44),
        gravity: f32::from_bits(read_q3_player_byte(&raw, 48) as u32),
        speed: read_q3_player_byte(&raw, 52),
        delta_angle_words: [read_q3_player_byte(&raw, 56), read_q3_player_byte(&raw, 60), read_q3_player_byte(&raw, 64)],
        ground_entity_number: read_q3_player_byte(&raw, 68),
        legs_timer_milliseconds: read_q3_player_byte(&raw, 72),
        legs_animation: read_q3_player_byte(&raw, 76),
        torso_timer_milliseconds: read_q3_player_byte(&raw, 80),
        torso_animation: read_q3_player_byte(&raw, 84),
        movement_direction: read_q3_player_byte(&raw, 88),
        grapple_point: read_q3_player_vector(&raw, 92),
        flags: read_q3_player_byte(&raw, 104),
        event_sequence: read_q3_player_byte(&raw, 108),
        events: [read_q3_player_byte(&raw, 112), read_q3_player_byte(&raw, 116)],
        event_parameters: [read_q3_player_byte(&raw, 120), read_q3_player_byte(&raw, 124)],
        external_event: read_q3_player_byte(&raw, 128),
        external_event_parameter: read_q3_player_byte(&raw, 132),
        external_event_time_milliseconds: read_q3_player_byte(&raw, 136),
        client_number: read_q3_player_byte(&raw, 140),
        weapon: read_q3_player_byte(&raw, 144),
        weapon_state: read_q3_player_byte(&raw, 148),
        view_angles: read_q3_player_vector(&raw, 152),
        view_height: f32::from_bits(read_q3_player_byte(&raw, 164) as u32),
        damage_event: read_q3_player_byte(&raw, 168),
        damage_yaw: f32::from_bits(read_q3_player_byte(&raw, 172) as u32),
        damage_pitch: f32::from_bits(read_q3_player_byte(&raw, 176) as u32),
        damage_count: read_q3_player_byte(&raw, 180),
        stats: read_q3_player_slots(&raw, 184),
        persistent: read_q3_player_slots(&raw, 248),
        powerups: read_q3_player_slots(&raw, 312),
        ammo: read_q3_player_slots(&raw, 376),
        generic1: read_q3_player_byte(&raw, 440),
        loop_sound: read_q3_player_byte(&raw, 444),
        jump_pad_entity: read_q3_player_byte(&raw, 448),
        ping_milliseconds: read_q3_player_byte(&raw, 452),
        movement_frame_count: read_q3_player_byte(&raw, 456),
        jump_pad_frame: read_q3_player_byte(&raw, 460),
        entity_event_sequence: read_q3_player_byte(&raw, 464),
    };
    let components: Vec<f64> = [
        state.origin.x as f64, state.origin.y as f64, state.origin.z as f64,
        state.velocity.x as f64, state.velocity.y as f64, state.velocity.z as f64,
        state.grapple_point.x as f64, state.grapple_point.y as f64, state.grapple_point.z as f64,
        state.view_angles.x as f64, state.view_angles.y as f64, state.view_angles.z as f64,
    ].to_vec();
    quake_persistence::save_value::finite_vectors(reader, &components)?;
    Ok(state)
}

fn write_q3_player_byte(raw: &mut [u8], offset: usize, value: i32) {
    raw[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_q3_player_vector(raw: &mut [u8], offset: usize, value: Vec3) {
    raw[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    raw[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    raw[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

fn write_q3_player_slots(raw: &mut [u8], offset: usize, slots: &[i32]) {
    for (index, value) in slots.iter().enumerate().take(16) {
        write_q3_player_byte(raw, offset + 4 * index, *value);
    }
}

/// `writeSourcePlayerState`.
pub fn write_q3_player_state_bytes(state: &quake_contracts::protocol::Q3PlayerState) -> Vec<u8> {
    let mut raw = vec![0u8; Q3_PLAYER_STATE_BYTES];
    write_q3_player_byte(&mut raw, 0, state.command_time_milliseconds);
    write_q3_player_byte(&mut raw, 4, state.movement_type);
    write_q3_player_byte(&mut raw, 8, state.bob_cycle);
    write_q3_player_byte(&mut raw, 12, state.movement_flags);
    write_q3_player_byte(&mut raw, 16, state.movement_time_milliseconds);
    write_q3_player_vector(&mut raw, 20, state.origin);
    write_q3_player_vector(&mut raw, 32, state.velocity);
    write_q3_player_byte(&mut raw, 44, state.weapon_time_milliseconds);
    write_q3_player_byte(&mut raw, 48, state.gravity.to_bits() as i32);
    write_q3_player_byte(&mut raw, 52, state.speed);
    write_q3_player_byte(&mut raw, 56, state.delta_angle_words[0]);
    write_q3_player_byte(&mut raw, 60, state.delta_angle_words[1]);
    write_q3_player_byte(&mut raw, 64, state.delta_angle_words[2]);
    write_q3_player_byte(&mut raw, 68, state.ground_entity_number);
    write_q3_player_byte(&mut raw, 72, state.legs_timer_milliseconds);
    write_q3_player_byte(&mut raw, 76, state.legs_animation);
    write_q3_player_byte(&mut raw, 80, state.torso_timer_milliseconds);
    write_q3_player_byte(&mut raw, 84, state.torso_animation);
    write_q3_player_byte(&mut raw, 88, state.movement_direction);
    write_q3_player_vector(&mut raw, 92, state.grapple_point);
    write_q3_player_byte(&mut raw, 104, state.flags);
    write_q3_player_byte(&mut raw, 108, state.event_sequence);
    write_q3_player_byte(&mut raw, 112, state.events[0]);
    write_q3_player_byte(&mut raw, 116, state.events[1]);
    write_q3_player_byte(&mut raw, 120, state.event_parameters[0]);
    write_q3_player_byte(&mut raw, 124, state.event_parameters[1]);
    write_q3_player_byte(&mut raw, 128, state.external_event);
    write_q3_player_byte(&mut raw, 132, state.external_event_parameter);
    write_q3_player_byte(&mut raw, 136, state.external_event_time_milliseconds);
    write_q3_player_byte(&mut raw, 140, state.client_number);
    write_q3_player_byte(&mut raw, 144, state.weapon);
    write_q3_player_byte(&mut raw, 148, state.weapon_state);
    write_q3_player_vector(&mut raw, 152, state.view_angles);
    write_q3_player_byte(&mut raw, 164, state.view_height.to_bits() as i32);
    write_q3_player_byte(&mut raw, 168, state.damage_event);
    write_q3_player_byte(&mut raw, 172, state.damage_yaw.to_bits() as i32);
    write_q3_player_byte(&mut raw, 176, state.damage_pitch.to_bits() as i32);
    write_q3_player_byte(&mut raw, 180, state.damage_count);
    write_q3_player_slots(&mut raw, 184, &state.stats);
    write_q3_player_slots(&mut raw, 248, &state.persistent);
    write_q3_player_slots(&mut raw, 312, &state.powerups);
    write_q3_player_slots(&mut raw, 376, &state.ammo);
    write_q3_player_byte(&mut raw, 440, state.generic1);
    write_q3_player_byte(&mut raw, 444, state.loop_sound);
    write_q3_player_byte(&mut raw, 448, state.jump_pad_entity);
    write_q3_player_byte(&mut raw, 452, state.ping_milliseconds);
    write_q3_player_byte(&mut raw, 456, state.movement_frame_count);
    write_q3_player_byte(&mut raw, 460, state.jump_pad_frame);
    write_q3_player_byte(&mut raw, 464, state.entity_event_sequence);
    raw
}

/// `readEventQ3SourceEvent`.
pub fn read_q3_source_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q3SourceEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "print" => Q3SourceEvent::Print { text: reader.field("text")?.string()? },
        "log" => Q3SourceEvent::Log { text: reader.field("text")?.string()? },
        "server-command" => Q3SourceEvent::ServerCommand {
            client: reader.field("client")?.finite()?,
            text: reader.field("text")?.string()?,
        },
        "console-command" => Q3SourceEvent::ConsoleCommand {
            execution: reader.field("execution")?.choice(&["append", "now"])?,
            text: reader.field("text")?.string()?,
        },
        "drop-client" => Q3SourceEvent::DropClient {
            client: reader.field("client")?.finite()?,
            reason: reader.field("reason")?.string()?,
        },
        "configstring" => Q3SourceEvent::Configstring {
            index: reader.field("index")?.finite()?,
            value: reader.field("value")?.string()?,
        },
        "sound" => Q3SourceEvent::Sound {
            actor: read_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            velocity: read_vector(&reader.field("velocity")?)?,
            path: reader.field("path")?.string()?,
            channel: reader.field("channel")?.integer(0)?,
            volume: reader.field("volume")?.finite()?,
            loop_: reader.field("loop")?.boolean()?,
        },
        "player-event" => {
            let source = reader.field("source")?;
            let sequence = reader.field("sequence")?;
            let module = quake_persistence::execution::read_module(&source.field("module")?)?;
            Q3SourceEvent::PlayerEvent {
                actor: read_actor(&reader.field("actor")?, owner)?,
                module: ModuleRecord {
                    id: module.id.clone(),
                    artifact_path: module.artifact_path.clone(),
                    digest: module.digest.clone(),
                    revision: module.revision.clone(),
                },
                abi_profile: match source.field("abiProfile")?.choice(&["q3-modern", "q3-1.16n-base"])?.as_str() {
                    "q3-modern" => Q3AbiProfile::Modern,
                    _ => Q3AbiProfile::LegacyBase,
                },
                player_state: read_q3_player_state_bytes(&reader.field("playerState")?)?,
                event: source_client_integer(&reader.field("event")?, -0x8000_0000, 0x7fff_ffff)?,
                parameter: source_client_integer(&reader.field("parameter")?, -0x8000_0000, 0x7fff_ffff)?,
                sequence: match sequence.field("kind")?.choice(&["external", "predictable"])?.as_str() {
                    "external" => Q3Sequence::External {
                        time: source_client_integer(&sequence.field("time")?, -0x8000_0000, 0x7fff_ffff)?,
                    },
                    _ => Q3Sequence::Predictable {
                        sequence: source_client_integer(&sequence.field("sequence")?, -0x8000_0000, 0x7fff_ffff)?,
                    },
                },
                origin: read_vector(&reader.field("origin")?)?,
                time: reader.field("time")?.finite()?,
            }
        }
        "entity-event" => Q3SourceEvent::EntityEvent {
            actor: read_actor(&reader.field("actor")?, owner)?,
            state: read_q3_entity_state(&reader.field("state")?)?,
            origin: read_vector(&reader.field("origin")?)?,
            time: reader.field("time")?.finite()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ3SourceEvent`.
pub fn write_q3_source_event(event: &Q3SourceEvent) -> Value {
    match event {
        Q3SourceEvent::Print { text } => json!({ "kind": "print", "text": text }),
        Q3SourceEvent::Log { text } => json!({ "kind": "log", "text": text }),
        Q3SourceEvent::ServerCommand { client, text } => json!({ "kind": "server-command", "client": client, "text": text }),
        Q3SourceEvent::ConsoleCommand { execution, text } => json!({ "kind": "console-command", "execution": execution, "text": text }),
        Q3SourceEvent::DropClient { client, reason } => json!({ "kind": "drop-client", "client": client, "reason": reason }),
        Q3SourceEvent::Configstring { index, value } => json!({ "kind": "configstring", "index": index, "value": value }),
        Q3SourceEvent::Sound { actor, origin, velocity, path, channel, volume, loop_ } => json!({
            "kind": "sound", "actor": wire_actor(actor), "origin": wire_vector(origin),
            "velocity": wire_vector(velocity), "path": path, "channel": channel,
            "volume": volume, "loop": loop_,
        }),
        Q3SourceEvent::PlayerEvent { actor, module, abi_profile, player_state, event, parameter, sequence, origin, time } => json!({
            "kind": "player-event", "actor": wire_actor(actor),
            "source": {
                "module": {
                    "id": module.id, "artifactPath": module.artifact_path,
                    "digest": module.digest, "revision": module.revision,
                },
                "abiProfile": match abi_profile { Q3AbiProfile::Modern => "q3-modern", Q3AbiProfile::LegacyBase => "q3-1.16n-base" },
            },
            "playerState": write_q3_player_state_bytes(player_state),
            "event": event, "parameter": parameter,
            "sequence": match sequence {
                Q3Sequence::External { time } => json!({ "kind": "external", "time": time }),
                Q3Sequence::Predictable { sequence } => json!({ "kind": "predictable", "sequence": sequence }),
            },
            "origin": wire_vector(origin), "time": time,
        }),
        Q3SourceEvent::EntityEvent { actor, state, origin, time } => json!({
            "kind": "entity-event", "actor": wire_actor(actor),
            "state": write_q3_entity_state(state), "origin": wire_vector(origin), "time": time,
        }),
    }
}

/// `readEventQ2PresentationEvent`.
pub fn read_q2_presentation_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2PresentationEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "model" => Q2PresentationEvent::Model {
            actor: read_actor(&reader.field("actor")?, owner)?,
            path: reader.field("path")?.string()?,
            attached_models: reader.field("attachedModels")?.list(|item| item.string())?,
            frame: reader.field("frame")?.finite()?,
            old_frame: reader.field("oldFrame")?.finite()?,
            scale: reader.field("scale")?.finite()?,
            alpha: reader.field("alpha")?.finite()?,
            skin: reader.field("skin")?.finite()?,
            effects: reader.field("effects")?.finite()?,
            render_flags: reader.field("renderFlags")?.finite()?,
        },
        "visibility" => Q2PresentationEvent::Visibility {
            actor: read_actor(&reader.field("actor")?, owner)?,
            visible: reader.field("visible")?.boolean()?,
        },
        "sound" => Q2PresentationEvent::Sound {
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            path: reader.field("path")?.string()?,
            channel: reader.field("channel")?.finite()?,
            volume: reader.field("volume")?.finite()?,
            attenuation: reader.field("attenuation")?.finite()?,
            reliable: reader.field("reliable")?.boolean()?,
            loop_: match reader.field("loop")?.choice(&["start", "stop", "once"])?.as_str() {
                "start" => Q2PresentationSoundLoop::Start,
                "stop" => Q2PresentationSoundLoop::Stop,
                _ => Q2PresentationSoundLoop::Once,
            },
            loop_owner: match optional_field(reader, "loopOwner")? {
                Some(value) => Some(namespaced(&value)?),
                None => None,
            },
            local: match optional_field(reader, "local")? {
                Some(value) => Some(value.boolean()?),
                None => None,
            },
        },
        "centerprint" => Q2PresentationEvent::Centerprint {
            actor: read_actor(&reader.field("actor")?, owner)?,
            text: reader.field("text")?.string()?,
            instant: match optional_field(reader, "instant")? {
                Some(value) => Some(value.boolean()?),
                None => None,
            },
            duration_seconds: match optional_field(reader, "durationSeconds")? {
                Some(value) => Some(value.finite()?),
                None => None,
            },
        },
        "print" => Q2PresentationEvent::Print {
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            level: reader.field("level")?.choice(&["low", "medium", "high", "chat"])?,
            text: reader.field("text")?.string()?,
        },
        "help" => Q2PresentationEvent::Help {
            slot: reader.field("slot")?.choice_i64(&[1, 2])?,
            text: reader.field("text")?.string()?,
        },
        "lightstyle" => {
            let style = reader.field("style")?.finite()?;
            let pattern = reader.field("pattern")?.string()?;
            Q2PresentationEvent::Lightstyle { style, pattern }
        }
        "music" => Q2PresentationEvent::Music { track: reader.field("track")?.string()? },
        "effect" => Q2PresentationEvent::Effect {
            effect: reader.field("effect")?.string()?,
            origin: read_vector(&reader.field("origin")?)?,
            direction: read_vector(&reader.field("direction")?)?,
            count: reader.field("count")?.finite()?,
            color: reader.field("color")?.finite()?,
        },
        "damage-indicator" => Q2PresentationEvent::DamageIndicator {
            actor: read_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            amount: reader.field("amount")?.finite()?,
        },
        "pickup" => Q2PresentationEvent::Pickup {
            player: read_actor(&reader.field("player")?, owner)?,
            item: namespaced(&reader.field("item")?)?,
            icon: reader.field("icon")?.string()?,
            name: reader.field("name")?.string()?,
        },
        "poi" => Q2PresentationEvent::Poi {
            origin: read_vector(&reader.field("origin")?)?,
            message: reader.field("message")?.string()?,
            fields: {
                let items = reader.field("fields")?.list(|item| {
                    let key = item.field("key")?.string()?;
                    let value = item.field("value")?.string()?;
                    Ok((key, value))
                })?;
                let mut keys = Vec::new();
                for (key, _) in &items {
                    if keys.contains(key) {
                        return reader.fail("duplicate map key");
                    }
                    keys.push(key.clone());
                }
                items
            },
        },
        "dynamic-light" => Q2PresentationEvent::DynamicLight {
            actor: read_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            color: read_vector(&reader.field("color")?)?,
            visible: reader.field("visible")?.boolean()?,
            radius: reader.field("radius")?.finite()?,
            intensity: reader.field("intensity")?.finite()?,
            resolution: reader.field("resolution")?.finite()?,
            fade_start: reader.field("fadeStart")?.finite()?,
            fade_end: reader.field("fadeEnd")?.finite()?,
            lightstyle: reader.field("lightstyle")?.finite()?,
            cone: reader.field("cone")?.nullable(|value| {
                Ok(Q2LightCone {
                    direction: read_vector(&value.field("direction")?)?,
                    cos_half_angle: value.field("cosHalfAngle")?.finite()?,
                })
            })?,
        },
        "beam" => Q2PresentationEvent::Beam {
            actor: read_actor(&reader.field("actor")?, owner)?,
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
            width: reader.field("width")?.finite()?,
            color: reader.field("color")?.finite()?,
            visible: reader.field("visible")?.boolean()?,
        },
        "monster-beam" => Q2PresentationEvent::MonsterBeam {
            effect: reader.field("effect")?.choice(&["parasite", "medic"])?,
            actor: read_actor(&reader.field("actor")?, owner)?,
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
        },
        "monster-muzzleflash" => Q2PresentationEvent::MonsterMuzzleflash {
            actor: read_actor(&reader.field("actor")?, owner)?,
            flash: reader.field("flash")?.finite()?,
            origin: read_vector(&reader.field("origin")?)?,
            direction: read_vector(&reader.field("direction")?)?,
        },
        "entity-event" => Q2PresentationEvent::EntityEvent {
            actor: read_actor(&reader.field("actor")?, owner)?,
            event: reader.field("event")?.finite()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2PresentationEvent`.
pub fn write_q2_presentation_event(event: &Q2PresentationEvent) -> Value {
    match event {
        Q2PresentationEvent::Model { actor, path, attached_models, frame, old_frame, scale, alpha, skin, effects, render_flags } => json!({
            "kind": "model", "actor": wire_actor(actor), "path": path,
            "attachedModels": attached_models, "frame": frame, "oldFrame": old_frame,
            "scale": scale, "alpha": alpha, "skin": skin, "effects": effects, "renderFlags": render_flags,
        }),
        Q2PresentationEvent::Visibility { actor, visible } => json!({ "kind": "visibility", "actor": wire_actor(actor), "visible": visible }),
        Q2PresentationEvent::Sound { actor, origin, path, channel, volume, attenuation, reliable, loop_, loop_owner, local } => {
            let mut value = json!({
                "kind": "sound", "actor": actor.as_ref().map(wire_actor), "origin": wire_vector(origin),
                "path": path, "channel": channel, "volume": volume, "attenuation": attenuation,
                "reliable": reliable,
                "loop": match loop_ { Q2PresentationSoundLoop::Start => "start", Q2PresentationSoundLoop::Stop => "stop", Q2PresentationSoundLoop::Once => "once" },
            });
            if let Some(loop_owner) = loop_owner {
                value["loopOwner"] = json!(loop_owner);
            }
            if let Some(local) = local {
                value["local"] = json!(local);
            }
            value
        }
        Q2PresentationEvent::Centerprint { actor, text, instant, duration_seconds } => {
            let mut value = json!({ "kind": "centerprint", "actor": wire_actor(actor), "text": text });
            if let Some(instant) = instant {
                value["instant"] = json!(instant);
            }
            if let Some(duration_seconds) = duration_seconds {
                value["durationSeconds"] = json!(duration_seconds);
            }
            value
        }
        Q2PresentationEvent::Print { actor, level, text } => json!({
            "kind": "print", "actor": actor.as_ref().map(wire_actor), "level": level, "text": text,
        }),
        Q2PresentationEvent::Help { slot, text } => json!({ "kind": "help", "slot": slot, "text": text }),
        Q2PresentationEvent::Lightstyle { style, pattern } => json!({ "kind": "lightstyle", "style": style, "pattern": pattern }),
        Q2PresentationEvent::Music { track } => json!({ "kind": "music", "track": track }),
        Q2PresentationEvent::Effect { effect, origin, direction, count, color } => json!({
            "kind": "effect", "effect": effect, "origin": wire_vector(origin),
            "direction": wire_vector(direction), "count": count, "color": color,
        }),
        Q2PresentationEvent::DamageIndicator { actor, origin, amount } => json!({
            "kind": "damage-indicator", "actor": wire_actor(actor), "origin": wire_vector(origin), "amount": amount,
        }),
        Q2PresentationEvent::Pickup { player, item, icon, name } => json!({
            "kind": "pickup", "player": wire_actor(player), "item": item, "icon": icon, "name": name,
        }),
        Q2PresentationEvent::Poi { origin, message, fields } => json!({
            "kind": "poi", "origin": wire_vector(origin), "message": message,
            "fields": fields.iter().map(|(key, value)| json!({ "key": key, "value": value })).collect::<Vec<_>>(),
        }),
        Q2PresentationEvent::DynamicLight { actor, origin, color, visible, radius, intensity, resolution, fade_start, fade_end, lightstyle, cone } => json!({
            "kind": "dynamic-light", "actor": wire_actor(actor), "origin": wire_vector(origin),
            "color": wire_vector(color), "visible": visible, "radius": radius, "intensity": intensity,
            "resolution": resolution, "fadeStart": fade_start, "fadeEnd": fade_end, "lightstyle": lightstyle,
            "cone": cone.as_ref().map(|value| json!({ "direction": wire_vector(&value.direction), "cosHalfAngle": value.cos_half_angle })),
        }),
        Q2PresentationEvent::Beam { actor, start, end, width, color, visible } => json!({
            "kind": "beam", "actor": wire_actor(actor), "start": wire_vector(start),
            "end": wire_vector(end), "width": width, "color": color, "visible": visible,
        }),
        Q2PresentationEvent::MonsterBeam { effect, actor, start, end } => json!({
            "kind": "monster-beam", "effect": effect, "actor": wire_actor(actor),
            "start": wire_vector(start), "end": wire_vector(end),
        }),
        Q2PresentationEvent::MonsterMuzzleflash { actor, flash, origin, direction } => json!({
            "kind": "monster-muzzleflash", "actor": wire_actor(actor), "flash": flash,
            "origin": wire_vector(origin), "direction": wire_vector(direction),
        }),
        Q2PresentationEvent::EntityEvent { actor, event } => json!({ "kind": "entity-event", "actor": wire_actor(actor), "event": event }),
    }
}

/// `readEventQ2WeaponEvent`.
pub fn read_q2_weapon_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2WeaponEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "muzzleflash" => Q2WeaponEvent::Muzzleflash {
            actor: read_actor(&reader.field("actor")?, owner)?,
            flash: reader.field("flash")?.finite()?,
            silenced: reader.field("silenced")?.boolean()?,
        },
        "beam" => Q2WeaponEvent::Beam {
            effect: reader.field("effect")?.choice(&[
                "rail", "rail-water", "bfg-laser", "bfg-zap", "bubble-trail", "bfg-lightning", "heatbeam", "monster-heatbeam",
            ])?,
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
            duration: reader.field("duration")?.finite()?,
        },
        "view-weapon" => Q2WeaponEvent::ViewWeapon {
            actor: read_actor(&reader.field("actor")?, owner)?,
            weapon: reader.field("weapon")?.nullable(|value| value.string())?,
            model: reader.field("model")?.string()?,
            player_model: reader.field("playerModel")?.finite()?,
            frame: reader.field("frame")?.finite()?,
            skin: reader.field("skin")?.finite()?,
            rate: reader.field("rate")?.finite()?,
            kick_origin: read_vector(&reader.field("kickOrigin")?)?,
            kick_angles: read_vector(&reader.field("kickAngles")?)?,
        },
        "player-animation" => Q2WeaponEvent::PlayerAnimation {
            actor: read_actor(&reader.field("actor")?, owner)?,
            priority: reader.field("priority")?.choice(&["attack", "pain", "reverse"])?,
            first: reader.field("first")?.finite()?,
            last: reader.field("last")?.finite()?,
            reset_time: reader.field("resetTime")?.boolean()?,
        },
        "invisibility-reveal" => Q2WeaponEvent::InvisibilityReveal {
            actor: read_actor(&reader.field("actor")?, owner)?,
            until: reader.field("until")?.finite()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2WeaponEvent`.
pub fn write_q2_weapon_event(event: &Q2WeaponEvent) -> Value {
    match event {
        Q2WeaponEvent::Muzzleflash { actor, flash, silenced } => json!({
            "kind": "muzzleflash", "actor": wire_actor(actor), "flash": flash, "silenced": silenced,
        }),
        Q2WeaponEvent::Beam { effect, actor, start, end, duration } => json!({
            "kind": "beam", "effect": effect, "actor": actor.as_ref().map(wire_actor),
            "start": wire_vector(start), "end": wire_vector(end), "duration": duration,
        }),
        Q2WeaponEvent::ViewWeapon { actor, weapon, model, player_model, frame, skin, rate, kick_origin, kick_angles } => json!({
            "kind": "view-weapon", "actor": wire_actor(actor), "weapon": weapon,
            "model": model, "playerModel": player_model, "frame": frame, "skin": skin,
            "rate": rate, "kickOrigin": wire_vector(kick_origin), "kickAngles": wire_vector(kick_angles),
        }),
        Q2WeaponEvent::PlayerAnimation { actor, priority, first, last, reset_time } => json!({
            "kind": "player-animation", "actor": wire_actor(actor), "priority": priority,
            "first": first, "last": last, "resetTime": reset_time,
        }),
        Q2WeaponEvent::InvisibilityReveal { actor, until } => json!({
            "kind": "invisibility-reveal", "actor": wire_actor(actor), "until": until,
        }),
    }
}

fn read_debug_line(reader: &SaveReader<'_>) -> Result<DebugLine, SaveFormatError> {
    Ok(DebugLine {
        start: read_vector(&reader.field("start")?)?,
        end: read_vector(&reader.field("end")?)?,
        color: read_vec4(&reader.field("color")?)?,
        depth_test: reader.field("depthTest")?.boolean()?,
    })
}

fn write_debug_line(line: &DebugLine) -> Value {
    json!({
        "start": wire_vector(&line.start), "end": wire_vector(&line.end),
        "color": wire_vec4(&line.color), "depthTest": line.depth_test,
    })
}

fn read_world_text_input(reader: &SaveReader<'_>) -> Result<WorldTextInput, SaveFormatError> {
    Ok(WorldTextInput {
        text: reader.field("text")?.string()?,
        origin: read_vector(&reader.field("origin")?)?,
        color: read_vec4(&reader.field("color")?)?,
        cell_size: reader.field("cellSize")?.finite()?,
        distance_cull_factor: match optional_field(reader, "distanceCullFactor")? {
            Some(value) => Some(value.finite()?),
            None => None,
        },
        orientation: match reader.field("orientation")?.field("kind")?.string()?.as_str() {
            "billboard" => WorldTextOrientation::Billboard,
            "fixed" => WorldTextOrientation::Fixed {
                angles: read_vector(&reader.field("orientation")?.field("angles")?)?,
            },
            _ => return reader.fail("unknown event variant"),
        },
        depth_test: reader.field("depthTest")?.boolean()?,
        font: reader.field("font")?.choice(&["classic", "selected"])?,
    })
}

fn write_world_text_input(input: &WorldTextInput) -> Value {
    let mut value = json!({
        "text": input.text, "origin": wire_vector(&input.origin), "color": wire_vec4(&input.color),
        "cellSize": input.cell_size,
        "orientation": match &input.orientation {
            WorldTextOrientation::Billboard => json!({ "kind": "billboard" }),
            WorldTextOrientation::Fixed { angles } => json!({ "kind": "fixed", "angles": wire_vector(angles) }),
        },
        "depthTest": input.depth_test, "font": input.font,
    });
    if let Some(distance_cull_factor) = input.distance_cull_factor {
        value["distanceCullFactor"] = json!(distance_cull_factor);
    }
    value
}

fn read_q2_fog(reader: &SaveReader<'_>) -> Result<Q2Fog, SaveFormatError> {
    Ok(Q2Fog {
        density: reader.field("density")?.finite()?,
        color: read_vector(&reader.field("color")?)?,
        sky_factor: reader.field("skyFactor")?.finite()?,
    })
}

fn write_q2_fog(fog: &Q2Fog) -> Value {
    json!({ "density": fog.density, "color": wire_vector(&fog.color), "skyFactor": fog.sky_factor })
}

fn read_q2_height_fog(reader: &SaveReader<'_>) -> Result<Q2HeightFog, SaveFormatError> {
    Ok(Q2HeightFog {
        start_color: read_vector(&reader.field("startColor")?)?,
        start_distance: reader.field("startDistance")?.finite()?,
        end_color: read_vector(&reader.field("endColor")?)?,
        end_distance: reader.field("endDistance")?.finite()?,
        falloff: reader.field("falloff")?.finite()?,
        density: reader.field("density")?.finite()?,
    })
}

fn write_q2_height_fog(fog: &Q2HeightFog) -> Value {
    json!({
        "startColor": wire_vector(&fog.start_color), "startDistance": fog.start_distance,
        "endColor": wire_vector(&fog.end_color), "endDistance": fog.end_distance,
        "falloff": fog.falloff, "density": fog.density,
    })
}

fn read_q2_fog_state(reader: &SaveReader<'_>) -> Result<Q2FogState, SaveFormatError> {
    Ok(Q2FogState {
        fog: read_q2_fog(&reader.field("fog")?)?,
        height_fog: read_q2_height_fog(&reader.field("heightFog")?)?,
    })
}

fn write_q2_fog_state(state: &Q2FogState) -> Value {
    json!({ "fog": write_q2_fog(&state.fog), "heightFog": write_q2_height_fog(&state.height_fog) })
}

fn read_q2_rerelease_level_entry(reader: &SaveReader<'_>) -> Result<Q2RereleaseLevelEntry, SaveFormatError> {
    Ok(Q2RereleaseLevelEntry {
        map: reader.field("map")?.string()?,
        name: reader.field("name")?.string()?,
        visit_order: reader.field("visitOrder")?.finite()?,
        total_secrets: reader.field("totalSecrets")?.finite()?,
        found_secrets: reader.field("foundSecrets")?.finite()?,
        total_monsters: reader.field("totalMonsters")?.finite()?,
        killed_monsters: reader.field("killedMonsters")?.finite()?,
        time: reader.field("time")?.finite()?,
    })
}

fn write_q2_rerelease_level_entry(entry: &Q2RereleaseLevelEntry) -> Value {
    json!({
        "map": entry.map, "name": entry.name, "visitOrder": entry.visit_order,
        "totalSecrets": entry.total_secrets, "foundSecrets": entry.found_secrets,
        "totalMonsters": entry.total_monsters, "killedMonsters": entry.killed_monsters,
        "time": entry.time,
    })
}

/// `readEventQ2RereleaseEvent`.
pub fn read_q2_rerelease_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2RereleaseEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "debug-shapes" => Q2RereleaseEvent::DebugShapes {
            lines: reader.field("lines")?.list(|item| read_debug_line(&item))?,
            lifetime_milliseconds: reader.field("lifetimeMilliseconds")?.finite()?,
        },
        "world-text" => Q2RereleaseEvent::WorldText {
            text: read_world_text_input(&reader.field("text")?)?,
            lifetime: reader.field("lifetime")?.finite()?,
        },
        "localized-print" => Q2RereleaseEvent::LocalizedPrint {
            actor: read_optional_actor(&reader.field("actor")?, owner)?,
            level: reader.field("level")?.choice(&["low", "medium", "high", "chat"])?,
            text: reader.field("text")?.string()?,
            args: reader.field("args")?.list(|item| item.string())?,
        },
        "mission-objective" => Q2RereleaseEvent::MissionObjective {
            actor: read_actor(&reader.field("actor")?, owner)?,
            text: reader.field("text")?.string()?,
            args: reader.field("args")?.list(|item| item.string())?,
            talk_sound: reader.field("talkSound")?.boolean()?,
        },
        "mission-status" => Q2RereleaseEvent::MissionStatus {
            actor: read_actor(&reader.field("actor")?, owner)?,
            icon_visible: reader.field("iconVisible")?.boolean()?,
        },
        "screen-blend" => Q2RereleaseEvent::ScreenBlend {
            actor: read_actor(&reader.field("actor")?, owner)?,
            blend: read_vec4(&reader.field("blend")?)?,
        },
        "help-computer" => Q2RereleaseEvent::HelpComputer {
            actor: read_actor(&reader.field("actor")?, owner)?,
            visible: reader.field("visible")?.boolean()?,
            primary: reader.field("primary")?.string()?,
            secondary: reader.field("secondary")?.string()?,
            slow_time: reader.field("slowTime")?.boolean()?,
        },
        "fog" => Q2RereleaseEvent::Fog {
            actor: read_actor(&reader.field("actor")?, owner)?,
            value: read_q2_fog_state(&reader.field("value")?)?,
            transition_milliseconds: reader.field("transitionMilliseconds")?.finite()?,
        },
        "flashlight" => Q2RereleaseEvent::Flashlight {
            actor: read_actor(&reader.field("actor")?, owner)?,
            enabled: reader.field("enabled")?.boolean()?,
            hand: reader.field("hand")?.choice(&["right", "left", "center"])?,
        },
        "poi" => Q2RereleaseEvent::Poi {
            actor: read_actor(&reader.field("actor")?, owner)?,
            position: read_vector(&reader.field("position")?)?,
            image: reader.field("image")?.string()?,
            duration: reader.field("duration")?.finite()?,
            color: reader.field("color")?.finite()?,
        },
        "remove-poi" => Q2RereleaseEvent::RemovePoi {
            actor: read_actor(&reader.field("actor")?, owner)?,
            key: reader.field("key")?.finite()?,
        },
        "keyed-poi" => Q2RereleaseEvent::KeyedPoi {
            actor: read_actor(&reader.field("actor")?, owner)?,
            key: reader.field("key")?.finite()?,
            position: read_vector(&reader.field("position")?)?,
            image: reader.field("image")?.string()?,
            duration: reader.field("duration")?.finite()?,
            color: reader.field("color")?.finite()?,
            flags: reader.field("flags")?.finite()?,
        },
        "directional-damage" => Q2RereleaseEvent::DirectionalDamage {
            actor: read_actor(&reader.field("actor")?, owner)?,
            direction: read_vector(&reader.field("direction")?)?,
            damage: reader.field("damage")?.finite()?,
            health: reader.field("health")?.boolean()?,
            armor: reader.field("armor")?.boolean()?,
            shield: reader.field("shield")?.boolean()?,
        },
        "help-path" => Q2RereleaseEvent::HelpPath {
            actor: read_actor(&reader.field("actor")?, owner)?,
            first: reader.field("first")?.boolean()?,
            position: read_vector(&reader.field("position")?)?,
            direction: read_vector(&reader.field("direction")?)?,
        },
        "coop-respawn" => Q2RereleaseEvent::CoopRespawn {
            actor: read_actor(&reader.field("actor")?, owner)?,
            state: reader.field("state")?.choice(&["none", "in-combat", "bad-area", "blocked", "waiting", "no-lives"])?,
            lives: reader.field("lives")?.finite()?,
        },
        "autosave" => Q2RereleaseEvent::Autosave,
        "alpha" => {
            let actor = read_actor(&reader.field("actor")?, owner)?;
            let alpha = reader.field("alpha")?.finite()?;
            Q2RereleaseEvent::Alpha { actor, alpha }
        }
        "end-of-unit" => Q2RereleaseEvent::EndOfUnit {
            levels: reader.field("levels")?.list(|item| read_q2_rerelease_level_entry(&item))?,
            button_time: reader.field("buttonTime")?.finite()?,
        },
        "player-dogtag" => Q2RereleaseEvent::PlayerDogtag {
            actor: read_actor(&reader.field("actor")?, owner)?,
            value: reader.field("value")?.string()?,
        },
        "dynamic-light" => Q2RereleaseEvent::DynamicLight {
            actor: read_actor(&reader.field("actor")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            radius: reader.field("radius")?.finite()?,
            color: read_vector(&reader.field("color")?)?,
            visible: reader.field("visible")?.boolean()?,
        },
        "restart-level" => Q2RereleaseEvent::RestartLevel { map: reader.field("map")?.string()? },
        "story" => Q2RereleaseEvent::Story { text: reader.field("text")?.string()? },
        "achievement" => Q2RereleaseEvent::Achievement { id: reader.field("id")?.string()? },
        "sky" => Q2RereleaseEvent::Sky {
            name: reader.field("name")?.string()?,
            rotation: reader.field("rotation")?.finite()?,
            auto_rotate: reader.field("autoRotate")?.boolean()?,
            axis: read_vector(&reader.field("axis")?)?,
        },
        "healthbar" => Q2RereleaseEvent::Healthbar {
            actor: read_actor(&reader.field("actor")?, owner)?,
            slot: reader.field("slot")?.finite()?,
            target: read_actor(&reader.field("target")?, owner)?,
            name: reader.field("name")?.string()?,
            fraction: reader.field("fraction")?.finite()?,
            visible: reader.field("visible")?.boolean()?,
        },
        "item-visibility" => Q2RereleaseEvent::ItemVisibility {
            actor: read_actor(&reader.field("actor")?, owner)?,
            item: read_actor(&reader.field("item")?, owner)?,
            visible: reader.field("visible")?.boolean()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2RereleaseEvent`.
pub fn write_q2_rerelease_event(event: &Q2RereleaseEvent) -> Value {
    match event {
        Q2RereleaseEvent::DebugShapes { lines, lifetime_milliseconds } => json!({
            "kind": "debug-shapes",
            "lines": lines.iter().map(write_debug_line).collect::<Vec<_>>(),
            "lifetimeMilliseconds": lifetime_milliseconds,
        }),
        Q2RereleaseEvent::WorldText { text, lifetime } => json!({
            "kind": "world-text", "text": write_world_text_input(text), "lifetime": lifetime,
        }),
        Q2RereleaseEvent::LocalizedPrint { actor, level, text, args } => json!({
            "kind": "localized-print", "actor": actor.as_ref().map(wire_actor),
            "level": level, "text": text, "args": args,
        }),
        Q2RereleaseEvent::MissionObjective { actor, text, args, talk_sound } => json!({
            "kind": "mission-objective", "actor": wire_actor(actor), "text": text,
            "args": args, "talkSound": talk_sound,
        }),
        Q2RereleaseEvent::MissionStatus { actor, icon_visible } => json!({
            "kind": "mission-status", "actor": wire_actor(actor), "iconVisible": icon_visible,
        }),
        Q2RereleaseEvent::ScreenBlend { actor, blend } => json!({
            "kind": "screen-blend", "actor": wire_actor(actor), "blend": wire_vec4(blend),
        }),
        Q2RereleaseEvent::HelpComputer { actor, visible, primary, secondary, slow_time } => json!({
            "kind": "help-computer", "actor": wire_actor(actor), "visible": visible,
            "primary": primary, "secondary": secondary, "slowTime": slow_time,
        }),
        Q2RereleaseEvent::Fog { actor, value, transition_milliseconds } => json!({
            "kind": "fog", "actor": wire_actor(actor), "value": write_q2_fog_state(value),
            "transitionMilliseconds": transition_milliseconds,
        }),
        Q2RereleaseEvent::Flashlight { actor, enabled, hand } => json!({
            "kind": "flashlight", "actor": wire_actor(actor), "enabled": enabled, "hand": hand,
        }),
        Q2RereleaseEvent::Poi { actor, position, image, duration, color } => json!({
            "kind": "poi", "actor": wire_actor(actor), "position": wire_vector(position),
            "image": image, "duration": duration, "color": color,
        }),
        Q2RereleaseEvent::RemovePoi { actor, key } => json!({
            "kind": "remove-poi", "actor": wire_actor(actor), "key": key,
        }),
        Q2RereleaseEvent::KeyedPoi { actor, key, position, image, duration, color, flags } => json!({
            "kind": "keyed-poi", "actor": wire_actor(actor), "key": key,
            "position": wire_vector(position), "image": image, "duration": duration,
            "color": color, "flags": flags,
        }),
        Q2RereleaseEvent::DirectionalDamage { actor, direction, damage, health, armor, shield } => json!({
            "kind": "directional-damage", "actor": wire_actor(actor),
            "direction": wire_vector(direction), "damage": damage,
            "health": health, "armor": armor, "shield": shield,
        }),
        Q2RereleaseEvent::HelpPath { actor, first, position, direction } => json!({
            "kind": "help-path", "actor": wire_actor(actor), "first": first,
            "position": wire_vector(position), "direction": wire_vector(direction),
        }),
        Q2RereleaseEvent::CoopRespawn { actor, state, lives } => json!({
            "kind": "coop-respawn", "actor": wire_actor(actor), "state": state, "lives": lives,
        }),
        Q2RereleaseEvent::Autosave => json!({ "kind": "autosave" }),
        Q2RereleaseEvent::Alpha { actor, alpha } => json!({
            "kind": "alpha", "actor": wire_actor(actor), "alpha": alpha,
        }),
        Q2RereleaseEvent::EndOfUnit { levels, button_time } => json!({
            "kind": "end-of-unit",
            "levels": levels.iter().map(write_q2_rerelease_level_entry).collect::<Vec<_>>(),
            "buttonTime": button_time,
        }),
        Q2RereleaseEvent::PlayerDogtag { actor, value } => json!({
            "kind": "player-dogtag", "actor": wire_actor(actor), "value": value,
        }),
        Q2RereleaseEvent::DynamicLight { actor, origin, radius, color, visible } => json!({
            "kind": "dynamic-light", "actor": wire_actor(actor), "origin": wire_vector(origin),
            "radius": radius, "color": wire_vector(color), "visible": visible,
        }),
        Q2RereleaseEvent::RestartLevel { map } => json!({ "kind": "restart-level", "map": map }),
        Q2RereleaseEvent::Story { text } => json!({ "kind": "story", "text": text }),
        Q2RereleaseEvent::Achievement { id } => json!({ "kind": "achievement", "id": id }),
        Q2RereleaseEvent::Sky { name, rotation, auto_rotate, axis } => json!({
            "kind": "sky", "name": name, "rotation": rotation, "autoRotate": auto_rotate,
            "axis": wire_vector(axis),
        }),
        Q2RereleaseEvent::Healthbar { actor, slot, target, name, fraction, visible } => json!({
            "kind": "healthbar", "actor": wire_actor(actor), "slot": slot,
            "target": wire_actor(target), "name": name, "fraction": fraction, "visible": visible,
        }),
        Q2RereleaseEvent::ItemVisibility { actor, item, visible } => json!({
            "kind": "item-visibility", "actor": wire_actor(actor), "item": wire_actor(item), "visible": visible,
        }),
    }
}

fn read_pair(reader: &SaveReader<'_>) -> Result<(f64, f64), SaveFormatError> {
    let items = reader.list(|item| item.finite())?;
    if items.len() != 2 {
        return reader.fail("invalid tuple length");
    }
    Ok((items[0], items[1]))
}

fn read_flag_pair(reader: &SaveReader<'_>) -> Result<(String, String), SaveFormatError> {
    let items = reader.list(|item| item.choice(&["base", "dropped", "taken"]))?;
    if items.len() != 2 {
        return reader.fail("invalid tuple length");
    }
    Ok((items[0].clone(), items[1].clone()))
}

fn read_carried_flag(reader: &SaveReader<'_>) -> Result<Option<i64>, SaveFormatError> {
    reader.nullable(|value| value.choice_i64(&[1, 2]))
}

/// `readEventQ1AddonEvent`.
pub fn read_q1_addon_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q1AddonEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "music" => Q1AddonEvent::Music {
            track: reader.field("track")?.finite()?,
            loop_track: reader.field("loopTrack")?.finite()?,
        },
        "sell-screen" => Q1AddonEvent::SellScreen,
        "alpha" => Q1AddonEvent::Alpha {
            actor: read_actor(&reader.field("actor")?, owner)?,
            alpha: reader.field("alpha")?.finite()?,
        },
        "rune-collected" => Q1AddonEvent::RuneCollected {
            player: read_actor(&reader.field("player")?, owner)?,
            bits: reader.field("bits")?.finite()?,
            program: reader.field("program")?.choice(&["dopa", "mg1", "mg3", "ctf"])?,
        },
        "cutscene" => Q1AddonEvent::Cutscene {
            camera: read_vector(&reader.field("camera")?)?,
            angles: read_vector(&reader.field("angles")?)?,
        },
        "fog" => Q1AddonEvent::Fog {
            player: read_optional_actor(&reader.field("player")?, owner)?,
            density: reader.field("density")?.finite()?,
            color: read_vector(&reader.field("color")?)?,
            sky_factor: reader.field("skyFactor")?.finite()?,
            duration: reader.field("duration")?.finite()?,
        },
        "punch-angle" => Q1AddonEvent::PunchAngle {
            player: read_actor(&reader.field("player")?, owner)?,
            angles: read_vector(&reader.field("angles")?)?,
        },
        "view-roll" => Q1AddonEvent::ViewRoll {
            player: read_actor(&reader.field("player")?, owner)?,
            roll: reader.field("roll")?.finite()?,
        },
        "lightning" => Q1AddonEvent::Lightning {
            actor: read_actor(&reader.field("actor")?, owner)?,
            style: reader.field("style")?.choice_i64(&[1, 2, 3])?,
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
        },
        "colored-explosion" => Q1AddonEvent::ColoredExplosion {
            origin: read_vector(&reader.field("origin")?)?,
            color_start: reader.field("colorStart")?.finite()?,
            color_length: reader.field("colorLength")?.finite()?,
        },
        "monster-count" => Q1AddonEvent::MonsterCount { count: reader.field("count")?.finite()? },
        "developer-message" => Q1AddonEvent::DeveloperMessage { text: reader.field("text")?.string()? },
        "actor-effects" => Q1AddonEvent::ActorEffects {
            actor: read_actor(&reader.field("actor")?, owner)?,
            effects: reader.field("effects")?.finite()?,
        },
        "debug-bounds" => Q1AddonEvent::DebugBounds {
            min: read_vector(&reader.field("min")?)?,
            max: read_vector(&reader.field("max")?)?,
            color: reader.field("color")?.finite()?,
            lifetime: reader.field("lifetime")?.finite()?,
            depth_test: reader.field("depthTest")?.boolean()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ1AddonEvent`.
pub fn write_q1_addon_event(event: &Q1AddonEvent) -> Value {
    match event {
        Q1AddonEvent::Music { track, loop_track } => json!({ "kind": "music", "track": track, "loopTrack": loop_track }),
        Q1AddonEvent::SellScreen => json!({ "kind": "sell-screen" }),
        Q1AddonEvent::Alpha { actor, alpha } => json!({ "kind": "alpha", "actor": wire_actor(actor), "alpha": alpha }),
        Q1AddonEvent::RuneCollected { player, bits, program } => json!({
            "kind": "rune-collected", "player": wire_actor(player), "bits": bits, "program": program,
        }),
        Q1AddonEvent::Cutscene { camera, angles } => json!({
            "kind": "cutscene", "camera": wire_vector(camera), "angles": wire_vector(angles),
        }),
        Q1AddonEvent::Fog { player, density, color, sky_factor, duration } => json!({
            "kind": "fog", "player": player.as_ref().map(wire_actor), "density": density,
            "color": wire_vector(color), "skyFactor": sky_factor, "duration": duration,
        }),
        Q1AddonEvent::PunchAngle { player, angles } => json!({
            "kind": "punch-angle", "player": wire_actor(player), "angles": wire_vector(angles),
        }),
        Q1AddonEvent::ViewRoll { player, roll } => json!({
            "kind": "view-roll", "player": wire_actor(player), "roll": roll,
        }),
        Q1AddonEvent::Lightning { actor, style, start, end } => json!({
            "kind": "lightning", "actor": wire_actor(actor), "style": style,
            "start": wire_vector(start), "end": wire_vector(end),
        }),
        Q1AddonEvent::ColoredExplosion { origin, color_start, color_length } => json!({
            "kind": "colored-explosion", "origin": wire_vector(origin),
            "colorStart": color_start, "colorLength": color_length,
        }),
        Q1AddonEvent::MonsterCount { count } => json!({ "kind": "monster-count", "count": count }),
        Q1AddonEvent::DeveloperMessage { text } => json!({ "kind": "developer-message", "text": text }),
        Q1AddonEvent::ActorEffects { actor, effects } => json!({
            "kind": "actor-effects", "actor": wire_actor(actor), "effects": effects,
        }),
        Q1AddonEvent::DebugBounds { min, max, color, lifetime, depth_test } => json!({
            "kind": "debug-bounds", "min": wire_vector(min), "max": wire_vector(max),
            "color": color, "lifetime": lifetime, "depthTest": depth_test,
        }),
    }
}

fn read_q1_client_snapshot(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q1ClientSnapshot, SaveFormatError> {
    Ok(Q1ClientSnapshot {
        actor: read_actor(&reader.field("actor")?, owner)?,
        slot: reader.field("slot")?.finite()?,
        name: reader.field("name")?.string()?,
        frags: reader.field("frags")?.finite()?,
        shirt: reader.field("shirt")?.finite()?,
        pants: reader.field("pants")?.finite()?,
        team: reader.field("team")?.finite()?,
        observer: reader.field("observer")?.boolean()?,
        no_target: reader.field("noTarget")?.boolean()?,
        userinfo: reader.field("userinfo")?.list(|item| Ok((item.field("key")?.string()?, item.field("value")?.string()?)))?,
    })
}

fn write_q1_client_snapshot(snapshot: &Q1ClientSnapshot) -> Value {
    json!({
        "actor": wire_actor(&snapshot.actor), "slot": snapshot.slot, "name": snapshot.name,
        "frags": snapshot.frags, "shirt": snapshot.shirt, "pants": snapshot.pants,
        "team": snapshot.team, "observer": snapshot.observer, "noTarget": snapshot.no_target,
        "userinfo": snapshot.userinfo.iter().map(|(key, value)| json!({ "key": key, "value": value })).collect::<Vec<_>>(),
    })
}

fn read_ctf_status(reader: &SaveReader<'_>) -> Result<CtfStatus, SaveFormatError> {
    Ok(CtfStatus {
        red: reader.field("red")?.finite()?,
        blue: reader.field("blue")?.finite()?,
        flags: reader.field("flags")?.finite()?,
        rune_items: reader.field("runeItems")?.finite()?,
    })
}

fn write_ctf_status(status: &CtfStatus) -> Value {
    json!({ "red": status.red, "blue": status.blue, "flags": status.flags, "runeItems": status.rune_items })
}

fn read_q1_source_finale(reader: &SaveReader<'_>) -> Result<Q1SourceFinale, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "finale" => Q1SourceFinale::Finale {
            text: reader.field("text")?.string()?,
            track: reader.field("track")?.finite()?,
        },
        "sell-screen" => Q1SourceFinale::SellScreen,
        _ => return reader.fail("unknown event variant"),
    })
}

fn write_q1_source_finale(event: &Q1SourceFinale) -> Value {
    match event {
        Q1SourceFinale::Finale { text, track } => json!({ "kind": "finale", "text": text, "track": track }),
        Q1SourceFinale::SellScreen => json!({ "kind": "sell-screen" }),
    }
}

/// `readEventQ1CompositionEvent`.
pub fn read_q1_composition_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q1CompositionEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "addon" => Q1CompositionEvent::Addon { event: read_q1_addon_event(&reader.field("event")?, owner)? },
        "client" => Q1CompositionEvent::Client { client: read_q1_client_snapshot(&reader.field("client")?, owner)? },
        "client-left" => Q1CompositionEvent::ClientLeft {
            actor: read_actor(&reader.field("actor")?, owner)?,
            slot: reader.field("slot")?.finite()?,
        },
        "ctf-status" => Q1CompositionEvent::CtfStatus {
            actor: read_actor(&reader.field("actor")?, owner)?,
            status: read_ctf_status(&reader.field("status")?)?,
        },
        "ctf-capture" => Q1CompositionEvent::CtfCapture {
            team: reader.field("team")?.choice(&["red", "blue"])?,
            total: reader.field("total")?.finite()?,
        },
        "prompt" => Q1CompositionEvent::Prompt {
            actor: read_actor(&reader.field("actor")?, owner)?,
            title: reader.field("title")?.string()?,
            choices: reader.field("choices")?.list(|item| Ok((item.field("label")?.string()?, item.field("impulse")?.finite()?)))?,
        },
        "clear-prompt" => Q1CompositionEvent::ClearPrompt { actor: read_actor(&reader.field("actor")?, owner)? },
        "source-log" => Q1CompositionEvent::SourceLog {
            actor: read_actor(&reader.field("actor")?, owner)?,
            action: reader.field("action")?.string()?,
        },
        "developer-message" => Q1CompositionEvent::DeveloperMessage { text: reader.field("text")?.string()? },
        "level-presentation" => Q1CompositionEvent::LevelPresentation {
            event: read_q1_source_finale(&reader.field("event")?)?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ1CompositionEvent`.
pub fn write_q1_composition_event(event: &Q1CompositionEvent) -> Value {
    match event {
        Q1CompositionEvent::Addon { event } => json!({ "kind": "addon", "event": write_q1_addon_event(event) }),
        Q1CompositionEvent::Client { client } => json!({ "kind": "client", "client": write_q1_client_snapshot(client) }),
        Q1CompositionEvent::ClientLeft { actor, slot } => json!({ "kind": "client-left", "actor": wire_actor(actor), "slot": slot }),
        Q1CompositionEvent::CtfStatus { actor, status } => json!({ "kind": "ctf-status", "actor": wire_actor(actor), "status": write_ctf_status(status) }),
        Q1CompositionEvent::CtfCapture { team, total } => json!({ "kind": "ctf-capture", "team": team, "total": total }),
        Q1CompositionEvent::Prompt { actor, title, choices } => json!({
            "kind": "prompt", "actor": wire_actor(actor), "title": title,
            "choices": choices.iter().map(|(label, impulse)| json!({ "label": label, "impulse": impulse })).collect::<Vec<_>>(),
        }),
        Q1CompositionEvent::ClearPrompt { actor } => json!({ "kind": "clear-prompt", "actor": wire_actor(actor) }),
        Q1CompositionEvent::SourceLog { actor, action } => json!({ "kind": "source-log", "actor": wire_actor(actor), "action": action }),
        Q1CompositionEvent::DeveloperMessage { text } => json!({ "kind": "developer-message", "text": text }),
        Q1CompositionEvent::LevelPresentation { event } => json!({ "kind": "level-presentation", "event": write_q1_source_finale(event) }),
    }
}

fn read_q2_ctf_score_row(reader: &SaveReader<'_>) -> Result<Q2CtfScoreRow, SaveFormatError> {
    Ok(Q2CtfScoreRow {
        slot: reader.field("slot")?.finite()?,
        name: reader.field("name")?.string()?,
        score: reader.field("score")?.finite()?,
        ping: reader.field("ping")?.finite()?,
        carried_flag: read_carried_flag(&reader.field("carriedFlag")?)?,
    })
}

fn write_q2_ctf_score_row(row: &Q2CtfScoreRow) -> Value {
    json!({
        "slot": row.slot, "name": row.name, "score": row.score, "ping": row.ping,
        "carriedFlag": row.carried_flag,
    })
}

fn read_q2_ctf_admin_settings(reader: &SaveReader<'_>) -> Result<Q2CtfAdminSettings, SaveFormatError> {
    Ok(Q2CtfAdminSettings {
        match_minutes: reader.field("matchMinutes")?.finite()?,
        setup_minutes: reader.field("setupMinutes")?.finite()?,
        start_seconds: reader.field("startSeconds")?.finite()?,
        weapons_stay: reader.field("weaponsStay")?.boolean()?,
        instant_items: reader.field("instantItems")?.boolean()?,
        quad_drop: reader.field("quadDrop")?.boolean()?,
        instant_weapons: reader.field("instantWeapons")?.boolean()?,
        match_lock: reader.field("matchLock")?.boolean()?,
    })
}

fn write_q2_ctf_admin_settings(settings: &Q2CtfAdminSettings) -> Value {
    json!({
        "matchMinutes": settings.match_minutes, "setupMinutes": settings.setup_minutes,
        "startSeconds": settings.start_seconds, "weaponsStay": settings.weapons_stay,
        "instantItems": settings.instant_items, "quadDrop": settings.quad_drop,
        "instantWeapons": settings.instant_weapons, "matchLock": settings.match_lock,
    })
}

fn read_grapple_cable(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<(ActorId, Vec3, Vec3, Vec3), SaveFormatError> {
    Ok((
        read_actor(&reader.field("actor")?, owner)?,
        read_vector(&reader.field("start")?)?,
        read_vector(&reader.field("end")?)?,
        read_vector(&reader.field("offset")?)?,
    ))
}

/// `readEventQ2CtfEvent`.
pub fn read_q2_ctf_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2CtfEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "scoreboard" => Q2CtfEvent::Scoreboard {
            actor: read_actor(&reader.field("actor")?, owner)?,
            red: reader.field("red")?.list(|item| read_q2_ctf_score_row(&item))?,
            blue: reader.field("blue")?.list(|item| read_q2_ctf_score_row(&item))?,
            spectators: reader.field("spectators")?.list(|item| read_q2_ctf_score_row(&item))?,
            captures: read_pair(&reader.field("captures")?)?,
            totals: read_pair(&reader.field("totals")?)?,
            layout: reader.field("layout")?.string()?,
        },
        "hud" => Q2CtfEvent::Hud {
            actor: read_actor(&reader.field("actor")?, owner)?,
            captures: read_pair(&reader.field("captures")?)?,
            flag_states: read_flag_pair(&reader.field("flagStates")?)?,
            team: reader.field("team")?.choice_i64(&[0, 1, 2])?,
            carried_flag: read_carried_flag(&reader.field("carriedFlag")?)?,
            tech: reader.field("tech")?.nullable(|value| value.choice(&["item_tech1", "item_tech2", "item_tech3", "item_tech4"]))?,
            id_target: read_optional_actor(&reader.field("idTarget")?, owner)?,
            blink_team: read_carried_flag(&reader.field("blinkTeam")?)?,
            match_: reader.field("match")?.string()?,
        },
        "menu" => Q2CtfEvent::Menu {
            actor: read_actor(&reader.field("actor")?, owner)?,
            title: reader.field("title")?.string()?,
            entries: reader.field("entries")?.list(|item| {
                let label = item.field("label")?.string()?;
                let action = item.field("action")?.nullable(|value| value.choice(&[
                    "join-red", "join-blue", "observer", "chase", "credits", "match",
                    "ready", "notready", "admin-settings", "admin-start", "admin-cancel", "close",
                ]))?;
                Ok((label, action))
            })?,
        },
        "match-status" => Q2CtfEvent::MatchStatus { text: reader.field("text")?.string()? },
        "admin-settings" => Q2CtfEvent::AdminSettings {
            actor: read_actor(&reader.field("actor")?, owner)?,
            settings: read_q2_ctf_admin_settings(&reader.field("settings")?)?,
        },
        "grapple-cable" => {
            let (actor, start, end, offset) = read_grapple_cable(reader, owner)?;
            Q2CtfEvent::GrappleCable { actor, start, end, offset }
        }
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2CtfEvent`.
pub fn write_q2_ctf_event(event: &Q2CtfEvent) -> Value {
    match event {
        Q2CtfEvent::Scoreboard { actor, red, blue, spectators, captures, totals, layout } => json!({
            "kind": "scoreboard", "actor": wire_actor(actor),
            "red": red.iter().map(write_q2_ctf_score_row).collect::<Vec<_>>(),
            "blue": blue.iter().map(write_q2_ctf_score_row).collect::<Vec<_>>(),
            "spectators": spectators.iter().map(write_q2_ctf_score_row).collect::<Vec<_>>(),
            "captures": [captures.0, captures.1], "totals": [totals.0, totals.1],
            "layout": layout,
        }),
        Q2CtfEvent::Hud { actor, captures, flag_states, team, carried_flag, tech, id_target, blink_team, match_ } => json!({
            "kind": "hud", "actor": wire_actor(actor),
            "captures": [captures.0, captures.1],
            "flagStates": [flag_states.0.clone(), flag_states.1.clone()],
            "team": team, "carriedFlag": carried_flag, "tech": tech,
            "idTarget": id_target.as_ref().map(wire_actor), "blinkTeam": blink_team,
            "match": match_,
        }),
        Q2CtfEvent::Menu { actor, title, entries } => json!({
            "kind": "menu", "actor": wire_actor(actor), "title": title,
            "entries": entries.iter().map(|(label, action)| json!({ "label": label, "action": action })).collect::<Vec<_>>(),
        }),
        Q2CtfEvent::MatchStatus { text } => json!({ "kind": "match-status", "text": text }),
        Q2CtfEvent::AdminSettings { actor, settings } => json!({
            "kind": "admin-settings", "actor": wire_actor(actor),
            "settings": write_q2_ctf_admin_settings(settings),
        }),
        Q2CtfEvent::GrappleCable { actor, start, end, offset } => json!({
            "kind": "grapple-cable", "actor": wire_actor(actor),
            "start": wire_vector(start), "end": wire_vector(end), "offset": wire_vector(offset),
        }),
    }
}

fn read_lmctf_score_row(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<LmctfScoreRow, SaveFormatError> {
    Ok(LmctfScoreRow {
        actor: read_actor(&reader.field("actor")?, owner)?,
        slot: reader.field("slot")?.finite()?,
        name: reader.field("name")?.string()?,
        team: reader.field("team")?.choice_i64(&[0, 1, 2])?,
        score: reader.field("score")?.finite()?,
        ping: reader.field("ping")?.finite()?,
    })
}

fn write_lmctf_score_row(row: &LmctfScoreRow) -> Value {
    json!({
        "actor": wire_actor(&row.actor), "slot": row.slot, "name": row.name,
        "team": row.team, "score": row.score, "ping": row.ping,
    })
}

/// `readEventLmctfEvent`.
pub fn read_lmctf_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<LmctfEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "grapple-cable" => {
            let (actor, start, end, offset) = read_grapple_cable(reader, owner)?;
            LmctfEvent::GrappleCable { actor, start, end, offset }
        }
        "menu" => LmctfEvent::Menu {
            actor: read_actor(&reader.field("actor")?, owner)?,
            title: reader.field("title")?.string()?,
            entries: reader.field("entries")?.list(|item| {
                let label = item.field("label")?.string()?;
                let command = item.field("command")?.nullable(|value| value.string())?;
                Ok((label, command))
            })?,
        },
        "scoreboard" => LmctfEvent::Scoreboard {
            actor: read_actor(&reader.field("actor")?, owner)?,
            rows: reader.field("rows")?.list(|item| read_lmctf_score_row(&item, owner))?,
            layout: reader.field("layout")?.string()?,
        },
        "hud" => LmctfEvent::Hud {
            actor: read_actor(&reader.field("actor")?, owner)?,
            team: reader.field("team")?.choice_i64(&[0, 1, 2])?,
            carried_flag: reader.field("carriedFlag")?.boolean()?,
            rune: reader.field("rune")?.nullable(|value| value.choice(&["damage", "resist", "haste", "regen", "vampire"]))?,
            layout: reader.field("layout")?.string()?,
        },
        "score-log" => LmctfEvent::ScoreLog {
            actor: read_actor(&reader.field("actor")?, owner)?,
            victim: read_optional_actor(&reader.field("victim")?, owner)?,
            name: reader.field("name")?.string()?,
            amount: reader.field("amount")?.finite()?,
            seconds: reader.field("seconds")?.finite()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventLmctfEvent`.
pub fn write_lmctf_event(event: &LmctfEvent) -> Value {
    match event {
        LmctfEvent::GrappleCable { actor, start, end, offset } => json!({
            "kind": "grapple-cable", "actor": wire_actor(actor),
            "start": wire_vector(start), "end": wire_vector(end), "offset": wire_vector(offset),
        }),
        LmctfEvent::Menu { actor, title, entries } => json!({
            "kind": "menu", "actor": wire_actor(actor), "title": title,
            "entries": entries.iter().map(|(label, command)| json!({ "label": label, "command": command })).collect::<Vec<_>>(),
        }),
        LmctfEvent::Scoreboard { actor, rows, layout } => json!({
            "kind": "scoreboard", "actor": wire_actor(actor),
            "rows": rows.iter().map(write_lmctf_score_row).collect::<Vec<_>>(),
            "layout": layout,
        }),
        LmctfEvent::Hud { actor, team, carried_flag, rune, layout } => json!({
            "kind": "hud", "actor": wire_actor(actor), "team": team,
            "carriedFlag": carried_flag, "rune": rune, "layout": layout,
        }),
        LmctfEvent::ScoreLog { actor, victim, name, amount, seconds } => json!({
            "kind": "score-log", "actor": wire_actor(actor),
            "victim": victim.as_ref().map(wire_actor), "name": name,
            "amount": amount, "seconds": seconds,
        }),
    }
}

/// `readEventQ2MissionPackPlayerEffect`.
pub fn read_q2_mission_pack_player_effect(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2MissionPackPlayerEffect, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "tracker-pain" => Q2MissionPackPlayerEffect::TrackerPain {
            actor: read_actor(&reader.field("actor")?, owner)?,
            until: reader.field("until")?.finite()?,
        },
        "nuke-blind" => Q2MissionPackPlayerEffect::NukeBlind {
            actor: read_actor(&reader.field("actor")?, owner)?,
            until: reader.field("until")?.finite()?,
        },
        "ir" => Q2MissionPackPlayerEffect::Ir {
            actor: read_actor(&reader.field("actor")?, owner)?,
            until: reader.field("until")?.finite()?,
        },
        "sphere-camera" => Q2MissionPackPlayerEffect::SphereCamera {
            actor: read_actor(&reader.field("actor")?, owner)?,
            sphere: read_optional_actor(&reader.field("sphere")?, owner)?,
            origin: read_vector(&reader.field("origin")?)?,
            angles: read_vector(&reader.field("angles")?)?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2MissionPackPlayerEffect`.
pub fn write_q2_mission_pack_player_effect(event: &Q2MissionPackPlayerEffect) -> Value {
    match event {
        Q2MissionPackPlayerEffect::TrackerPain { actor, until } => json!({ "kind": "tracker-pain", "actor": wire_actor(actor), "until": until }),
        Q2MissionPackPlayerEffect::NukeBlind { actor, until } => json!({ "kind": "nuke-blind", "actor": wire_actor(actor), "until": until }),
        Q2MissionPackPlayerEffect::Ir { actor, until } => json!({ "kind": "ir", "actor": wire_actor(actor), "until": until }),
        Q2MissionPackPlayerEffect::SphereCamera { actor, sphere, origin, angles } => json!({
            "kind": "sphere-camera", "actor": wire_actor(actor),
            "sphere": sphere.as_ref().map(wire_actor),
            "origin": wire_vector(origin), "angles": wire_vector(angles),
        }),
    }
}

/// `readEventQ2MissionPackEntityEvent`.
pub fn read_q2_mission_pack_entity_event(reader: &SaveReader<'_>) -> Result<Q2MissionPackEntityEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "steam" => Q2MissionPackEntityEvent::Steam {
            id: reader.field("id")?.finite()?,
            origin: read_vector(&reader.field("origin")?)?,
            direction: read_vector(&reader.field("direction")?)?,
            count: reader.field("count")?.finite()?,
            color: reader.field("color")?.finite()?,
            speed: reader.field("speed")?.finite()?,
            milliseconds: reader.field("milliseconds")?.finite()?,
        },
        "force-wall" => Q2MissionPackEntityEvent::ForceWall {
            start: read_vector(&reader.field("start")?)?,
            end: read_vector(&reader.field("end")?)?,
            color: reader.field("color")?.finite()?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2MissionPackEntityEvent`.
pub fn write_q2_mission_pack_entity_event(event: &Q2MissionPackEntityEvent) -> Value {
    match event {
        Q2MissionPackEntityEvent::Steam { id, origin, direction, count, color, speed, milliseconds } => json!({
            "kind": "steam", "id": id, "origin": wire_vector(origin),
            "direction": wire_vector(direction), "count": count, "color": color,
            "speed": speed, "milliseconds": milliseconds,
        }),
        Q2MissionPackEntityEvent::ForceWall { start, end, color } => json!({
            "kind": "force-wall", "start": wire_vector(start), "end": wire_vector(end), "color": color,
        }),
    }
}

/// `readEventQ2CompositionEvent`.
pub fn read_q2_composition_event(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<Q2CompositionEvent, SaveFormatError> {
    Ok(match reader.field("kind")?.string()?.as_str() {
        "ctf" => Q2CompositionEvent::Ctf { event: read_q2_ctf_event(&reader.field("event")?, owner)? },
        "lmctf" => Q2CompositionEvent::Lmctf { event: read_lmctf_event(&reader.field("event")?, owner)? },
        "grapple-prediction" => Q2CompositionEvent::GrapplePrediction {
            actor: read_actor(&reader.field("actor")?, owner)?,
            suppressed: reader.field("suppressed")?.boolean()?,
        },
        "kick" => Q2CompositionEvent::Kick { actor: read_actor(&reader.field("actor")?, owner)? },
        "missionpack-player" => Q2CompositionEvent::MissionpackPlayer {
            event: read_q2_mission_pack_player_effect(&reader.field("event")?, owner)?,
        },
        "missionpack-entity" => Q2CompositionEvent::MissionpackEntity {
            event: read_q2_mission_pack_entity_event(&reader.field("event")?)?,
        },
        _ => return reader.fail("unknown event variant"),
    })
}

/// `writeEventQ2CompositionEvent`.
pub fn write_q2_composition_event(event: &Q2CompositionEvent) -> Value {
    match event {
        Q2CompositionEvent::Ctf { event } => json!({ "kind": "ctf", "event": write_q2_ctf_event(event) }),
        Q2CompositionEvent::Lmctf { event } => json!({ "kind": "lmctf", "event": write_lmctf_event(event) }),
        Q2CompositionEvent::GrapplePrediction { actor, suppressed } => json!({
            "kind": "grapple-prediction", "actor": wire_actor(actor), "suppressed": suppressed,
        }),
        Q2CompositionEvent::Kick { actor } => json!({ "kind": "kick", "actor": wire_actor(actor) }),
        Q2CompositionEvent::MissionpackPlayer { event } => json!({ "kind": "missionpack-player", "event": write_q2_mission_pack_player_effect(event) }),
        Q2CompositionEvent::MissionpackEntity { event } => json!({ "kind": "missionpack-entity", "event": write_q2_mission_pack_entity_event(event) }),
    }
}

/// `readEventSimulationPresentationEvent`.
pub fn read_simulation_presentation_event(
    reader: &SaveReader<'_>,
    owner: &IdentityOwner,
) -> Result<SimulationPresentation, SaveFormatError> {
    let mut event = read_source_presentation_event(reader, owner)?;
    event.owner = match optional_field(reader, "owner")? {
        Some(value) => Some(read_presentation_owner(&value)?),
        None => None,
    };
    Ok(event)
}

fn read_source_presentation_event(
    reader: &SaveReader<'_>,
    owner: &IdentityOwner,
) -> Result<SimulationPresentation, SaveFormatError> {
    let sequence = reader.field("sequence")?.finite()? as i64;
    let content = read_content_id(&reader.field("content")?)?;
    let seconds = reader.field("seconds")?.finite()?;
    let recipient = match optional_field(reader, "recipient")? {
        Some(value) => Some(read_actor(&value, owner)?),
        None => None,
    };
    let source_entity = match optional_field(reader, "sourceEntity")? {
        Some(value) => Some(value.nullable(|item| item.finite())?),
        None => None,
    };
    let event = match reader.field("kind")?.string()?.as_str() {
        "debug-graph" => {
            let inner = reader.field("event")?;
            SimulationPresentationEvent::DebugGraph {
                event: DebugGraphEvent {
                    value: inner.field("value")?.finite()?,
                    color: inner.field("color")?.integer(i64::MIN)?,
                },
                recipient: recipient.clone(),
            }
        }
        "presentation-owner" => {
            let inner = reader.field("event")?;
            let value = read_presentation_owner(&inner.field("owner")?)?;
            SimulationPresentationEvent::PresentationOwner {
                event: match inner.field("kind")?.choice(&["retired", "refreshed"])?.as_str() {
                    "retired" => PresentationOwnerEvent::Retired { owner: value },
                    _ => PresentationOwnerEvent::Refreshed { owner: value },
                },
            }
        }
        "q1" => SimulationPresentationEvent::Q1 { event: read_q1_event(&reader.field("event")?, owner)? },
        "q1-fog" => {
            let inner = reader.field("event")?;
            SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: read_optional_actor(&inner.field("player")?, owner)?,
                    transition: read_q1_fog_transition(&inner.field("transition")?)?,
                    sky_factor: inner.field("skyFactor")?.finite()?,
                },
            }
        }
        "q1-sky" => {
            let inner = reader.field("event")?;
            SimulationPresentationEvent::Q1Sky { event: Q1SkyEvent { name: inner.field("name")?.string()? } }
        }
        "q1-client" => SimulationPresentationEvent::Q1Client {
            event: read_q1_client_metadata(&reader.field("event")?)?,
        },
        "q1-session" => {
            let inner = reader.field("event")?;
            SimulationPresentationEvent::Q1Session {
                event: match inner.field("kind")?.choice(&["level-completed", "back-to-lobby"])?.as_str() {
                    "level-completed" => Q1SessionEvent::LevelCompleted,
                    _ => Q1SessionEvent::BackToLobby,
                },
            }
        }
        "music" => SimulationPresentationEvent::Music { event: read_music_event(&reader.field("event")?)? },
        "q1-level" => SimulationPresentationEvent::Q1Level {
            event: read_q1_intermission(&reader.field("event")?)?,
        },
        "view-reset" => SimulationPresentationEvent::ViewReset {
            reason: match reader.field("reason")?.choice(&["spawn", "teleport", "freeze", "source"])?.as_str() {
                "spawn" => ViewResetReason::Spawn,
                "teleport" => ViewResetReason::Teleport,
                "freeze" => ViewResetReason::Freeze,
                _ => ViewResetReason::Source,
            },
            actor: read_actor(&reader.field("actor")?, owner)?,
            angles: read_vector(&reader.field("angles")?)?,
        },
        "q2" => SimulationPresentationEvent::Q2 {
            event: read_q2_presentation_event(&reader.field("event")?, owner)?,
        },
        "q1-composition" => SimulationPresentationEvent::Q1Composition {
            event: read_q1_composition_event(&reader.field("event")?, owner)?,
        },
        "q2-weapon" => SimulationPresentationEvent::Q2Weapon {
            event: read_q2_weapon_event(&reader.field("event")?, owner)?,
        },
        "q2-composition" => SimulationPresentationEvent::Q2Composition {
            event: read_q2_composition_event(&reader.field("event")?, owner)?,
        },
        "q2-rerelease" => SimulationPresentationEvent::Q2Rerelease {
            event: read_q2_rerelease_event(&reader.field("event")?, owner)?,
        },
        "q2-player" => SimulationPresentationEvent::Q2Player {
            event: read_q2_player_event(&reader.field("event")?, owner)?,
        },
        "q3-character" => SimulationPresentationEvent::Q3Character {
            event: read_q3_character_event(&reader.field("event")?, owner)?,
        },
        "q3-source" => SimulationPresentationEvent::Q3Source {
            event: read_q3_source_event(&reader.field("event")?, owner)?,
        },
        _ => return reader.fail("unknown event variant"),
    };
    Ok(SimulationPresentation {
        sequence,
        content,
        seconds,
        owner: None,
        recipient: if matches!(event, SimulationPresentationEvent::DebugGraph { .. }) { None } else { recipient },
        source_entity,
        event,
    })
}

/// `writeEventSimulationPresentationEvent`.
pub fn write_simulation_presentation_event(value: &SimulationPresentation) -> Value {
    let mut inner = match &value.event {
        SimulationPresentationEvent::DebugGraph { event, recipient } => json!({
            "kind": "debug-graph",
            "event": { "kind": "sample", "value": event.value, "color": event.color },
            "content": value.content, "sequence": value.sequence, "seconds": value.seconds,
            "recipient": recipient.as_ref().map(wire_actor),
        }),
        SimulationPresentationEvent::PresentationOwner { event } => json!({
            "kind": "presentation-owner",
            "event": {
                "kind": match event { PresentationOwnerEvent::Retired { .. } => "retired", PresentationOwnerEvent::Refreshed { .. } => "refreshed" },
                "owner": write_presentation_owner(match event {
                    PresentationOwnerEvent::Retired { owner } => owner,
                    PresentationOwnerEvent::Refreshed { owner } => owner,
                }),
            },
            "content": value.content, "sequence": value.sequence, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1 { event } => json!({
            "kind": "q1", "event": write_q1_event(event), "sequence": value.sequence,
            "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Fog { event } => json!({
            "kind": "q1-fog",
            "event": {
                "kind": "transition", "player": event.player.as_ref().map(wire_actor),
                "transition": write_q1_fog_transition(&event.transition), "skyFactor": event.sky_factor,
            },
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Sky { event } => json!({
            "kind": "q1-sky", "event": { "kind": "skybox", "name": event.name },
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Client { event } => json!({
            "kind": "q1-client", "event": write_q1_client_metadata(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Session { event } => json!({
            "kind": "q1-session",
            "event": { "kind": match event { Q1SessionEvent::LevelCompleted => "level-completed", Q1SessionEvent::BackToLobby => "back-to-lobby" } },
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Music { event } => json!({
            "kind": "music", "event": write_music_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Level { event } => json!({
            "kind": "q1-level", "event": write_q1_intermission(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::ViewReset { reason, actor, angles } => json!({
            "kind": "view-reset",
            "reason": match reason {
                ViewResetReason::Spawn => "spawn",
                ViewResetReason::Teleport => "teleport",
                ViewResetReason::Freeze => "freeze",
                ViewResetReason::Source => "source",
            },
            "actor": wire_actor(actor), "angles": wire_vector(angles),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q2 { event } => json!({
            "kind": "q2", "event": write_q2_presentation_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q1Composition { event } => json!({
            "kind": "q1-composition", "event": write_q1_composition_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q2Weapon { event } => json!({
            "kind": "q2-weapon", "event": write_q2_weapon_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q2Composition { event } => json!({
            "kind": "q2-composition", "event": write_q2_composition_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q2Rerelease { event } => json!({
            "kind": "q2-rerelease", "event": write_q2_rerelease_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q2Player { event } => json!({
            "kind": "q2-player", "event": write_q2_player_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q3Character { event } => json!({
            "kind": "q3-character", "event": write_q3_character_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
        SimulationPresentationEvent::Q3Source { event } => json!({
            "kind": "q3-source", "event": write_q3_source_event(event),
            "sequence": value.sequence, "content": value.content, "seconds": value.seconds,
        }),
    };
    if let Some(source_entity) = &value.source_entity {
        inner["sourceEntity"] = match source_entity {
            Some(number) => json!(number),
            None => Value::Null,
        };
    }
    if let Some(recipient) = &value.recipient {
        if !matches!(value.event, SimulationPresentationEvent::DebugGraph { .. }) {
            inner["recipient"] = wire_actor(recipient);
        }
    }
    if let Some(owner) = &value.owner {
        inner["owner"] = write_presentation_owner(owner);
    }
    inner
}

/// `encodeUnifiedPresentationEvents`: bounded envelope.
pub fn encode_unified_presentation_events(events: &[SimulationPresentation]) -> Result<Vec<u8>, SaveFormatError> {
    if events.len() > 65536 {
        return Err(error("Too many unified events"));
    }
    let bytes = serde_json::to_vec(&events.iter().map(write_simulation_presentation_event).collect::<Vec<_>>())
        .map_err(|cause| error(cause.to_string()))?;
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(error("Unified events exceed byte limit"));
    }
    Ok(bytes)
}

/// `decodeUnifiedPresentationEvents`.
pub fn decode_unified_presentation_events(bytes: &[u8], owner: &IdentityOwner) -> Result<Vec<SimulationPresentation>, SaveFormatError> {
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(error("Unified events exceed byte limit"));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|cause| error(format!("invalid unified events json: {cause}")))?;
    let reader = SaveReader::new(&value);
    reader.list(|item| read_simulation_presentation_event(&item, owner))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_owner() -> IdentityOwner {
        quake_contracts::identity::create_identity_owner("events-test")
    }

    fn test_event(owner: &IdentityOwner) -> SimulationEvent {
        SimulationEvent {
            sequence: 1,
            time: SourceTime::Seconds(2.5),
            audience: EventAudience::Seat { seat: owner.seat(0) },
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::Print { level: 1, text: "hello".to_string() },
                source_presentation_sequence: None,
            },
        }
    }

    #[test]
    fn event_envelope_round_trip() {
        let owner = test_owner();
        let events = vec![test_event(&owner)];
        let bytes = encode_unified_events(&events).unwrap();
        let decoded = decode_unified_events(&bytes, &owner).unwrap();
        assert_eq!(decoded, events);
    }

    #[test]
    fn damage_payload_round_trip() {
        let owner = test_owner();
        let request = DamageRequest {
            attack: AttackProvenance {
                sequence: 1,
                time: SourceTime::Milliseconds(100.0),
                attacker: Some(owner.actor(1, 1)),
                inflictor: None,
                originating_projectile: None,
                weapon: Some("q2:weapon/rocketlauncher".to_string()),
                weapon_provider: "q2:game".to_string(),
                damage_powerup_owner: None,
                combat_provider: "q2:game".to_string(),
                inventory_provider: "q2:game".to_string(),
                movement_provider: "q2:game".to_string(),
                cause: AttackProvenanceCause::Q2 { means_of_death: 5, damage_flags: 0, native: None },
            },
            target: owner.actor(2, 1),
            amount: 20.0,
            knockback: 30.0,
            direction: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            point: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            delivery: "direct".to_string(),
        };
        let event = SimulationEvent {
            sequence: 2,
            time: SourceTime::Seconds(3.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Damage {
                outcome: DamageOutcome::Committed {
                    decision: DamageDecision {
                        request: request.clone(),
                        mutations: vec![DamageMutation::Health { before: 100.0, after: 80.0 }],
                        applied_damage: 20.0,
                        reaction: "pain".to_string(),
                        feedback: None,
                    },
                    survived: true,
                },
            },
        };
        let bytes = encode_unified_events(&[event.clone()]).unwrap();
        let decoded = decode_unified_events(&bytes, &owner).unwrap();
        assert_eq!(decoded, [event]);
    }

    #[test]
    fn q1_event_round_trip() {
        let owner = test_owner();
        let events = vec![
            Q1Event::StopSound { actor: owner.actor(1, 1), channel: 7.0 },
            Q1Event::Message {
                player: owner.actor(1, 1),
                text: "hi".to_string(),
                center: true,
                args: Some(vec![Q1MessageArg::Text("x".to_string()), Q1MessageArg::Number(2.5)]),
                parts: Some(vec![Q1MessagePart { text: "p".to_string(), args: None }]),
            },
            Q1Event::Weapon {
                player: owner.actor(1, 1),
                weapon: Q1Weapon::RoguePlasma,
                view_model: "v_pla.mdl".to_string(),
                frame: 1.0,
                punch: 0.5,
                attack: Some(Q1CharacterAttack::Axe { variant: 2 }),
            },
            Q1Event::Secret { actor: owner.actor(1, 1), total: 4.0, found: 1.0 },
            Q1Event::Beam { style: Q1BeamStyle::Grapple, actor: owner.actor(1, 1), start: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, end: Vec3 { x: 1.0, y: 2.0, z: 3.0 } },
            Q1Event::Powerup { player: owner.actor(1, 1), powerup: Q1Powerup::Quad, expires: 30.0 },
            Q1Event::Finale { text: "done".to_string(), stage: 3 },
            Q1Event::Achievement { player: Some(owner.actor(1, 1)), id: "q1:all-secrets".to_string() },
            Q1Event::Sound {
                origin: None,
                actor: owner.actor(1, 1),
                path: "p.wav".to_string(),
                channel: Q1SoundChannel::Slot(5),
                attenuation: 1.0,
                volume: 0.9,
            },
        ];
        for event in &events {
            let value = write_q1_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q1_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn q2_player_event_round_trip() {
        let owner = test_owner();
        let events = vec![
            Q2PlayerEvent::Print { target: Some(owner.actor(2, 1)), level: "chat".to_string(), text: "hi".to_string() },
            Q2PlayerEvent::View {
                actor: owner.actor(2, 1),
                view: Q2PlayerView {
                    angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    offset: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    kick_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    gun_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    gun_offset: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    blend: Vec4 { x: 0.1, y: 0.2, z: 0.3, w: 0.4 },
                    fov: 90.0,
                    underwater: false,
                    flashes: 0.0,
                    health: 100.0,
                    armor: 50.0,
                    ammo: 25.0,
                    score: 7.0,
                    selected_item: Some("q2:weapon/rocketlauncher".to_string()),
                    timer: Some(Q2ViewTimer { item: "q2:item/quad".to_string(), seconds: 12.0 }),
                    spectator: false,
                    layouts: 1.0,
                    help_icon: Some(true),
                },
            },
            Q2PlayerEvent::Scoreboard {
                actor: owner.actor(2, 1),
                rows: vec![Q2ScoreRow { slot: 0, name: "p".to_string(), score: 3.0, ping: 12.0, minutes: 4.0, spectator: false }],
                killer: None,
                reliable: true,
            },
            Q2PlayerEvent::Inventory {
                actor: owner.actor(2, 1),
                entries: vec![quake_contracts::gameplay::InventoryEntry {
                    item: "q2:weapon/rocketlauncher".to_string(),
                    count: 5,
                    capacity: 50,
                    count_policy: Some(quake_contracts::gameplay::InventoryCountPolicy::SourceCounter {
                        arithmetic: quake_contracts::gameplay::SourceArithmetic::Binary64,
                    }),
                }],
                visible: Some(true),
                selected: Some("q2:weapon/rocketlauncher".to_string()),
                labels: vec![("q2:weapon/rocketlauncher".to_string(), "rocket".to_string())],
            },
            Q2PlayerEvent::Chase { actor: owner.actor(2, 1), target: Some(owner.actor(2, 1)) },
        ];
        for event in &events {
            let value = write_q2_player_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q2_player_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn q3_character_event_round_trip() {
        let owner = test_owner();
        let event = Q3CharacterEvent {
            actor: owner.actor(3, 1),
            sequence: 9,
            time_milliseconds: 123.5,
            event: 4,
            parameter: -1,
        };
        let value = write_q3_character_event(&event);
        let bytes = serde_json::to_vec(&value).unwrap();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap();
        let reader = SaveReader::new(&parsed);
        assert_eq!(read_q3_character_event(&reader, &owner).unwrap(), event);
    }

    fn test_player_state() -> quake_contracts::protocol::Q3PlayerState {
        quake_contracts::protocol::Q3PlayerState {
            command_time_milliseconds: 100,
            movement_type: 0,
            bob_cycle: 1,
            movement_flags: 2,
            movement_time_milliseconds: 3,
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            weapon_time_milliseconds: 4,
            gravity: 800.0,
            speed: 320,
            delta_angle_words: [1, 2, 3],
            ground_entity_number: -1,
            legs_timer_milliseconds: 5,
            legs_animation: 6,
            torso_timer_milliseconds: 7,
            torso_animation: 8,
            movement_direction: 9,
            grapple_point: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            flags: 0,
            event_sequence: 10,
            events: [11, 12],
            event_parameters: [13, 14],
            external_event: 15,
            external_event_parameter: 16,
            external_event_time_milliseconds: 17,
            client_number: 2,
            weapon: 7,
            weapon_state: 1,
            view_angles: Vec3 { x: 0.0, y: 90.0, z: 0.0 },
            view_height: 64.0,
            damage_event: 0,
            damage_yaw: 0.0,
            damage_pitch: 0.0,
            damage_count: 0,
            stats: (0..16).collect(),
            persistent: vec![0; 16],
            powerups: vec![0; 16],
            ammo: vec![0; 16],
            generic1: 0,
            loop_sound: 0,
            jump_pad_entity: -1,
            ping_milliseconds: 32,
            movement_frame_count: 0,
            jump_pad_frame: 0,
            entity_event_sequence: 0,
        }
    }

    #[test]
    fn q3_player_state_bytes_round_trip() {
        let state = test_player_state();
        let bytes = write_q3_player_state_bytes(&state);
        assert_eq!(bytes.len(), 468);
        let value = Value::Array(bytes.iter().map(|item| json!(item)).collect());
        let reader = SaveReader::new(&value);
        let decoded = read_q3_player_state_bytes(&reader).unwrap();
        assert_eq!(decoded, state);
    }

    #[test]
    fn q3_player_state_bytes_rejects_bad_length() {
        let value = json!([1, 2, 3]);
        let reader = SaveReader::new(&value);
        assert!(read_q3_player_state_bytes(&reader).is_err());
    }

    #[test]
    fn presentation_envelope_round_trip() {
        let owner = test_owner();
        let content = "q1:id1:base:1".to_string();
        let events = vec![
            SimulationPresentation {
                sequence: 1,
                content: content.clone(),
                seconds: 2.0,
                owner: Some(quake_contracts::presentation::PresentationOwner {
                    provider: "q1:base".to_string(),
                    generation: 2,
                }),
                recipient: Some(owner.actor(1, 1)),
                source_entity: Some(Some(3.0)),
                event: SimulationPresentationEvent::Q1 {
                    event: Q1Event::ServerCommand { text: "say hi".to_string() },
                },
            },
            SimulationPresentation {
                sequence: 2,
                content: content.clone(),
                seconds: 3.0,
                owner: None,
                recipient: None,
                source_entity: Some(None),
                event: SimulationPresentationEvent::Q1Fog {
                    event: Q1FogEvent {
                        player: None,
                        transition: Q1FogTransition {
                            previous: quake_contracts::session::Q1Fog { density: 0.0, color: Vec3 { x: 0.0, y: 0.0, z: 0.0 } },
                            target: quake_contracts::session::Q1Fog { density: 0.5, color: Vec3 { x: 0.1, y: 0.2, z: 0.3 } },
                            start: 1.0,
                            duration: 2.0,
                        },
                        sky_factor: 0.25,
                    },
                },
            },
            SimulationPresentation {
                sequence: 3,
                content: content.clone(),
                seconds: 4.0,
                owner: None,
                recipient: Some(owner.actor(2, 1)),
                source_entity: None,
                event: SimulationPresentationEvent::Q1Client {
                    event: Q1ClientMetadataEvent {
                        kind: quake_contracts::session::Q1ClientMetadataEventKind::Colors,
                        slot: 1,
                        value: quake_contracts::session::Q1ClientMetadataValue::Integer(-5),
                    },
                },
            },
            SimulationPresentation {
                sequence: 4,
                content: content.clone(),
                seconds: 5.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::Music { event: MusicEvent::CdTrack { track: 12.0 } },
            },
            SimulationPresentation {
                sequence: 5,
                content: content.clone(),
                seconds: 6.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::Q1Level { event: Q1IntermissionResult::Travel { map: "q1:base".to_string() } },
            },
            SimulationPresentation {
                sequence: 6,
                content: content.clone(),
                seconds: 7.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::ViewReset {
                    reason: ViewResetReason::Teleport,
                    actor: owner.actor(1, 1),
                    angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                },
            },
            SimulationPresentation {
                sequence: 7,
                content: content.clone(),
                seconds: 8.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::DebugGraph {
                    event: quake_contracts::session::DebugGraphEvent { value: 0.5, color: 16777215 },
                    recipient: Some(owner.actor(1, 1)),
                },
            },
            SimulationPresentation {
                sequence: 8,
                content: content.clone(),
                seconds: 9.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::Q3Source {
                    event: Q3SourceEvent::PlayerEvent {
                        actor: owner.actor(1, 1),
                        module: ModuleRecord {
                            id: "q3:base".to_string(),
                            artifact_path: "vm/q3mod.qvm".to_string(),
                            digest: format!("sha256:{}", "a".repeat(64)),
                            revision: "1".to_string(),
                        },
                        abi_profile: Q3AbiProfile::Modern,
                        player_state: test_player_state(),
                        event: 4,
                        parameter: -7,
                        sequence: Q3Sequence::External { time: 100 },
                        origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        time: 10.0,
                    },
                },
            },
            SimulationPresentation {
                sequence: 9,
                content: content.clone(),
                seconds: 11.0,
                owner: None,
                recipient: None,
                source_entity: None,
                event: SimulationPresentationEvent::Q3Source {
                    event: Q3SourceEvent::Configstring { index: 3.0, value: "v".to_string() },
                },
            },
        ];
        let bytes = encode_unified_presentation_events(&events).unwrap();
        let decoded = decode_unified_presentation_events(&bytes, &owner).unwrap();
        assert_eq!(decoded, events);
    }

    #[test]
    fn presentation_envelope_rejects_bad_content() {
        let owner = test_owner();
        let value = json!([{
            "kind": "music",
            "event": { "kind": "pause", "paused": true },
            "content": "bad",
            "sequence": 1, "seconds": 0.0,
        }]);
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(decode_unified_presentation_events(&bytes, &owner).is_err());
    }

    #[test]
    fn q2_presentation_event_round_trip() {
        let owner = test_owner();
        let events = vec![
            Q2PresentationEvent::Model {
                actor: owner.actor(1, 1),
                path: "models/x.md2".to_string(),
                attached_models: vec!["models/y.md2".to_string()],
                frame: 1.0, old_frame: 2.0, scale: 1.0, alpha: 0.5,
                skin: 0.0, effects: 0.0, render_flags: 0.0,
            },
            Q2PresentationEvent::Sound {
                actor: None,
                origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                path: "p.wav".to_string(),
                channel: 1.0, volume: 0.9, attenuation: 1.0, reliable: true,
                loop_: Q2PresentationSoundLoop::Once,
                loop_owner: Some("q2:base".to_string()),
                local: Some(false),
            },
            Q2PresentationEvent::Centerprint {
                actor: owner.actor(1, 1),
                text: "go".to_string(),
                instant: Some(true),
                duration_seconds: None,
            },
            Q2PresentationEvent::Poi {
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                message: "m".to_string(),
                fields: vec![("k".to_string(), "v".to_string())],
            },
            Q2PresentationEvent::DynamicLight {
                actor: owner.actor(2, 1),
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                color: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
                visible: true,
                radius: 100.0, intensity: 1.0, resolution: 0.5,
                fade_start: 10.0, fade_end: 20.0, lightstyle: 0.0,
                cone: Some(Q2LightCone { direction: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, cos_half_angle: 0.7 }),
            },
            Q2PresentationEvent::Pickup {
                player: owner.actor(1, 1),
                item: "q2:weapon/rocketlauncher".to_string(),
                icon: "i".to_string(),
                name: "n".to_string(),
            },
            Q2PresentationEvent::MonsterBeam {
                effect: "medic".to_string(),
                actor: owner.actor(3, 1),
                start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                end: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            },
        ];
        for event in &events {
            let value = write_q2_presentation_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q2_presentation_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn q2_weapon_event_round_trip() {
        let owner = test_owner();
        let events = vec![
            Q2WeaponEvent::ViewWeapon {
                actor: owner.actor(1, 1),
                weapon: Some("w".to_string()),
                model: "m".to_string(),
                player_model: 1.0, frame: 2.0, skin: 0.0, rate: 3.0,
                kick_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                kick_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            },
            Q2WeaponEvent::Beam {
                effect: "rail".to_string(),
                actor: None,
                start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                end: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
                duration: 0.1,
            },
        ];
        for event in &events {
            let value = write_q2_weapon_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q2_weapon_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn q2_rerelease_event_round_trip() {
        let owner = test_owner();
        let events = vec![
            Q2RereleaseEvent::DebugShapes {
                lines: vec![DebugLine {
                    start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    end: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
                    color: Vec4 { x: 1.0, y: 0.0, z: 0.0, w: 1.0 },
                    depth_test: true,
                }],
                lifetime_milliseconds: 100.0,
            },
            Q2RereleaseEvent::WorldText {
                text: WorldTextInput {
                    text: "hi".to_string(),
                    origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
                    cell_size: 2.0,
                    distance_cull_factor: Some(100.0),
                    orientation: WorldTextOrientation::Fixed { angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 } },
                    depth_test: false,
                    font: "classic".to_string(),
                },
                lifetime: 5.0,
            },
            Q2RereleaseEvent::Fog {
                actor: owner.actor(1, 1),
                value: Q2FogState {
                    fog: Q2Fog { density: 0.1, color: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, sky_factor: 0.0 },
                    height_fog: Q2HeightFog {
                        start_color: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        start_distance: 0.0,
                        end_color: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
                        end_distance: 100.0,
                        falloff: 0.5,
                        density: 0.2,
                    },
                },
                transition_milliseconds: 200.0,
            },
            Q2RereleaseEvent::EndOfUnit {
                levels: vec![Q2RereleaseLevelEntry {
                    map: "q2:base".to_string(),
                    name: "m".to_string(),
                    visit_order: 1.0,
                    total_secrets: 2.0,
                    found_secrets: 1.0,
                    total_monsters: 3.0,
                    killed_monsters: 2.0,
                    time: 60.0,
                }],
                button_time: 10.0,
            },
            Q2RereleaseEvent::Autosave,
            Q2RereleaseEvent::ItemVisibility { actor: owner.actor(1, 1), item: owner.actor(2, 1), visible: true },
        ];
        for event in &events {
            let value = write_q2_rerelease_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q2_rerelease_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn composition_event_round_trip() {
        let owner = test_owner();
        let q1_events = vec![
            Q1CompositionEvent::Addon { event: Q1AddonEvent::Lightning {
                actor: owner.actor(1, 1),
                style: 2,
                start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                end: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            } },
            Q1CompositionEvent::Client { client: Q1ClientSnapshot {
                actor: owner.actor(1, 1),
                slot: 0.0,
                name: "p".to_string(),
                frags: 1.0,
                shirt: 2.0,
                pants: 3.0,
                team: 0.0,
                observer: false,
                no_target: false,
                userinfo: vec![("skin".to_string(), "male".to_string())],
            } },
            Q1CompositionEvent::Prompt {
                actor: owner.actor(1, 1),
                title: "t".to_string(),
                choices: vec![("a".to_string(), 1.0)],
            },
            Q1CompositionEvent::LevelPresentation { event: Q1SourceFinale::Finale { text: "done".to_string(), track: 12.0 } },
            Q1CompositionEvent::CtfStatus {
                actor: owner.actor(1, 1),
                status: CtfStatus { red: 1.0, blue: 2.0, flags: 0.0, rune_items: 0.0 },
            },
        ];
        for event in &q1_events {
            let value = write_q1_composition_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q1_composition_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
        let q2_events = vec![
            Q2CompositionEvent::Ctf { event: Q2CtfEvent::Scoreboard {
                actor: owner.actor(1, 1),
                red: vec![Q2CtfScoreRow { slot: 0.0, name: "p".to_string(), score: 1.0, ping: 2.0, carried_flag: Some(1) }],
                blue: vec![],
                spectators: vec![],
                captures: (3.0, 4.0),
                totals: (5.0, 6.0),
                layout: "l".to_string(),
            } },
            Q2CompositionEvent::Ctf { event: Q2CtfEvent::Hud {
                actor: owner.actor(1, 1),
                captures: (1.0, 2.0),
                flag_states: ("base".to_string(), "dropped".to_string()),
                team: 0,
                carried_flag: Some(2),
                tech: Some("item_tech1".to_string()),
                id_target: Some(owner.actor(2, 1)),
                blink_team: None,
                match_: "m".to_string(),
            } },
            Q2CompositionEvent::Lmctf { event: LmctfEvent::Scoreboard {
                actor: owner.actor(1, 1),
                rows: vec![LmctfScoreRow { actor: owner.actor(2, 1), slot: 0.0, name: "p".to_string(), team: 1, score: 3.0, ping: 4.0 }],
                layout: "l".to_string(),
            } },
            Q2CompositionEvent::MissionpackPlayer { event: Q2MissionPackPlayerEffect::SphereCamera {
                actor: owner.actor(1, 1),
                sphere: None,
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            } },
            Q2CompositionEvent::MissionpackEntity { event: Q2MissionPackEntityEvent::Steam {
                id: 1.0,
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                direction: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                count: 2.0, color: 3.0, speed: 4.0, milliseconds: 100.0,
            } },
        ];
        for event in &q2_events {
            let value = write_q2_composition_event(event);
            let bytes = serde_json::to_vec(&value).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let reader = SaveReader::new(&parsed);
            let decoded = read_q2_composition_event(&reader, &owner).unwrap();
            assert_eq!(&decoded, event);
        }
    }

    #[test]
    fn transition_and_sound_shapes() {
        let owner = test_owner();
        let travel = SimulationEvent {
            sequence: 1,
            time: SourceTime::Seconds(0.0),
            audience: EventAudience::Client { client: owner.client(0, 1) },
            payload: SimulationEventPayload::Transition {
                decision: TransitionDecision::Travel {
                    map: "q2:base".to_string(),
                    spawn_point: "start".to_string(),
                    complete_campaign: false,
                },
            },
        };
        let sound = SimulationEvent {
            sequence: 2,
            time: SourceTime::Seconds(1.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Sound {
                resource: format!("resource:unified:{}", "ab".repeat(32)),
                actor: Some(owner.actor(1, 1)),
                origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                channel: 1.0,
                volume: 0.8,
                attenuation: 1.0,
            },
        };
        let bytes = encode_unified_events(&[travel.clone(), sound.clone()]).unwrap();
        let decoded = decode_unified_events(&bytes, &owner).unwrap();
        assert_eq!(decoded, [travel, sound]);
    }
}
