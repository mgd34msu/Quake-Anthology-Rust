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
