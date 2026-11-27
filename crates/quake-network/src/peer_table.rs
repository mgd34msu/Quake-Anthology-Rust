// SPDX-License-Identifier: GPL-2.0-or-later
//! Peer table + flood gate (connectionless limits).
//! Port of `src/network/common/peer-table.ts` (limits subset).

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::time::{Duration, Instant};

pub const CHALLENGE_EXPIRY_SECS: u64 = 30;
pub const MAX_PEERS_PER_IP: usize = 8;
pub const MAX_TOTAL_PEERS: usize = 4096;
pub const SIGNON_DEADLINE_SECS: u64 = 60;
pub const INCOMPLETE_ASSEMBLY_EXPIRY_SECS: u64 = 30;

#[derive(Clone, Debug)]
pub struct Peer {
    pub address: String,
    pub admitted_at: Instant,
}

pub struct PeerTable {
    peers: HashMap<String, Peer>,
    active: HashSet<String>,
    peaks: HashMap<IpAddr, Vec<Instant>>,
}

impl PeerTable {
    pub fn new() -> Self {
        Self {
            peers: HashMap::new(),
            active: HashSet::new(),
            peaks: HashMap::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.peers.len()
    }

    /// Marks an admitted peer as signed-on so `expire_signon` will not evict it.
    pub fn mark_active(&mut self, address: &str) {
        if self.peers.contains_key(address) {
            self.active.insert(address.to_string());
        }
    }

    /// Admits a peer if global and per-IP caps allow. Returns false when capped.
    pub fn admit(&mut self, address: &str, ip: IpAddr) -> bool {
        if self.peers.contains_key(address) {
            return true;
        }
        if self.peers.len() >= MAX_TOTAL_PEERS {
            return false;
        }
        let now = Instant::now();
        if self.peaks.len() >= MAX_TOTAL_PEERS && !self.peaks.contains_key(&ip) {
            self.peaks.retain(|_, entries| {
                entries.retain(|t| {
                    now.duration_since(*t) < Duration::from_secs(CHALLENGE_EXPIRY_SECS)
                });
                !entries.is_empty()
            });
            if self.peaks.len() >= MAX_TOTAL_PEERS {
                return false;
            }
        }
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
        self.active.remove(address);
    }

    /// Drops peers that never finished signon and prunes expired rate buckets.
    pub fn expire_signon(&mut self) {
        let now = Instant::now();
        let active = &self.active;
        self.peers.retain(|address, peer| {
            active.contains(address)
                || now.duration_since(peer.admitted_at) < Duration::from_secs(SIGNON_DEADLINE_SECS)
        });
        self.peaks.retain(|_, entries| {
            entries.retain(|t| now.duration_since(*t) < Duration::from_secs(CHALLENGE_EXPIRY_SECS));
            !entries.is_empty()
        });
    }
}

impl Default for PeerTable {
    fn default() -> Self {
        Self::new()
    }
}
