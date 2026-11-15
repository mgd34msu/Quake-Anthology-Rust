// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified-mode control and input codecs.
//! Ports of `unifiedCommandInBounds`, `readCommand`, `readArsenal`,
//! `encodeUnifiedInputs`, `decodeUnifiedInputs`, and the handshake
//! codecs in `src/app/bootstrap/network/unified-control.ts`. The
//! `qts-control` codec (with its composition reader) stays host-side
//! with the unified composition negotiation.

use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader};
use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::protocol::{
    AngleWords, Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand, UserCommand,
};
use serde_json::{json, Value};

/// `UnifiedInput`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInput {
    pub sequence: i64,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// `UnifiedInputBatch`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInputBatch {
    pub epoch: i64,
    pub commands: Vec<UnifiedInput>,
}

/// `UnifiedHandshake`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedHandshake {
    Hello { nonce: String },
    Challenge { nonce: String, token: String },
    Connect { nonce: String, token: String },
}

fn bounded(reader: &SaveReader<'_>, minimum: i64, maximum: i64) -> Result<i64, SaveFormatError> {
    let value = reader.integer(minimum)?;
    if value <= maximum {
        Ok(value)
    } else {
        reader.fail("number exceeds protocol limit")
    }
}

fn string(reader: &SaveReader<'_>, maximum: usize) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    if value.len() <= maximum && !value.contains('\0') {
        Ok(value)
    } else {
        reader.fail("invalid protocol string")
    }
}

fn token(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = string(reader, 32)?;
    if value.len() == 32 && value.chars().all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()) {
        Ok(value)
    } else {
        reader.fail("invalid connection token")
    }
}

fn vector(reader: &SaveReader<'_>) -> Result<(f64, f64, f64), SaveFormatError> {
    Ok((
        reader.field("x")?.finite()?,
        reader.field("y")?.finite()?,
        reader.field("z")?.finite()?,
    ))
}

fn angles(reader: &SaveReader<'_>) -> Result<AngleWords, SaveFormatError> {
    let values = reader.list(|item| bounded(&item, -2147483648, 2147483647))?;
    if values.len() != 3 {
        return reader.fail("expected three command angles");
    }
    Ok([values[0] as i32, values[1] as i32, values[2] as i32])
}

const Q3_AXIS_MINIMUM: i64 = -128;
const Q3_AXIS_MAXIMUM: i64 = 127;
const COMMAND_DURATION_MAXIMUM: i64 = 255;

/// `unifiedCommandInBounds`.
pub fn unified_command_in_bounds(command: &UserCommand) -> bool {
    fn duration(milliseconds: f64) -> bool {
        milliseconds.fract().abs() < f64::EPSILON && milliseconds >= 0.0 && milliseconds <= COMMAND_DURATION_MAXIMUM as f64
    }
    match command {
        UserCommand::Q3(q3) => [q3.forward_move, q3.right_move, q3.up_move].iter().all(|axis| {
            axis.fract().abs() < f64::EPSILON && *axis >= Q3_AXIS_MINIMUM as f64 && *axis <= Q3_AXIS_MAXIMUM as f64
        }),
        UserCommand::Q1Quakeworld(command) => duration(command.milliseconds),
        UserCommand::Q2Classic(command) => duration(command.milliseconds),
        UserCommand::Q2Rerelease(command) => duration(command.milliseconds),
        UserCommand::Q1Netquake(_) => true,
    }
}

