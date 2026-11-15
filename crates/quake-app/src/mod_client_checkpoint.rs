// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod-client command checkpoints.
//! Port of `src/app/bootstrap/simulation/mod-client-checkpoint.ts`:
//! capture and restore one retained client command per live client.

use quake_contracts::identity::{ActorId, ClientId, IdentityOwner};
use quake_contracts::session::{ActorCommandAngleSpace, CommandSource, ModClientCommand};
use quake_contracts::time::SourceTime;
use quake_persistence::q1_foundation::read_saved_actor;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_profiles::read_time;
use quake_persistence::save_value::{namespaced, SaveFormatError, SaveReader};
use quake_persistence::unified_control::{read_arsenal, read_command, write_arsenal, write_command};
use serde_json::{json, Value};

fn source_value(source: &CommandSource) -> Value {
    match source {
        CommandSource::LocalSeat { seat, .. } => json!({"kind": "local-seat", "seat": seat.index()}),
        CommandSource::RemoteClient { .. } => json!({"kind": "remote-client"}),
        CommandSource::Bot { provider } => json!({"kind": "bot", "provider": provider}),
    }
}

fn time_value(time: SourceTime) -> Value {
    match time {
        SourceTime::Seconds(value) => json!({"kind": "seconds", "value": value}),
        SourceTime::Milliseconds(value) => json!({"kind": "milliseconds", "value": value}),
    }
}

/// `captureModClientCommand`.
pub fn capture_mod_client_command(value: &ModClientCommand, client: &ClientId) -> Value {
    let input = &value.input;
    json!({
        "actor": {
            "slot": input.actor.slot() as i64,
            "generation": input.actor.generation() as i64,
        },
        "client": {
            "slot": client.slot(),
            "generation": client.generation(),
        },
        "time": time_value(value.time),
        "source": source_value(&input.source),
        "sequence": input.sequence,
        "command": write_command(&input.command),
        "arsenal": input.arsenal.as_ref().map(write_arsenal).unwrap_or(Value::Null),
    })
}

/// `readModClientCommands`: restore retained commands by live actor/client.
pub fn read_mod_client_commands(
    reader: &SaveReader<'_>,
    identity: &IdentityOwner,
    actor: &dyn Fn(&SavedActorId) -> ActorId,
    client: &dyn Fn(&ActorId) -> Option<ClientId>,
) -> Result<Vec<ModClientCommand>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(Vec::new());
    }
    let values = reader.list(|entry| {
        let saved_actor = read_saved_actor(&entry.field("actor")?)?;
        let resolved_actor = actor(&saved_actor);
        let saved_client = entry.field("client")?;
        let saved_slot = saved_client.field("slot")?.integer(0)?;
        saved_client.field("generation")?.integer(0)?;
        let Some(resolved_client) = client(&resolved_actor) else {
            return entry.fail("Saved command requires one live restored client");
        };
        if resolved_client.slot() as i64 != saved_slot {
            return entry.fail("Saved command requires one live restored client");
        }
        let owner = entry.field("source")?;
        let kind = owner.field("kind")?.choice(&["local-seat", "remote-client", "bot"])?;
        let source = match kind.as_str() {
            "local-seat" => CommandSource::LocalSeat {
                client: resolved_client,
                seat: identity.seat(owner.field("seat")?.integer(0)? as u32),
            },
            "remote-client" => CommandSource::RemoteClient {
                client: resolved_client,
            },
            _ => CommandSource::Bot {
                provider: namespaced(&owner.field("provider")?)?,
            },
        };
        let arsenal = entry.field("arsenal")?.nullable(|value| read_arsenal(&value))?;
        Ok(ModClientCommand {
            input: quake_contracts::session::ActorCommand {
                actor: resolved_actor,
                source,
                sequence: entry.field("sequence")?.integer(0)? as f64,
                angle_space: Some(ActorCommandAngleSpace::Absolute),
                command: read_command(&entry.field("command")?)?,
                arsenal,
            },
            time: read_time(&entry.field("time")?)?,
        })
    })?;
    let mut seen: Vec<ActorId> = Vec::new();
    for command in &values {
        if seen.iter().any(|previous| previous.equals(&command.input.actor)) {
            return reader.fail("Saved command requires one live restored client");
        }
        seen.push(command.input.actor.clone());
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::protocol::{Q1UserCommand, UserCommand};

    #[test]
    fn capture_and_restore_round_trip() {
        let owner = create_identity_owner("mod-client");
        let actor = owner.actor(4, 1);
        let client = owner.client(2, 3);
        let value = ModClientCommand {
            input: quake_contracts::session::ActorCommand {
                actor: actor.clone(),
                source: CommandSource::Bot { provider: "p:bot".to_string() },
                sequence: 7.0,
                angle_space: None,
                command: UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 1.5,
                    view_angles: quake_contracts::math::Vec3 { x: 90.0, y: 0.0, z: 0.0 },
                    forward_move: 320.0,
                    side_move: 0.0,
                    up_move: 0.0,
                    buttons: 1.0,
                    impulse: 0.0,
                }),
                arsenal: None,
            },
            time: SourceTime::Seconds(1.5),
        };
        let captured = capture_mod_client_command(&value, &client);
        assert_eq!(captured["actor"], json!({"slot": 4, "generation": 1}));
        assert_eq!(captured["client"], json!({"slot": 2, "generation": 3}));
        assert_eq!(captured["source"]["kind"], json!("bot"));
        assert_eq!(captured["command"]["kind"], json!("q1-netquake"));

        let restored = read_mod_client_commands(
            &SaveReader::with_path(&json!([captured]), "modClientCommands"),
            &owner,
            &|saved| if saved.slot == 4 { actor.clone() } else { owner.actor(9, 0) },
            &|resolved| if resolved.equals(&actor) { Some(client.clone()) } else { None },
        )
        .unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].input.actor, actor);
        assert_eq!(restored[0].input.angle_space, Some(ActorCommandAngleSpace::Absolute));
        assert_eq!(restored[0].input.sequence, 7.0);
        assert_eq!(restored[0].input.command, value.input.command);
        assert!(matches!(restored[0].time, SourceTime::Seconds(seconds) if seconds == 1.5));
    }

    #[test]
    fn restore_rejects_duplicate_live_actor() {
        let owner = create_identity_owner("duplicate");
        let actor = owner.actor(4, 1);
        let client = owner.client(2, 3);
        let value = ModClientCommand {
            input: quake_contracts::session::ActorCommand {
                actor: actor.clone(),
                source: CommandSource::RemoteClient { client: client.clone() },
                sequence: 1.0,
                angle_space: None,
                command: UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: quake_contracts::math::Vec3::default(),
                    forward_move: 0.0,
                    side_move: 0.0,
                    up_move: 0.0,
                    buttons: 0.0,
                    impulse: 0.0,
                }),
                arsenal: None,
            },
            time: SourceTime::Seconds(0.0),
        };
        let captured = capture_mod_client_command(&value, &client);
        let error = read_mod_client_commands(
            &SaveReader::with_path(&json!([captured.clone(), captured]), "modClientCommands"),
            &owner,
            &|_| actor.clone(),
            &|_| Some(client.clone()),
        )
        .unwrap_err();
        assert!(error.message.contains("Saved command requires one live restored client"));
    }
}
