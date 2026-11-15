// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 discovery and profiles.
//! Pure core of `src/network/q1/discovery.ts` and
//! `src/network/q1/profile.ts`: the NetQuake discovery
//! response gate, the QuakeWorld status-reply parser, and
//! the protocol profile constructors.

use std::collections::BTreeMap;

use crate::handshake::{decode_control, encode_control, NetQuakeControl};
use crate::q1_constants::PRFL_SUPPORTED;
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
    Err(format!("Unsupported QuakeWorld protocol {version} / flags {flags}"))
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

#[cfg(test)]
mod q1_discovery_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(net_quake_profile(15, 0).unwrap(), Q1Protocol::NetQuake);
        assert_eq!(net_quake_profile(666, 0).unwrap(), Q1Protocol::FitzQuake);
        assert!(matches!(net_quake_profile(999, 0).unwrap(), Q1Protocol::Rmq { .. }));
        assert!(net_quake_profile(999, 1 << 31).is_err());
        assert!(net_quake_profile(20, 0).is_err());
        assert_eq!(quake_world_profile(28, 0).unwrap(), QwProtocol::Classic);
        assert!(matches!(quake_world_profile(29, 0).unwrap(), QwProtocol::DonorWide { .. }));
        assert!(quake_world_profile(30, 0).is_err());
        assert_eq!(
            default_net_quake_profile(999).unwrap(),
            Q1Protocol::Rmq {
                flags: (1 << 7) | (1 << 1)
            }
        );
        assert_eq!(
            net_quake_protocol_flags(Q1Protocol::Rmq { flags: 42 }),
            42
        );
        assert_eq!(net_quake_protocol_flags(Q1Protocol::NetQuake), 0);
        assert_eq!(
            quake_world_protocol_flags(QwProtocol::DonorWide { flags: 7 }),
            7
        );
        assert_eq!(quake_world_protocol_flags(QwProtocol::Classic), 0);
    }

    #[test]
    fn qw_status() {
        let body = quakeworld_out_of_band(
            "n\\hostname\\Test\\map\\q1dm1\\maxclients\\16\n1 5 3 20 \"Bob\" \"default\" 0 0",
            false,
        );
        let status = read_quake_world_discovery(&body).unwrap();
        assert_eq!(status.name, "Test");
        assert_eq!(status.map, "q1dm1");
        assert_eq!(status.max_players, 16);
        assert_eq!(status.players, 1);
        assert!(read_quake_world_discovery(&quakeworld_out_of_band("nope", false)).is_err());
        assert!(!net_quake_discovery_query().is_empty());
        assert!(!quake_world_discovery_query().is_empty());
    }
}
