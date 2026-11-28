// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 discovery and profiles.
//! Pure core of `src/network/q1/discovery.ts` and
//! `src/network/q1/profile.ts`: the NetQuake discovery
//! response gate, the QuakeWorld status-reply parser, and
//! the protocol profile constructors.

use std::collections::BTreeMap;

use crate::handshake::{decode_control, encode_control, NetQuakeControl};
use crate::q1_codec_meta::{
    create_nq15_codec, create_qw28_codec, create_qw29_codec, make_wide_codec, Q1Codec, QwCodec,
};
use crate::q1_constants::{PRFL_INT32COORD, PRFL_SHORTANGLE, PRFL_SUPPORTED};
use crate::quakeworld_text::{quakeworld_out_of_band, read_quakeworld_out_of_band};

/// Server status.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerStatus {
    pub name: String,
    pub map: String,
    pub players: usize,
    pub max_players: i64,
    pub rules: BTreeMap<String, String>,
}

/// `netQuakeDiscoveryWire` query payload.
pub fn net_quake_discovery_query() -> Vec<u8> {
    encode_control(&NetQuakeControl::ServerInfoRequest {
        game: "QUAKE".to_string(),
        version: 3,
    })
}

/// `readNetQuakeDiscovery`.
pub fn read_net_quake_discovery(bytes: &[u8]) -> Result<ServerStatus, String> {
    let message = decode_control(bytes)?;
    match message {
        NetQuakeControl::ServerInfo {
            name,
            map,
            players,
            max_players,
            version: 3,
            ..
        } => Ok(ServerStatus {
            name,
            map,
            players: players as usize,
            max_players: max_players as i64,
            rules: BTreeMap::new(),
        }),
        _ => Err("Not a compatible NetQuake discovery response".to_string()),
    }
}

/// `quakeWorldDiscoveryWire` query payload.
pub fn quake_world_discovery_query() -> Vec<u8> {
    quakeworld_out_of_band("status\n", false)
}

/// `readQuakeWorldDiscovery`.
pub fn read_quake_world_discovery(bytes: &[u8]) -> Result<ServerStatus, String> {
    let text = read_quakeworld_out_of_band(bytes)?;
    if !text.starts_with("n\\") {
        return Err("Not a QuakeWorld status reply".to_string());
    }
    let body = text[1..].strip_suffix('\0').unwrap_or(&text[1..]);
    let mut lines = body.split('\n');
    let info = lines.next().unwrap_or("");
    let fields: Vec<&str> = info[1.min(info.len())..].split('\\').collect();
    let mut rules = BTreeMap::new();
    let mut i = 0;
    while i + 1 < fields.len() {
        rules.insert(fields[i].to_string(), fields[i + 1].to_string());
        i += 2;
    }
    let mut details = 0;
    for line in lines {
        // userid frags minutes ping name skin top bottom
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 5
            && parts[0].parse::<i64>().is_ok()
            && parts[1].parse::<i64>().is_ok()
            && parts[2].parse::<i64>().is_ok()
        {
            details += 1;
        }
    }
    Ok(ServerStatus {
        name: rules.get("hostname").cloned().unwrap_or_default(),
        map: rules.get("map").cloned().unwrap_or_default(),
        players: details,
        max_players: rules
            .get("maxclients")
            .map(|v| v.parse::<i64>().unwrap_or(32))
            .unwrap_or(32),
        rules,
    })
}

/// Q1 protocol identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1Protocol {
    NetQuake,
    FitzQuake,
    Rmq { flags: i32 },
}

/// `netQuakeProfile`.
pub fn net_quake_profile(version: i32, flags: i32) -> Result<Q1Protocol, String> {
    match version {
        15 => Ok(Q1Protocol::NetQuake),
        666 => Ok(Q1Protocol::FitzQuake),
        999 => {
            if flags & !PRFL_SUPPORTED != 0 {
                return Err(format!("Unsupported RMQ flags {flags}"));
            }
            Ok(Q1Protocol::Rmq { flags })
        }
        other => Err(format!("Unsupported NetQuake protocol {other}")),
    }
}

/// `defaultNetQuakeProfile`.
pub fn default_net_quake_profile(version: i32) -> Result<Q1Protocol, String> {
    let flags = if version == 999 {
        (1 << 7) | (1 << 1)
    } else {
        0
    };
    net_quake_profile(version, flags)
}

/// QW profile identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwProtocol {
    Classic,
    DonorWide { flags: i32 },
}

/// `quakeWorldProfile`.
pub fn quake_world_profile(version: i32, flags: i32) -> Result<QwProtocol, String> {
    if version == 28 {
        return Ok(QwProtocol::Classic);
    }
    if version == 29 && flags & !PRFL_SUPPORTED == 0 {
        return Ok(QwProtocol::DonorWide { flags });
    }
    Err(format!(
        "Unsupported QuakeWorld protocol {version} / flags {flags}"
    ))
}

/// `protocolFlags` for Q1 profiles (`"flags" in profile ? profile.flags : 0`).
pub fn net_quake_protocol_flags(profile: Q1Protocol) -> i32 {
    match profile {
        Q1Protocol::Rmq { flags } => flags,
        _ => 0,
    }
}

/// `protocolFlags` for QW profiles (`"flags" in profile ? profile.flags : 0`).
pub fn quake_world_protocol_flags(profile: QwProtocol) -> i32 {
    match profile {
        QwProtocol::DonorWide { flags } => flags,
        _ => 0,
    }
}

/// `createNetQuakeCodec` (`profile.ts`): dispatch by protocol version.
/// The TS codec captures the message reader for read/write helpers; the
/// Rust `Q1Codec` models only the profile fields, so no reader is taken.
/// Version 999 always uses `PRFL_INT32COORD | PRFL_SHORTANGLE` as its
/// default flags, ignoring the profile flags (as in TS).
pub fn create_net_quake_codec(profile: Q1Protocol) -> Q1Codec {
    match profile {
        Q1Protocol::NetQuake => create_nq15_codec(),
        Q1Protocol::FitzQuake => make_wide_codec(666, "FitzQuake", 0),
        Q1Protocol::Rmq { .. } => make_wide_codec(999, "RMQ", PRFL_INT32COORD | PRFL_SHORTANGLE),
    }
}

/// `createQuakeWorldCodec` (`profile.ts`): 28 -> QW28, 29 -> QW29.
pub fn create_quake_world_codec(profile: QwProtocol) -> QwCodec {
    match profile {
        QwProtocol::Classic => create_qw28_codec(),
        QwProtocol::DonorWide { .. } => create_qw29_codec(),
    }
}
