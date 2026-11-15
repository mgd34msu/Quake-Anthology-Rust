// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client/server admission.
//! Port of `src/network/q3/admission.ts`: the address/userinfo
//! helpers (`addressText`, `q3IsLanAddress`, `q3PeerUserinfo`,
//! `infoSet`), `Q3ClientAdmission` (`CL_CheckForResend` /
//! `CL_ConnectionlessPacket`), `Q3ServerAdmission`
//! (`SV_GetChallenge` / `SV_DirectConnect`) and
//! `routeQ3SequencedPacket`.
//!
//! Divergences: TS `authorize` / `admit` / `dropBot` may return
//! promises; there is no async runtime in scope, so the
//! [`Q3ServerAdmissionBindings`] trait is synchronous. TS times are
//! `number`; here they are `i64` milliseconds. `set_info_value` never
//! emits its print sink, so `info_set` threads no print callback
//! (the trait keeps a `print` method for parity with the TS host
//! surface).

use crate::q3_connectionless::{
    decode_connectionless, encode_connect, encode_connectionless_text, ConnectionlessPacket, Receiver,
};
use crate::q3_discovery::q3_info_value;
use crate::q3_tokenize::source_command_text;
use quake_core::numeric::native_atoi;

/// Q3 network address.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3Address {
    Loopback,
    Ipv4 { host: [u8; 4], port: u32 },
    Ipx { network: u32, node: [u8; 6], port: u32 },
}

/// `copyAddress` in `src/network/q3/admission.ts`.
pub fn copy_address(address: &Q3Address) -> Q3Address {
    address.clone()
}

/// `sameAddress` over the Q3 address subset (`common/endpoint.ts`).
pub fn same_q3_address(left: &Q3Address, right: &Q3Address, include_port: bool) -> bool {
    match (left, right) {
        (Q3Address::Loopback, Q3Address::Loopback) => true,
        (
            Q3Address::Ipv4 { host: a, port: pa },
            Q3Address::Ipv4 { host: b, port: pb },
        ) => a == b && (!include_port || pa == pb),
        (
            Q3Address::Ipx {
                network: na,
                node: a,
                port: pa,
            },
            Q3Address::Ipx {
                network: nb,
                node: b,
                port: pb,
            },
        ) => na == nb && a == b && (!include_port || pa == pb),
        _ => false,
    }
}

fn address_port(address: &Q3Address) -> Option<u32> {
    match address {
        Q3Address::Loopback => None,
        Q3Address::Ipv4 { port, .. } => Some(*port),
        Q3Address::Ipx { port, .. } => Some(*port),
    }
}

fn with_port(address: &Q3Address, port: u32) -> Q3Address {
    match address {
        Q3Address::Loopback => Q3Address::Loopback,
        Q3Address::Ipv4 { host, .. } => Q3Address::Ipv4 {
            host: *host,
            port,
        },
        Q3Address::Ipx { network, node, .. } => Q3Address::Ipx {
            network: *network,
            node: *node,
            port,
        },
    }
}

/// `addressText` in `src/network/q3/admission.ts`.
pub fn address_text(address: &Q3Address) -> String {
    match address {
        Q3Address::Loopback => "loopback".to_string(),
        Q3Address::Ipv4 { host, port } => format!("{}:{}", host.iter().map(u8::to_string).collect::<Vec<_>>().join("."), port),
        Q3Address::Ipx { network, node, port } => {
            let node_text: String = node.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("{network:08x}.{node_text}:{port}")
        }
    }
}

/// `q3IsLanAddress` in `src/network/q3/admission.ts`.
pub fn q3_is_lan_address(address: &Q3Address) -> bool {
    match address {
        Q3Address::Loopback => true,
        Q3Address::Ipv4 { host, .. } => {
            host[0] == 127
                || host[0] == 10
                || (host[0] == 192 && host[1] == 168)
                || (host[0] == 172 && (16..=31).contains(&host[1]))
        }
        Q3Address::Ipx { .. } => true,
    }
}

