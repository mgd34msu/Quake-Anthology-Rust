// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake version/server-info decode.
//! Port of the svc_version and svc_serverinfo arms in
//! `NetQuakeDecoder.decode` in
//! `src/network/q1/netquake.ts`: protocol re-selection
//! (with the RMQ flags read), baseline clearing, and the
//! precache lists.

use crate::coord::MessageReader;
use crate::q1_discovery::{net_quake_profile, Q1Protocol};
use crate::q1_server_info::{read_server_info_list, NetQuakeServerInfo};

/// Decoded version message.
#[derive(Clone, Debug, PartialEq)]
pub struct VersionMessage {
    pub version: i32,
    pub protocol: Q1Protocol,
}

/// `decode` svc_version arm.
pub fn read_net_quake_version(
    reader: &mut MessageReader<'_>,
    flags: i32,
) -> Result<VersionMessage, String> {
    let version = reader.long();
    let protocol = net_quake_profile(version, flags)?;
    if reader.badread {
        return Err("Truncated message".to_string());
    }
    Ok(VersionMessage { version, protocol })
}

/// Decoded server-info message.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerInfoMessage {
    pub protocol: Q1Protocol,
    pub info: NetQuakeServerInfo,
}

/// `decode` svc_serverinfo arm.
pub fn read_net_quake_server_info_message(
    reader: &mut MessageReader<'_>,
    max_precache: i32,
) -> Result<ServerInfoMessage, String> {
    let version = reader.long();
    let flags = if version == 999 {
        reader.long() as u32 as i32
    } else {
        0
    };
    let protocol = net_quake_profile(version, flags)?;
    let info = NetQuakeServerInfo {
        version,
        protocol_flags: flags,
        max_clients: reader.byte() as i32,
        game_type: reader.byte() as i32,
        level: reader.string(2047),
        models: read_server_info_list(reader, max_precache)?,
        sounds: read_server_info_list(reader, max_precache)?,
    };
    Ok(ServerInfoMessage { protocol, info })
}