pub fn read_command(reader: &SaveReader<'_>) -> Result<UserCommand, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1-netquake", "q1-quakeworld", "q2-classic", "q2-rerelease", "q3"])?;
    let buttons = bounded(&reader.field("buttons")?, 0, 4294967295)? as f64;
    let movement = |reader: &SaveReader<'_>, name: &str| -> Result<f64, SaveFormatError> {
        bounded(&reader.field(name)?, -32768, 32767).map(|value| value as f64)
    };
    let q3_movement = |reader: &SaveReader<'_>, name: &str| -> Result<f64, SaveFormatError> {
        bounded(&reader.field(name)?, Q3_AXIS_MINIMUM, Q3_AXIS_MAXIMUM).map(|value| value as f64)
    };
    if kind == "q3" {
        return Ok(UserCommand::Q3(Q3UserCommand {
            buttons,
            server_time_milliseconds: bounded(&reader.field("serverTimeMilliseconds")?, 0, 2147483647)? as f64,
            angle_words: angles(&reader.field("angleWords")?)?,
            weapon: bounded(&reader.field("weapon")?, 0, 255)? as f64,
            forward_move: q3_movement(reader, "forwardMove")?,
            right_move: q3_movement(reader, "rightMove")?,
            up_move: q3_movement(reader, "upMove")?,
        }));
    }
    if kind == "q2-rerelease" {
        let (x, y, z) = vector(&reader.field("angles")?)?;
        return Ok(UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            buttons,
            milliseconds: bounded(&reader.field("milliseconds")?, 0, COMMAND_DURATION_MAXIMUM)? as f64,
            angles: quake_contracts::math::Vec3 { x: x as f32, y: y as f32, z: z as f32 },
            forward_move: reader.field("forwardMove")?.finite()?,
            side_move: reader.field("sideMove")?.finite()?,
            server_frame: bounded(&reader.field("serverFrame")?, -1, 2147483647)? as f64,
        }));
    }
    let forward_move = movement(reader, "forwardMove")?;
    let side_move = movement(reader, "sideMove")?;
    let up_move = movement(reader, "upMove")?;
    let impulse = bounded(&reader.field("impulse")?, 0, 255)? as f64;
    if kind == "q1-netquake" {
        let (x, y, z) = vector(&reader.field("viewAngles")?)?;
        return Ok(UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: reader.field("acknowledgedServerTimeSeconds")?.finite()?,
            view_angles: quake_contracts::math::Vec3 { x: x as f32, y: y as f32, z: z as f32 },
            forward_move,
            side_move,
            up_move,
            buttons,
            impulse,
        }));
    }
    let milliseconds = bounded(&reader.field("milliseconds")?, 0, COMMAND_DURATION_MAXIMUM)? as f64;
    if kind == "q1-quakeworld" {
        let (x, y, z) = vector(&reader.field("angles")?)?;
        return Ok(UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds,
            angles: quake_contracts::math::Vec3 { x: x as f32, y: y as f32, z: z as f32 },
            forward_move,
            side_move,
            up_move,
            buttons,
            impulse,
        }));
    }
    Ok(UserCommand::Q2Classic(Q2UserCommand {
        milliseconds,
        angle_shorts: angles(&reader.field("angleShorts")?)?,
        forward_move,
        side_move,
        up_move,
        buttons,
        impulse,
        light_level: bounded(&reader.field("lightLevel")?, 0, 255)? as f64,
    }))
}

pub fn read_arsenal(reader: &SaveReader<'_>) -> Result<ArsenalIntent, SaveFormatError> {
    let impulse = match reader.field("impulse")?.raw() {
        None => None,
        Some(_) => Some(bounded(&reader.field("impulse")?, 0, 255)? as f64),
    };
    Ok(ArsenalIntent {
        provider: namespaced(&reader.field("provider")?)?,
        weapon: reader.field("weapon")?.nullable(|r| namespaced(&r))?,
        use_holdable: reader.field("useHoldable")?.boolean()?,
        impulse,
    })
}

