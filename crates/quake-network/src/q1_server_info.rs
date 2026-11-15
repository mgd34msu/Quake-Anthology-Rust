// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 server info read/write.
//! Port of `writeNetQuakeServerInfo` and the svc_serverinfo
//! decode arm (plus the precache `readList`) in
//! `src/network/q1/netquake.ts`.

use crate::coord::{MessageReader, SizeBuf};

/// Server info message.
#[derive(Clone, Debug, PartialEq)]
pub struct NetQuakeServerInfo {
    pub version: i32,
    pub max_clients: i32,
    pub game_type: i32,
    pub level: String,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

/// `writeNetQuakeServerInfo`.
pub fn write_net_quake_server_info(buf: &mut SizeBuf, info: &NetQuakeServerInfo) {
    buf.write_byte(11);
    buf.write_long(info.version);
    buf.write_byte(info.max_clients as u8);
    buf.write_byte(info.game_type as u8);
    buf.write_string(Some(&info.level));
    for list in [&info.models, &info.sounds] {
        for name in list {
            buf.write_string(Some(name));
        }
        buf.write_byte(0);
    }
}

/// `readList`: NUL-terminated strings until an empty one,
/// with the precache overflow guard.
pub fn read_server_info_list(
    reader: &mut MessageReader<'_>,
    max: i32,
) -> Result<Vec<String>, String> {
    let mut values = Vec::new();
    loop {
        let value = reader.string(2047);
        if reader.badread {
            return Err("Truncated message".to_string());
        }
        if value.is_empty() {
            return Ok(values);
        }
        if values.len() as i32 >= max - 1 {
            return Err("Precache overflow".to_string());
        }
        values.push(value);
    }
}

/// `decode` svc_serverinfo arm (payload after the opcode).
pub fn read_net_quake_server_info(
    reader: &mut MessageReader<'_>,
    max_precache: i32,
) -> Result<NetQuakeServerInfo, String> {
    let version = reader.long();
    let max_clients = reader.byte() as i32;
    let game_type = reader.byte() as i32;
    let level = reader.string(2047);
    let models = read_server_info_list(reader, max_precache)?;
    let sounds = read_server_info_list(reader, max_precache)?;
    Ok(NetQuakeServerInfo {
        version,
        max_clients,
        game_type,
        level,
        models,
        sounds,
    })
}

#[cfg(test)]
mod q1_server_info_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let info = NetQuakeServerInfo {
            version: 15,
            max_clients: 16,
            game_type: 1,
            level: "q1dm1".to_string(),
            models: vec!["quake.mdl".to_string(), "player.mdl".to_string()],
            sounds: vec!["a.wav".to_string()],
        };
        let mut buf = SizeBuf::new(256);
        write_net_quake_server_info(&mut buf, &info);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_net_quake_server_info(&mut reader, 256).unwrap();
        assert_eq!(back, info);
    }
}