/// `infoSet` in `src/network/q3/admission.ts`.
pub fn info_set(info: &str, key: &str, value: &str) -> Result<String, String> {
    quake_core::cvar_info::set_info_value(
        info,
        key,
        value,
        &quake_core::cvar_info::InfoOptions {
            dialect: quake_core::cvar_info::InfoDialect::Q3,
            maximum_length: 1024,
            target: quake_core::cvar_info::InfoTarget::ClientUserinfo,
            server_high_characters: false,
            print: String::new(),
        },
    )
}

/// `q3PeerUserinfo` in `src/network/q3/admission.ts`.
pub fn q3_peer_userinfo(info: &str, address: &Q3Address) -> Result<String, String> {
    let value = match address {
        Q3Address::Loopback => "localhost".to_string(),
        _ => address_text(address),
    };
    info_set(info, "ip", &value)
}

/// `Q3OutgoingDatagram` in `src/network/q3/admission.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3OutgoingDatagram {
    pub to: Q3Address,
    pub payload: Vec<u8>,
}

/// `Q3ClientAdmission` phase (`disconnected|connecting|challenging|connected`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ClientPhase {
    Disconnected,
    Connecting,
    Challenging,
    Connected,
}

/// `Q3ClientAdmissionResult` in `src/network/q3/admission.ts`.
#[derive(Clone, Debug)]
pub enum Q3ClientAdmissionResult {
    Handled,
    Admitted {
        address: Q3Address,
        challenge: i32,
        qport: u16,
    },
    Connectionless(ConnectionlessPacket),
    Sequenced(Vec<u8>),
    Ignored,
}

/// `Q3ClientAdmission` in `src/network/q3/admission.ts`.
/// The TS `qport` constructor guard is inherent here (`u16`).
pub struct Q3ClientAdmission {
    pub phase: Q3ClientPhase,
    pub address: Option<Q3Address>,
    pub challenge: i32,
    pub connect_time: i64,
    pub connect_packet_count: i32,
    pub last_packet_time: i64,
    pub qport: u16,
}

impl Q3ClientAdmission {
    pub fn new(qport: u16) -> Self {
        Self {
            phase: Q3ClientPhase::Disconnected,
            address: None,
            challenge: 0,
            connect_time: -99999,
            connect_packet_count: 0,
            last_packet_time: 0,
            qport,
        }
    }

    /// `begin(address)`: loopback fast-paths to `challenging`.
    pub fn begin(&mut self, address: &Q3Address) {
        self.address = Some(copy_address(address));
        self.phase = match address {
            Q3Address::Loopback => Q3ClientPhase::Challenging,
            _ => Q3ClientPhase::Connecting,
        };
        self.connect_time = -99999;
        self.connect_packet_count = 0;
    }

    /// `resend(now, userinfo)`: `CL_CheckForResend` timing gate.
    /// `Err` mirrors the TS throw when no address is resolved.
    pub fn resend(
        &mut self,
        now: i64,
        userinfo: &str,
    ) -> Result<Option<Q3OutgoingDatagram>, String> {
        if !matches!(self.phase, Q3ClientPhase::Connecting | Q3ClientPhase::Challenging)
            || now - self.connect_time < 3000
        {
            return Ok(None);
        }
        let Some(address) = self.address.clone() else {
            return Err("Connection resend has no resolved address".to_string());
        };
        self.connect_time = now;
        self.connect_packet_count = self.connect_packet_count.wrapping_add(1);
        if self.phase == Q3ClientPhase::Connecting {
            return Ok(Some(Q3OutgoingDatagram {
                to: copy_address(&address),
                payload: encode_connectionless_text("getchallenge")?,
            }));
        }
        let mut info: String = source_command_text(userinfo)?
            .chars()
            .take(1023)
            .collect();
        info = info_set(&info, "protocol", "68")?;
        info = info_set(&info, "qport", &self.qport.to_string())?;
        info = info_set(&info, "challenge", &self.challenge.to_string())?;
        Ok(Some(Q3OutgoingDatagram {
            to: copy_address(&address),
            payload: encode_connect(&info)?,
        }))
    }