pub fn write_command(command: &UserCommand) -> Value {
    match command {
        UserCommand::Q3(q3) => json!({
            "kind": "q3",
            "buttons": q3.buttons,
            "serverTimeMilliseconds": q3.server_time_milliseconds,
            "angleWords": q3.angle_words,
            "weapon": q3.weapon,
            "forwardMove": q3.forward_move,
            "rightMove": q3.right_move,
            "upMove": q3.up_move,
        }),
        UserCommand::Q2Rerelease(q2) => json!({
            "kind": "q2-rerelease",
            "buttons": q2.buttons,
            "milliseconds": q2.milliseconds,
            "angles": {"x": q2.angles.x, "y": q2.angles.y, "z": q2.angles.z},
            "forwardMove": q2.forward_move,
            "sideMove": q2.side_move,
            "serverFrame": q2.server_frame,
        }),
        UserCommand::Q1Netquake(q1) => json!({
            "kind": "q1-netquake",
            "buttons": q1.buttons,
            "forwardMove": q1.forward_move,
            "sideMove": q1.side_move,
            "upMove": q1.up_move,
            "impulse": q1.impulse,
            "acknowledgedServerTimeSeconds": q1.acknowledged_server_time_seconds,
            "viewAngles": {"x": q1.view_angles.x, "y": q1.view_angles.y, "z": q1.view_angles.z},
        }),
        UserCommand::Q1Quakeworld(qw) => json!({
            "kind": "q1-quakeworld",
            "buttons": qw.buttons,
            "forwardMove": qw.forward_move,
            "sideMove": qw.side_move,
            "upMove": qw.up_move,
            "impulse": qw.impulse,
            "milliseconds": qw.milliseconds,
            "angles": {"x": qw.angles.x, "y": qw.angles.y, "z": qw.angles.z},
        }),
        UserCommand::Q2Classic(q2) => json!({
            "kind": "q2-classic",
            "buttons": q2.buttons,
            "forwardMove": q2.forward_move,
            "sideMove": q2.side_move,
            "upMove": q2.up_move,
            "impulse": q2.impulse,
            "milliseconds": q2.milliseconds,
            "angleShorts": q2.angle_shorts,
            "lightLevel": q2.light_level,
        }),
    }
}

pub fn write_arsenal(arsenal: &ArsenalIntent) -> Value {
    let mut value = json!({
        "provider": arsenal.provider,
        "weapon": null,
        "useHoldable": arsenal.use_holdable,
    });
    if let Some(weapon) = &arsenal.weapon {
        value["weapon"] = json!(weapon);
    }
    if let Some(impulse) = arsenal.impulse {
        value["impulse"] = json!(impulse);
    }
    value
}

/// Decodes the envelope and checks the schema/version literals
/// (`reader` in `unified-control.ts`).
fn open_envelope(bytes: &[u8], schema: &str, maximum: usize) -> Result<Value, SaveFormatError> {
    if bytes.len() > maximum {
        return Err(SaveFormatError { path: schema.to_string(), message: "protocol limit exceeded".to_string() });
    }
    let value = decode_checkpoint_value(bytes)?;
    let reader = SaveReader::with_path(&value, schema);
    reader.field("schema")?.literal_string(schema)?;
    reader.field("version")?.literal_i64(1)?;
    Ok(value)
}

fn inner_reader<'a>(value: &'a Value, schema: &str) -> Result<SaveReader<'a>, SaveFormatError> {
    SaveReader::with_path(value, schema).field("value")
}

/// `encodeUnifiedInputs`.
pub fn encode_unified_inputs(value: &UnifiedInputBatch) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&json!({
        "schema": "qts-input",
        "version": 1,
        "value": {
            "epoch": value.epoch,
            "commands": value.commands.iter().map(|input| {
                let mut entry = json!({
                    "sequence": input.sequence,
                    "command": write_command(&input.command),
                });
                if let Some(arsenal) = &input.arsenal {
                    entry["arsenal"] = write_arsenal(arsenal);
                }
                entry
            }).collect::<Vec<_>>(),
        },
    }))
}

/// `decodeUnifiedInputs`.
pub fn decode_unified_inputs(bytes: &[u8]) -> Result<UnifiedInputBatch, SaveFormatError> {
    let value = open_envelope(bytes, "qts-input", 65536)?;
    let reader = inner_reader(&value, "qts-input")?;
    let commands = reader.field("commands")?.list(|entry| {
        let arsenal = match entry.field("arsenal")?.raw() {
            None => None,
            Some(_) => Some(read_arsenal(&entry.field("arsenal")?)?),
        };
        Ok(UnifiedInput {
            sequence: entry.field("sequence")?.integer(0)?,
            command: read_command(&entry.field("command")?)?,
            arsenal,
        })
    })?;
    if commands.len() > 64 {
        return reader.fail("too many input commands");
    }
    Ok(UnifiedInputBatch { epoch: bounded(&reader.field("epoch")?, 1, 4294967295)?, commands })
}

