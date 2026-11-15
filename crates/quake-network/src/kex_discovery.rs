// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX lobby discovery (query + lobby status).
//! Port of `kexDiscoveryQuery` and `readKexDiscovery` from
//! `src/network/q2/kex/discovery.ts`. The mDNS socket transport
//! stays host-side.

use crate::kex_wire::{write_kex_packet, KexPacket, KexReader, KexWriter};

/// Lobby status read from a KEX discovery datagram payload.
#[derive(Clone, Debug, PartialEq)]
pub struct KexDiscoveryStatus {
    pub name: String,
    pub players: u64,
    pub max_players: u64,
    pub map: String,
    pub rules: Vec<(String, String)>,
}

/// `kexDiscoveryQuery`.
pub fn kex_discovery_query() -> Result<Vec<u8>, String> {
    let mut payload = KexWriter::new();
    payload.string("CRANTIME")?;
    payload.string("QuakeII")?;
    write_kex_packet(&KexPacket {
        flags: 0,
        sequence: 0,
        reliable: 0,
        kind: Some(129),
        payload: payload.finish(),
    })
}

/// `readKexDiscovery`.
pub fn read_kex_discovery(bytes: &[u8]) -> Result<KexDiscoveryStatus, String> {
    let mut reader = KexReader::new(bytes);
    let name = reader.string()?;
    let players = reader.integer()?;
    let maximum = reader.integer()?;
    if players > 255 || maximum > 255 || players > maximum || name.len() > 1024 {
        return Err("Invalid KEX lobby status".to_string());
    }
    let mut rules: Vec<(String, String)> = Vec::new();
    while reader.remaining() != 0 {
        let key = reader.string()?;
        let value = reader.string()?;
        if rules.len() >= 256 {
            return Err("KEX lobby has too many attributes".to_string());
        }
        if let Some(slot) = rules.iter_mut().find(|entry| entry.0 == key) {
            slot.1 = value;
        } else {
            rules.push((key, value));
        }
    }
    let map = rules
        .iter()
        .find(|entry| entry.0 == "map")
        .map(|entry| entry.1.clone())
        .unwrap_or_default();
    Ok(KexDiscoveryStatus {
        name,
        players,
        max_players: maximum,
        map,
        rules,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobby(name: &str, players: u64, maximum: u64, rules: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = KexWriter::new();
        writer.string(name).unwrap();
        writer.integer(players).unwrap();
        writer.integer(maximum).unwrap();
        for (key, value) in rules {
            writer.string(key).unwrap();
            writer.string(value).unwrap();
        }
        writer.finish()
    }

    #[test]
    fn query_round_trips() {
        let packet = kex_discovery_query().unwrap();
        let framed = crate::kex_wire::read_kex_packet(&packet).unwrap();
        assert_eq!(framed.kind, Some(129));
        let mut reader = KexReader::new(&framed.payload);
        assert_eq!(reader.string().unwrap(), "CRANTIME");
        assert_eq!(reader.string().unwrap(), "QuakeII");
    }

    #[test]
    fn reads_lobby_rules() {
        let bytes = lobby("arena", 2, 8, &[("map", "q2dm1"), ("gamemode", "dm")]);
        let status = read_kex_discovery(&bytes).unwrap();
        assert_eq!(status.name, "arena");
        assert_eq!(status.players, 2);
        assert_eq!(status.max_players, 8);
        assert_eq!(status.map, "q2dm1");
        assert_eq!(status.rules.len(), 2);
        assert_eq!(read_kex_discovery(&lobby("x", 9, 8, &[])).is_err(), true);
    }
}