    /// `receive(from, bytes, now)`: `CL_ConnectionlessPacket`.
    pub fn receive(
        &mut self,
        from: &Q3Address,
        bytes: &[u8],
        now: i64,
    ) -> Result<Q3ClientAdmissionResult, String> {
        self.last_packet_time = now;
        if bytes.starts_with(&[255, 255, 255, 255]) {
            let packet = decode_connectionless(bytes, Receiver::Client, "q3-admission")?;
            match packet.command.to_lowercase().as_str() {
                "challengeresponse" => {
                    // The original lets a proxy on the same host answer
                    // from another port, but never another host.
                    if self.phase == Q3ClientPhase::Connecting
                        && self
                            .address
                            .as_ref()
                            .is_some_and(|address| same_q3_address(from, address, false))
                    {
                        self.challenge = native_atoi(
                            packet.arguments.first().map(String::as_str).unwrap_or(""),
                        );
                        self.phase = Q3ClientPhase::Challenging;
                        self.connect_packet_count = 0;
                        self.connect_time = -99999;
                        self.address = Some(copy_address(from));
                    }
                    return Ok(Q3ClientAdmissionResult::Handled);
                }
                "connectresponse" => {
                    let valid = self.phase == Q3ClientPhase::Challenging
                        && self
                            .address
                            .as_ref()
                            .is_some_and(|address| same_q3_address(from, address, false));
                    if !valid {
                        return Ok(Q3ClientAdmissionResult::Ignored);
                    }
                    self.phase = Q3ClientPhase::Connected;
                    self.address = Some(copy_address(from));
                    return Ok(Q3ClientAdmissionResult::Admitted {
                        address: copy_address(from),
                        challenge: self.challenge,
                        qport: self.qport,
                    });
                }
                _ => return Ok(Q3ClientAdmissionResult::Connectionless(packet)),
            }
        }
        let admitted = self.phase == Q3ClientPhase::Connected
            && self
                .address
                .as_ref()
                .is_some_and(|address| same_q3_address(from, address, true));
        if !admitted {
            return Ok(Q3ClientAdmissionResult::Ignored);
        }
        Ok(Q3ClientAdmissionResult::Sequenced(bytes.to_vec()))
    }

    /// `disconnect()`.
    pub fn disconnect(&mut self) {
        self.phase = Q3ClientPhase::Disconnected;
        self.address = None;
    }
}

/// `Q3Challenge` in `src/network/q3/admission.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Challenge {
    pub address: Option<Q3Address>,
    pub challenge: i32,
    pub time: i64,
    pub first_time: i64,
    pub ping_time: i64,
    pub connected: bool,
}

impl Default for Q3Challenge {
    fn default() -> Self {
        Self {
            address: None,
            challenge: 0,
            time: 0,
            first_time: 0,
            ping_time: 0,
            connected: false,
        }
    }
}

/// `Q3AdmissionSlot.phase` (`free|zombie|connected|primed|active`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SlotPhase {
    Free,
    Zombie,
    Connected,
    Primed,
    Active,
}

/// `Q3AdmissionSlot` in `src/network/q3/admission.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3AdmissionSlot {
    pub slot: usize,
    pub phase: Q3SlotPhase,
    pub address: Option<Q3Address>,
    pub bot: bool,
    pub qport: u16,
    pub last_connect_time: i64,
}

/// `Q3AcceptedConnect` in `src/network/q3/admission.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3AcceptedConnect {
    pub slot: usize,
    pub address: Q3Address,
    pub challenge: i32,
    pub qport: u16,
    pub userinfo: String,
}

/// `Q3ServerAdmissionBindings` in `src/network/q3/admission.ts`.
/// Synchronous adaptation: TS `authorize` / `admit` / `dropBot`
/// promises become `Result` returns (`admit` returns the rejection
/// reason as `Some`, admission as `None`).
pub trait Q3ServerAdmissionBindings {
    fn enabled(&self) -> bool;
    fn slots(&self) -> Vec<Q3AdmissionSlot>;
    fn private_clients(&self) -> usize;
    fn private_password(&self) -> &str;
    fn reconnect_limit_seconds(&self) -> i64;
    fn minimum_ping(&self) -> f32;
    fn maximum_ping(&self) -> f32;
    fn authorize_address(&self) -> Option<Q3Address>;
    fn demo_restricted(&self) -> bool;
    fn is_lan(&self, address: &Q3Address) -> bool;
    fn random(&mut self) -> u32;
    fn authorize(&mut self, challenge: &Q3Challenge);
    fn send(&mut self, address: &Q3Address, packet: &[u8]);
    fn admit(&mut self, connection: Q3AcceptedConnect) -> Result<Option<String>, String>;
    fn drop_bot(&mut self, slot: usize) -> Result<(), String>;
    fn print(&mut self, text: &str);
    fn query(&mut self, from: &Q3Address, packet: &ConnectionlessPacket);
}

