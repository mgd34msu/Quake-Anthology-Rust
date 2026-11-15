// SPDX-License-Identifier: GPL-2.0-or-later
//! Peer table + flood gate (connectionless limits).
//! Port of `src/network/common/peer-table.ts` (limits subset).

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

pub const CHALLENGE_EXPIRY_SECS: u64 = 30;
pub const MAX_PEERS_PER_IP: usize = 8;
pub const SIGNON_DEADLINE_SECS: u64 = 60;
pub const INCOMPLETE_ASSEMBLY_EXPIRY_SECS: u64 = 30;

#[derive(Clone, Debug)]
pub struct Peer {
    pub address: String,
    pub admitted_at: Instant,
}

pub struct PeerTable {
    peers: HashMap<String, Peer>,
    peaks: HashMap<IpAddr, Vec<Instant>>,
}

impl PeerTable {
    pub fn new() -> Self {
        Self {
            peers: HashMap::new(),
            peaks: HashMap::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.peers.len()
    }

    /// Admits a peer if per-IP caps allow. Returns false when capped.
    pub fn admit(&mut self, address: &str, ip: IpAddr) -> bool {
        if self.peers.contains_key(address) {
            return true;
        }
        let now = Instant::now();
        let entries = self.peaks.entry(ip).or_default();
        entries.retain(|t| now.duration_since(*t) < Duration::from_secs(CHALLENGE_EXPIRY_SECS));
        if entries.len() >= MAX_PEERS_PER_IP {
            return false;
        }
        entries.push(now);
        self.peers.insert(
            address.to_string(),
            Peer {
                address: address.to_string(),
                admitted_at: now,
            },
        );
        true
    }

    pub fn remove(&mut self, address: &str) {
        self.peers.remove(address);
    }

    /// Drops peers that never finished signon.
    pub fn expire_signon(&mut self) {
        let now = Instant::now();
        self.peers.retain(|_, peer| {
            now.duration_since(peer.admitted_at) < Duration::from_secs(SIGNON_DEADLINE_SECS)
        });
    }
}

impl Default for PeerTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps_per_ip() {
        let mut table = PeerTable::new();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        for i in 0..MAX_PEERS_PER_IP {
            assert!(table.admit(&format!("peer-{}", i), ip));
        }
        assert!(!table.admit("peer-over", ip));
    }
}
