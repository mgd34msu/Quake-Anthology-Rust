// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld server-data decode.
//! Port of the svc_serverdata arm in
//! `QuakeWorldDecoder.decode` in
//! `src/network/q1/quakeworld.ts`: protocol version/flags
//! read, profile re-selection (with the version gate),
//! server count/directory/slot/level, and the ten move
//! variables.

use crate::coord::MessageReader;
use crate::q1_discovery::{quake_world_profile, QwProtocol};

/// Decoded server-data.
#[derive(Clone, Debug, PartialEq)]
pub struct QwServerData {
    pub protocol: QwProtocol,
    pub server_count: i32,
    pub game_directory: String,
    pub player_slot: i32,
    pub spectator: bool,
    pub level: String,
    pub move_variables: [f64; 10],
}

/// `decode` svc_serverdata arm.
pub fn read_quake_world_server_data(
    reader: &mut MessageReader<'_>,
) -> Result<QwServerData, String> {
    let version = reader.long();
    let flags = if version == 29 {
        reader.long() as u32 as i32
    } else {
        0
    };
    let protocol = quake_world_profile(version, flags)?;
    let server_count = reader.long();
    let game_directory = reader.string(2047);
    let slot = reader.byte() as i32;
    let level = reader.string(2047);
    let mut move_variables = [0.0; 10];
    for value in &mut move_variables {
        *value = reader.float() as f64;
    }
    if reader.badread {
        return Err("Truncated message".to_string());
    }
    Ok(QwServerData {
        protocol,
        server_count,
        game_directory,
        player_slot: slot & 127,
        spectator: slot & 128 != 0,
        level,
        move_variables,
    })
}

/// Server-data writer (inverse, for roundtrip tests).
pub fn write_quake_world_server_data(
    buf: &mut crate::coord::SizeBuf,
    data: &QwServerData,
    write_flags: bool,
) {
    let version = match data.protocol {
        QwProtocol::Classic => 28,
        QwProtocol::DonorWide { .. } => 29,
    };
    buf.write_byte(11);
    buf.write_long(version);
    if write_flags {
        let flags = match data.protocol {
            QwProtocol::DonorWide { flags } => flags,
            _ => 0,
        };
        buf.write_long(flags);
    }
    buf.write_long(data.server_count);
    buf.write_string(Some(&data.game_directory));
    buf.write_byte((data.player_slot | if data.spectator { 128 } else { 0 }) as u8);
    buf.write_string(Some(&data.level));
    for value in data.move_variables {
        buf.write_float(value as f32);
    }
}