fn slot_matches(slot: &Q3AdmissionSlot, from: &Q3Address, qport: u16) -> bool {
    let Some(address) = slot.address.as_ref() else {
        return false;
    };
    if !same_q3_address(from, address, false) {
        return false;
    }
    if slot.qport == qport {
        return true;
    }
    match (address_port(from), address_port(address)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

/// `Q3ServerAdmission` in `src/network/q3/admission.ts`.
pub struct Q3ServerAdmission<B: Q3ServerAdmissionBindings> {
    pub challenges: Vec<Q3Challenge>,
    pub bindings: B,
}

impl<B: Q3ServerAdmissionBindings> Q3ServerAdmission<B> {
    pub fn new(bindings: B) -> Self {
        Self {
            challenges: (0..1024).map(|_| Q3Challenge::default()).collect(),
            bindings,
        }
    }

    fn reply(&mut self, to: &Q3Address, text: &str) -> Result<(), String> {
        let packet = encode_connectionless_text(text)?;
        self.bindings.send(to, &packet);
        Ok(())
    }

    fn challenge(&mut self, from: &Q3Address, now: i64) -> Result<(), String> {
        if !self.bindings.enabled() {
            return Ok(());
        }
        let mut found: Option<usize> = None;
        let mut oldest = 0usize;
        for (index, candidate) in self.challenges.iter().enumerate() {
            let matches = !candidate.connected
                && candidate
                    .address
                    .as_ref()
                    .is_some_and(|address| same_q3_address(from, address, true));
            if matches {
                found = Some(index);
                break;
            }
            if candidate.time < self.challenges[oldest].time {
                oldest = index;
            }
        }
        let index = match found {
            Some(index) => index,
            None => {
                let first = self.bindings.random();
                let second = self.bindings.random();
                let challenge = (first.wrapping_shl(16) as i32) ^ (second as i32) ^ (now as i32);
                let slot = &mut self.challenges[oldest];
                slot.challenge = challenge;
                slot.address = Some(copy_address(from));
                slot.first_time = now;
                slot.time = now;
                slot.connected = false;
                oldest
            }
        };
        if self.bindings.is_lan(from) || (now - self.challenges[index].first_time) > 5000 {
            self.challenges[index].ping_time = now;
            let challenge = self.challenges[index].challenge;
            return self.reply(from, &format!("challengeResponse {challenge}"));
        }
        self.bindings.authorize(&self.challenges[index]);
        Ok(())
    }

    fn authorize(
        &mut self,
        from: &Q3Address,
        packet: &ConnectionlessPacket,
        now: i64,
    ) -> Result<(), String> {
        let authority = self.bindings.authorize_address();
        let from_ipv4 = matches!(from, Q3Address::Ipv4 { .. });
        let authority_ipv4 = authority
            .as_ref()
            .is_some_and(|address| matches!(address, Q3Address::Ipv4 { .. }));
        if !from_ipv4 || authority.is_none() || !authority_ipv4 {
            return Ok(());
        }
        let authority = authority.unwrap();
        if !same_q3_address(from, &authority, false) {
            return Ok(());
        }
        let number = native_atoi(packet.arguments.first().map(String::as_str).unwrap_or(""));
        let Some(index) = self
            .challenges
            .iter()
            .position(|entry| entry.challenge == number && entry.address.is_some())
        else {
            return Ok(());
        };
        self.challenges[index].ping_time = now;
        let result = packet
            .arguments
            .get(1)
            .map(|text| text.to_lowercase())
            .unwrap_or_default();
        let reason = packet
            .arguments
            .get(2)
            .cloned()
            .unwrap_or_default();
        let address = self.challenges[index].address.clone().unwrap();
        let challenge = self.challenges[index].challenge;
        if result == "accept" || (result == "demo" && self.bindings.demo_restricted()) {
            return self.reply(&address, &format!("challengeResponse {challenge}"));
        }
        if result == "demo" {
            self.reply(&address, "print\nServer is not a demo server\n")?;
        } else {
            self.reply(&address, &format!("print\n{reason}\n"))?;
        }
        let slot = &mut self.challenges[index];
        slot.address = None;
        slot.challenge = 0;
        slot.time = 0;
        slot.first_time = 0;
        slot.ping_time = 0;
        slot.connected = false;
        Ok(())
    }

    fn connect(&mut self, from: &Q3Address, input: &str, now: i64) -> Result<(), String> {
        let mut userinfo: String = source_command_text(input)?
            .chars()
            .take(1023)
            .collect();
        if native_atoi(&q3_info_value(&userinfo, "protocol")?) != 68 {
            return self.reply(from, "print\nServer uses protocol version 68.\n");
        }
        let qport_value = native_atoi(&q3_info_value(&userinfo, "qport")?);
        if !(0..=65535).contains(&qport_value) {
            return self.reply(from, "print\nInvalid qport.\n");
        }
        let qport = qport_value as u16;
        let challenge_number = native_atoi(&q3_info_value(&userinfo, "challenge")?);
        let slots = self.bindings.slots();
        let existing = slots
            .iter()
            .position(|slot| slot.phase != Q3SlotPhase::Free && slot_matches(slot, from, qport));
        if let Some(index) = existing {
            if now - slots[index].last_connect_time < self.bindings.reconnect_limit_seconds() * 1000
            {
                return Ok(());
            }
        }
        if matches!(from, Q3Address::Loopback) {
            userinfo = info_set(&userinfo, "ip", "localhost")?;
        } else {
            let Some(challenge_index) = self.challenges.iter().position(|entry| {
                entry
                    .address
                    .as_ref()
                    .is_some_and(|address| same_q3_address(from, address, true))
                    && entry.challenge == challenge_number
            }) else {
                return self.reply(from, "print\nNo or bad challenge for address.\n");
            };
            userinfo = info_set(&userinfo, "ip", &address_text(from))?;
            let ping = now - self.challenges[challenge_index].ping_time;
            self.challenges[challenge_index].connected = true;
            if !self.bindings.is_lan(from) {
                let minimum = self.bindings.minimum_ping();
                if minimum != 0.0 && (ping as f32) < minimum {
                    self.reply(from, "print\nServer is for high pings only\n")?;
                    self.challenges[challenge_index].address =
                        Some(with_port(from, 0));
                    return Ok(());
                }
                let maximum = self.bindings.maximum_ping();
                if maximum != 0.0 && (ping as f32) > maximum {
                    return self.reply(from, "print\nServer is for low pings only\n");
                }
            }
        }
        let start = if q3_info_value(&userinfo, "password")? == self.bindings.private_password() {
            0
        } else {
            self.bindings.private_clients()
        };
        let mut selected = existing
            .or_else(|| slots.iter().position(|slot| slot.slot >= start && slot.phase == Q3SlotPhase::Free));
        if selected.is_none() {
            if !matches!(from, Q3Address::Loopback) {
                return self.reply(from, "print\nServer is full.\n");
            }
            let candidates: Vec<usize> = slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.slot >= start)
                .map(|(index, _)| index)
                .collect();
            if candidates.iter().any(|index| !slots[*index].bot) {
                return Err("server is full on local connect\n".to_string());
            }
            let Some(last) = candidates.last() else {
                return Err("server is full on local connect\n".to_string());
            };
            selected = Some(*last);
            self.bindings.drop_bot(slots[*last].slot)?;
            if !self.bindings.enabled() {
                return Ok(());
            }
        }
        let selected = selected.unwrap();
        let rejected = self.bindings.admit(Q3AcceptedConnect {
            slot: slots[selected].slot,
            address: copy_address(from),
            challenge: challenge_number,
            qport,
            userinfo,
        })?;
        if !self.bindings.enabled() {
            return Ok(());
        }
        if let Some(reason) = rejected {
            return self.reply(from, &format!("print\n{reason}\n"));
        }
        self.reply(from, "connectResponse")
    }

    /// `receive(from, bytes, now)`.
    pub fn receive(&mut self, from: &Q3Address, bytes: &[u8], now: i64) -> Result<(), String> {
        let packet = decode_connectionless(bytes, Receiver::Server, "q3-admission")?;
        match packet.command.to_lowercase().as_str() {
            "getchallenge" => self.challenge(from, now),
            "ipauthorize" => self.authorize(from, &packet, now),
            "connect" => self.connect(
                from,
                packet.arguments.first().map(String::as_str).unwrap_or(""),
                now,
            ),
            _ => {
                self.bindings.query(from, &packet);
                Ok(())
            }
        }
    }

    /// `disconnect(address)`.
    pub fn disconnect(&mut self, address: &Q3Address) {
        if let Some(entry) = self.challenges.iter_mut().find(|entry| {
            entry
                .address
                .as_ref()
                .is_some_and(|stored| same_q3_address(address, stored, true))
        }) {
            entry.connected = false;
        }
    }
}

/// `routeQ3SequencedPacket` in `src/network/q3/admission.ts`.
/// Returns the slot index instead of a slot reference.
pub fn route_q3_sequenced_packet(
    from: &Q3Address,
    bytes: &[u8],
    slots: &[Q3AdmissionSlot],
) -> Option<usize> {
    if bytes.len() < 6 {
        return None;
    }
    let qport = u16::from_le_bytes([bytes[4], bytes[5]]);
    slots.iter().position(|slot| {
        slot.phase != Q3SlotPhase::Free
            && slot
                .address
                .as_ref()
                .is_some_and(|address| same_q3_address(from, address, false))
            && slot.qport == qport
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_text_forms() {
        assert_eq!(address_text(&Q3Address::Loopback), "loopback");
        assert_eq!(
            address_text(&Q3Address::Ipv4 { host: [192, 168, 1, 7], port: 27960 }),
            "192.168.1.7:27960"
        );
        assert_eq!(
            address_text(&Q3Address::Ipx { network: 0x1a2b, node: [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff], port: 27960 }),
            "00001a2b.aabbccddeeff:27960"
        );
    }

    #[test]
    fn lan_detection() {
        assert!(q3_is_lan_address(&Q3Address::Loopback));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [10, 0, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [127, 0, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [192, 168, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [172, 20, 0, 1], port: 1 }));
        assert!(!q3_is_lan_address(&Q3Address::Ipv4 { host: [172, 32, 0, 1], port: 1 }));
        assert!(!q3_is_lan_address(&Q3Address::Ipv4 { host: [8, 8, 8, 8], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipx { network: 0, node: [0; 6], port: 1 }));
    }

    #[test]
    fn peer_userinfo_sets_ip() {
        let address = Q3Address::Ipv4 { host: [1, 2, 3, 4], port: 27960 };
        let info = q3_peer_userinfo("", &address).unwrap();
        assert!(info.contains("\\ip\\1.2.3.4:27960"), "{info}");
        let loopback = q3_peer_userinfo("", &Q3Address::Loopback).unwrap();
        assert!(loopback.contains("\\ip\\localhost"), "{loopback}");
    }

    fn remote(host: [u8; 4]) -> Q3Address {
        Q3Address::Ipv4 { host, port: 27960 }
    }

    fn text_packet(text: &str) -> Vec<u8> {
        encode_connectionless_text(text).unwrap()
    }

    #[test]
    fn client_admission_flow() {
        let mut admission = Q3ClientAdmission::new(6223);
        let server = remote([1, 2, 3, 4]);
        admission.begin(&server);
        assert_eq!(admission.phase, Q3ClientPhase::Connecting);
        // Resend gate: first getchallenge, then quiet until 3000ms later.
        let sent = admission.resend(1000, "").unwrap().unwrap();
        assert_eq!(sent.to, server);
        let packet = decode_connectionless(&sent.payload, Receiver::Client, "test").unwrap();
        assert_eq!(packet.command, "getchallenge");
        assert!(admission.resend(1001, "").unwrap().is_none());
        // Challenge response accepted from another port on the same host.
        let other_port = Q3Address::Ipv4 {
            host: [1, 2, 3, 4],
            port: 9999,
        };
        let result = admission
            .receive(&other_port, &text_packet("challengeResponse 777"), 2000)
            .unwrap();
        assert!(matches!(result, Q3ClientAdmissionResult::Handled));
        assert_eq!(admission.phase, Q3ClientPhase::Challenging);
        assert_eq!(admission.challenge, 777);
        // Connect resend carries protocol/qport/challenge userinfo.
        let sent = admission.resend(3001, "").unwrap().unwrap();
        let packet = decode_connectionless(&sent.payload, Receiver::Server, "test").unwrap();
        assert_eq!(packet.command, "connect");
        assert_eq!(
            q3_info_value(&packet.arguments[0], "protocol").unwrap(),
            "68"
        );
        assert_eq!(
            q3_info_value(&packet.arguments[0], "qport").unwrap(),
            "6223"
        );
        assert_eq!(
            q3_info_value(&packet.arguments[0], "challenge").unwrap(),
            "777"
        );
        // Connect response from the stored (new-port) address admits.
        let result = admission
            .receive(&other_port, &text_packet("connectResponse"), 4000)
            .unwrap();
        match result {
            Q3ClientAdmissionResult::Admitted {
                address,
                challenge,
                qport,
            } => {
                assert_eq!(address, other_port);
                assert_eq!(challenge, 777);
                assert_eq!(qport, 6223);
            }
            other => panic!("expected admitted, got {other:?}"),
        }
        // Sequenced bytes from the server pass through after admission.
        let result = admission.receive(&other_port, b"seq-bytes", 5000).unwrap();
        assert!(matches!(
            result,
            Q3ClientAdmissionResult::Sequenced(bytes) if bytes == b"seq-bytes".to_vec()
        ));
        // Wrong-port sequenced bytes after admission are ignored
        // (post-admission port must match exactly).
        let stranger = remote([9, 9, 9, 9]);
        let result = admission.receive(&stranger, b"seq-bytes", 6000).unwrap();
        assert!(matches!(result, Q3ClientAdmissionResult::Ignored));
        admission.disconnect();
        assert_eq!(admission.phase, Q3ClientPhase::Disconnected);
        assert!(admission.address.is_none());
    }

    #[test]
    fn client_loopback_fast_paths_to_challenging() {
        let mut admission = Q3ClientAdmission::new(0);
        admission.begin(&Q3Address::Loopback);
        assert_eq!(admission.phase, Q3ClientPhase::Challenging);
        let result = admission
            .receive(&Q3Address::Loopback, &text_packet("connectResponse"), 100)
            .unwrap();
        assert!(matches!(
            result,
            Q3ClientAdmissionResult::Admitted { .. }
        ));
    }

    struct TestBindings {
        enabled: bool,
        slots: Vec<Q3AdmissionSlot>,
        sent: Vec<Vec<u8>>,
        admitted: Vec<Q3AcceptedConnect>,
        reject_with: Option<String>,
        randoms: Vec<u32>,
        queries: usize,
    }

    impl Q3ServerAdmissionBindings for TestBindings {
        fn enabled(&self) -> bool {
            self.enabled
        }
        fn slots(&self) -> Vec<Q3AdmissionSlot> {
            self.slots.clone()
        }
        fn private_clients(&self) -> usize {
            0
        }
        fn private_password(&self) -> &str {
            ""
        }
        fn reconnect_limit_seconds(&self) -> i64 {
            0
        }
        fn minimum_ping(&self) -> f32 {
            0.0
        }
        fn maximum_ping(&self) -> f32 {
            0.0
        }
        fn authorize_address(&self) -> Option<Q3Address> {
            None
        }
        fn demo_restricted(&self) -> bool {
            false
        }
        fn is_lan(&self, address: &Q3Address) -> bool {
            q3_is_lan_address(address)
        }
        fn random(&mut self) -> u32 {
            self.randoms.pop().unwrap_or(0x1234)
        }
        fn authorize(&mut self, _challenge: &Q3Challenge) {}
        fn send(&mut self, _address: &Q3Address, packet: &[u8]) {
            self.sent.push(packet.to_vec());
        }
        fn admit(&mut self, connection: Q3AcceptedConnect) -> Result<Option<String>, String> {
            self.admitted.push(connection);
            Ok(self.reject_with.clone())
        }
        fn drop_bot(&mut self, _slot: usize) -> Result<(), String> {
            Ok(())
        }
        fn print(&mut self, _text: &str) {}
        fn query(&mut self, _from: &Q3Address, _packet: &ConnectionlessPacket) {
            self.queries += 1;
        }
    }

    fn free_slot(slot: usize) -> Q3AdmissionSlot {
        Q3AdmissionSlot {
            slot,
            phase: Q3SlotPhase::Free,
            address: None,
            bot: false,
            qport: 0,
            last_connect_time: 0,
        }
    }

    #[test]
    fn server_admission_lan_challenge_and_loopback_connect() {
        let mut admission = Q3ServerAdmission::new(TestBindings {
            enabled: true,
            slots: vec![free_slot(0)],
            sent: Vec::new(),
            admitted: Vec::new(),
            reject_with: None,
            randoms: vec![7, 5],
            queries: 0,
        });
        let lan = remote([192, 168, 1, 9]);
        admission.receive(&lan, &text_packet("getchallenge"), 1000).unwrap();
        assert_eq!(admission.bindings.sent.len(), 1);
        let reply = decode_connectionless(&admission.bindings.sent[0], Receiver::Client, "test")
            .unwrap();
        assert_eq!(reply.command, "challengeResponse");
        // Loopback connect skips the challenge and is admitted.
        let userinfo = "\\protocol\\68\\qport\\6223\\challenge\\0";
        let packet = encode_connect(userinfo).unwrap();
        admission.receive(&Q3Address::Loopback, &packet, 2000).unwrap();
        assert_eq!(admission.bindings.admitted.len(), 1);
        assert!(admission.bindings.admitted[0].userinfo.contains("\\ip\\localhost"));
    }

    #[test]
    fn server_rejects_bad_protocol() {
        let mut admission = Q3ServerAdmission::new(TestBindings {
            enabled: true,
            slots: vec![free_slot(0)],
            sent: Vec::new(),
            admitted: Vec::new(),
            reject_with: None,
            randoms: vec![],
            queries: 0,
        });
        let packet = encode_connect("\\protocol\\67\\qport\\6223").unwrap();
        admission.receive(&Q3Address::Loopback, &packet, 1000).unwrap();
        assert!(admission.bindings.admitted.is_empty());
        let reply = decode_connectionless(&admission.bindings.sent[0], Receiver::Client, "test")
            .unwrap();
        // Reply is "print\nServer uses..." → line is "print", payload holds reason.
        let decoded_text = String::from_utf8_lossy(&admission.bindings.sent[0]).to_string();
        assert!(decoded_text.contains("Server uses protocol version 68."));
        assert_eq!(reply.line, "print");
    }

    #[test]
    fn unknown_commands_go_to_query() {
        let mut admission = Q3ServerAdmission::new(TestBindings {
            enabled: true,
            slots: vec![free_slot(0)],
            sent: Vec::new(),
            admitted: Vec::new(),
            reject_with: None,
            randoms: vec![],
            queries: 0,
        });
        admission
            .receive(&remote([8, 8, 8, 8]), &text_packet("getinfo"), 1000)
            .unwrap();
        assert_eq!(admission.bindings.queries, 1);
    }

    #[test]
    fn routes_sequenced_packet_by_qport() {
        let from = remote([1, 2, 3, 4]);
        let slots = vec![
            free_slot(0),
            Q3AdmissionSlot {
                slot: 1,
                phase: Q3SlotPhase::Active,
                address: Some(from.clone()),
                bot: false,
                qport: 6223,
                last_connect_time: 0,
            },
        ];
        let mut bytes = [0u8; 6];
        bytes[4..].copy_from_slice(&6223u16.to_le_bytes());
        assert_eq!(route_q3_sequenced_packet(&from, &bytes, &slots), Some(1));
        bytes[4..].copy_from_slice(&9999u16.to_le_bytes());
        assert_eq!(route_q3_sequenced_packet(&from, &bytes, &slots), None);
        assert_eq!(route_q3_sequenced_packet(&from, &bytes[..5], &slots), None);
    }
}
