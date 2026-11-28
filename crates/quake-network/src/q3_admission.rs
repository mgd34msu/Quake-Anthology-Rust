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
    decode_connectionless, encode_connect, encode_connectionless_text, ConnectionlessPacket,
    Receiver,
};
use crate::q3_discovery::q3_info_value;
use crate::q3_tokenize::source_command_text;
use quake_core::numeric::native_atoi;

/// Q3 network address.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3Address {
    Loopback,
    Ipv4 {
        host: [u8; 4],
        port: u32,
    },
    Ipx {
        network: u32,
        node: [u8; 6],
        port: u32,
    },
}

/// `copyAddress` in `src/network/q3/admission.ts`.
pub fn copy_address(address: &Q3Address) -> Q3Address {
    address.clone()
}

/// `sameAddress` over the Q3 address subset (`common/endpoint.ts`).
pub fn same_q3_address(left: &Q3Address, right: &Q3Address, include_port: bool) -> bool {
    match (left, right) {
        (Q3Address::Loopback, Q3Address::Loopback) => true,
        (Q3Address::Ipv4 { host: a, port: pa }, Q3Address::Ipv4 { host: b, port: pb }) => {
            a == b && (!include_port || pa == pb)
        }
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
        Q3Address::Ipv4 { host, .. } => Q3Address::Ipv4 { host: *host, port },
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
        Q3Address::Ipv4 { host, port } => format!(
            "{}:{}",
            host.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
            port
        ),
        Q3Address::Ipx {
            network,
            node,
            port,
        } => {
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
        if !matches!(
            self.phase,
            Q3ClientPhase::Connecting | Q3ClientPhase::Challenging
        ) || now - self.connect_time < 3000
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
        let mut info: String = source_command_text(userinfo)?.chars().take(1023).collect();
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
                        self.challenge =
                            native_atoi(packet.arguments.first().map(String::as_str).unwrap_or(""));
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
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Q3Challenge {
    pub address: Option<Q3Address>,
    pub challenge: i32,
    pub time: i64,
    pub first_time: i64,
    pub ping_time: i64,
    pub connected: bool,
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
        let reason = packet.arguments.get(2).cloned().unwrap_or_default();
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
        let mut userinfo: String = source_command_text(input)?.chars().take(1023).collect();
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
                    self.challenges[challenge_index].address = Some(with_port(from, 0));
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
        let mut selected = existing.or_else(|| {
            slots
                .iter()
                .position(|slot| slot.slot >= start && slot.phase == Q3SlotPhase::Free)
        });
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
