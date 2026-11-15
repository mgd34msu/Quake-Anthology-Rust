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

#[cfg(test)]
mod qw_server_data_tests {
    use super::*;

    #[test]
    fn classic_roundtrip() {
        let data = QwServerData {
            protocol: QwProtocol::Classic,
            server_count: 100,
            game_directory: "id1".to_string(),
            player_slot: 3,
            spectator: true,
            level: "q1dm1".to_string(),
            move_variables: [800.0, 100.0, 320.0, 640.0, 10.0, 1.0, 4.0, 6.0, 4.0, 1.0],
        };
        let mut buf = crate::coord::SizeBuf::new(256);
        write_quake_world_server_data(&mut buf, &data, false);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_quake_world_server_data(&mut reader).unwrap();
        assert_eq!(back.protocol, QwProtocol::Classic);
        assert_eq!(back.server_count, 100);
        assert!(back.spectator);
        assert_eq!(back.level, "q1dm1");
        assert_eq!(back.move_variables, data.move_variables);
    }

    #[test]
    fn donor_wide_and_gate() {
        let data = QwServerData {
            protocol: QwProtocol::DonorWide { flags: 130 },
            server_count: 7,
            game_directory: "id1".to_string(),
            player_slot: 0,
            spectator: false,
            level: "e1".to_string(),
            move_variables: [0.0; 10],
        };
        let mut buf = crate::coord::SizeBuf::new(256);
        write_quake_world_server_data(&mut buf, &data, true);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_quake_world_server_data(&mut reader).unwrap();
        assert_eq!(back.protocol, QwProtocol::DonorWide { flags: 130 });
        // Unsupported version rejected.
        let mut bad = crate::coord::SizeBuf::new(32);
        bad.write_long(30);
        let mut reader = MessageReader::new(&bad.data);
        assert!(read_quake_world_server_data(&mut reader).is_err());
    }
}