/// `encodeUnifiedHandshake`.
pub fn encode_unified_handshake(value: &UnifiedHandshake) -> Result<Vec<u8>, SaveFormatError> {
    let body = match value {
        UnifiedHandshake::Hello { nonce } => json!({"kind": "hello", "nonce": nonce}),
        UnifiedHandshake::Challenge { nonce, token } => {
            json!({"kind": "challenge", "nonce": nonce, "token": token})
        }
        UnifiedHandshake::Connect { nonce, token } => {
            json!({"kind": "connect", "nonce": nonce, "token": token})
        }
    };
    encode_checkpoint_value(&json!({"schema": "qts-connect", "version": 1, "value": body}))
}

/// `decodeUnifiedHandshake`.
pub fn decode_unified_handshake(bytes: &[u8]) -> Option<UnifiedHandshake> {
    if bytes.len() > 512 {
        return None;
    }
    let value = open_envelope(bytes, "qts-connect", 512).ok()?;
    let reader = inner_reader(&value, "qts-connect").ok()?;
    let kind = reader.field("kind").ok()?.choice(&["hello", "challenge", "connect"]).ok()?;
    let nonce = token(&reader.field("nonce").ok()?).ok()?;
    match kind.as_str() {
        "hello" => Some(UnifiedHandshake::Hello { nonce }),
        "challenge" => Some(UnifiedHandshake::Challenge { nonce, token: token(&reader.field("token").ok()?).ok()? }),
        _ => Some(UnifiedHandshake::Connect { nonce, token: token(&reader.field("token").ok()?).ok()? }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch() -> UnifiedInputBatch {
        UnifiedInputBatch {
            epoch: 7,
            commands: vec![
                UnifiedInput {
                    sequence: 1,
                    command: UserCommand::Q3(Q3UserCommand {
                        buttons: 1.0,
                        server_time_milliseconds: 100.0,
                        angle_words: [10, 20, 30],
                        weapon: 2.0,
                        forward_move: 50.0,
                        right_move: -50.0,
                        up_move: 0.0,
                    }),
                    arsenal: None,
                },
                UnifiedInput {
                    sequence: 2,
                    command: UserCommand::Q1Netquake(Q1UserCommand {
                        acknowledged_server_time_seconds: 1.5,
                        view_angles: quake_contracts::math::Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        forward_move: 127.0,
                        side_move: 0.0,
                        up_move: 0.0,
                        buttons: 0.0,
                        impulse: 0.0,
                    }),
                    arsenal: Some(ArsenalIntent {
                        provider: "q1:official".to_string(),
                        weapon: Some("q1:weapon/axe".to_string()),
                        use_holdable: false,
                        impulse: Some(3.0),
                    }),
                },
            ],
        }
    }

    #[test]
    fn round_trips() {
        let input = batch();
        let bytes = encode_unified_inputs(&input).unwrap();
        assert_eq!(decode_unified_inputs(&bytes).unwrap(), input);
        // Bounds predicate spot checks.
        assert!(unified_command_in_bounds(&input.commands[0].command));
        assert!(unified_command_in_bounds(&input.commands[1].command));
        assert!(!unified_command_in_bounds(&UserCommand::Q3(Q3UserCommand {
            buttons: 0.0,
            server_time_milliseconds: 0.0,
            angle_words: [0, 0, 0],
            weapon: 0.0,
            forward_move: 128.0,
            right_move: 0.0,
            up_move: 0.0,
        })));
        // Handshake round trip + limits.
        let hello = UnifiedHandshake::Hello { nonce: "0123456789abcdef0123456789abcdef".to_string() };
        assert_eq!(decode_unified_handshake(&encode_unified_handshake(&hello).unwrap()), Some(hello));
        let connect = UnifiedHandshake::Connect {
            nonce: "a".repeat(32),
            token: "0123456789abcdef0123456789abcdef".to_string(),
        };
        assert_eq!(decode_unified_handshake(&encode_unified_handshake(&connect).unwrap()), Some(connect));
        assert_eq!(decode_unified_handshake(b"junk"), None);
        assert_eq!(decode_unified_handshake(&vec![0u8; 600]), None);
    }
}
