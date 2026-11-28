// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 connectionless status.
//! Pure core of `src/network/q2/connectionless.ts`:
//! `q2StatusText`, `readQ2Status`, `readQ2MasterReply`,
//! `q2DiscoveryWire`, and the `Q2RconHost` rcon subset trait.
//! Handshake and rcon handling stay host-side (`q2_host`);
//! OOB framing is reused from the `q2_q3` kernel.

use std::collections::{BTreeMap, HashSet};

use crate::common_kernels::{DiscoveryRequestKind, DiscoveryWire};
use crate::endpoint::NetworkAddress;
use crate::q2_host::{Q2ConnectionlessHost, Q2LimitedRcon, Q2Profile};
use crate::q2_q3::{q2_out_of_band, Q2ConnectionlessMessage, Q2Protocol};

/// One status player.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2StatusPlayer {
    pub score: i64,
    pub ping: i64,
    pub name: String,
}

/// Q2 status text input.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Status {
    pub server_info: String,
    pub players: Vec<Q2StatusPlayer>,
}

/// `q2StatusText` (default capacity 1384).
pub fn q2_status_text(status: &Q2Status, maximum_bytes: usize) -> Result<String, String> {
    let mut result = format!("{}\n", status.server_info);
    if result.len() >= maximum_bytes {
        return Err("Q2 serverinfo exceeds status packet capacity".to_string());
    }
    for player in &status.players {
        let line = format!("{} {} \"{}\"\n", player.score, player.ping, player.name);
        if result.len() + line.len() >= maximum_bytes {
            break;
        }
        result.push_str(&line);
    }
    Ok(result)
}

/// Parsed server status.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerStatus {
    pub name: String,
    pub map: String,
    pub players: usize,
    pub max_players: i64,
    pub rules: BTreeMap<String, String>,
    pub player_details: Vec<Q2StatusPlayer>,
}

/// `readQ2Status(message, protocol)` over the whole OOB message:
/// the `command !== "print"` guard from the TS original, then the
/// body parse. The Rust `ServerStatus` carries no wire/protocol
/// field (callers attach their own protocol identity), matching
/// how the Rust discovery callers already set `wire` themselves.
pub fn read_q2_status_message(message: &Q2ConnectionlessMessage) -> Option<ServerStatus> {
    if message.command != "print" {
        return None;
    }
    read_q2_status(&message.body)
}

/// `readQ2Status` over the message body text.
pub fn read_q2_status(body: &str) -> Option<ServerStatus> {
    let mut lines = body.split('\n');
    let info = lines.next()?;
    if !info.starts_with('\\') {
        return None;
    }
    let fields: Vec<&str> = info[1..].split('\\').collect();
    let mut rules = BTreeMap::new();
    let mut i = 0;
    while i + 1 < fields.len() {
        rules.insert(fields[i].to_string(), fields[i + 1].to_string());
        i += 2;
    }
    let mut players = Vec::new();
    for line in lines {
        if let Some(m) = parse_player_line(line) {
            players.push(m);
        }
    }
    Some(ServerStatus {
        name: rules.get("hostname").cloned().unwrap_or_default(),
        map: rules.get("mapname").cloned().unwrap_or_default(),
        players: players.len(),
        max_players: rules
            .get("maxclients")
            .map(|v| v.parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
        rules,
        player_details: players,
    })
}

/// One `-?\d+ -?\d+ "(.*)"` player row (the TS `readQ2Status`
/// regex). JS `$` also matches before a trailing line terminator,
/// so a single trailing `\r` is tolerated.
fn parse_player_line(line: &str) -> Option<Q2StatusPlayer> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let (score, rest) = line.split_once(' ')?;
    let (ping, quoted) = rest.split_once(' ')?;
    let name = quoted.strip_prefix('"')?.strip_suffix('"')?;
    Some(Q2StatusPlayer {
        score: parse_status_int(score)?,
        ping: parse_status_int(ping)?,
        name: name.to_string(),
    })
}

/// `-?\d+` only (the regex class, ASCII digits); values outside
/// the `i64` range saturate instead of dropping the row, matching
/// how the TS `Number(...)` keeps oversized rows.
fn parse_status_int(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut value: i64 = 0;
    for byte in digits.bytes() {
        value = value
            .saturating_mul(10)
            .saturating_add((byte - b'0') as i64);
    }
    Some(if negative {
        value.saturating_neg()
    } else {
        value
    })
}

/// `readQ2MasterReply`: deduped IPv4 addresses (socket, port).
pub fn read_q2_master_reply(bytes: &[u8]) -> Result<Option<Vec<([u8; 4], u16)>>, String> {
    let mut start: usize = if bytes.len() >= 4 && bytes[..4] == [255, 255, 255, 255] {
        4
    } else {
        0
    };
    let prefix = &bytes[start..start.saturating_add(8).min(bytes.len())];
    if prefix.len() != 8 || prefix != b"servers " && prefix != b"servers\n" {
        return Ok(None);
    }
    start += 8;
    if !(bytes.len() - start).is_multiple_of(6) {
        return Err("Partial Q2 master address".to_string());
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut offset = start;
    while offset < bytes.len() {
        let port = u16::from_be_bytes([bytes[offset + 4], bytes[offset + 5]]);
        if port != 0 {
            let address = (
                [
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ],
                port,
            );
            if seen.insert(address) {
                found.push(address);
            }
        }
        offset += 6;
    }
    Ok(Some(found))
}

/// Wire version of a Q2 protocol identity (`protocol.version`).
fn q2_protocol_version(protocol: &Q2Protocol) -> u32 {
    match *protocol {
        Q2Protocol::Classic { version } => version,
        Q2Protocol::R1Q2 { version, .. } => version,
        Q2Protocol::Q2Pro { version, .. } => version,
        Q2Protocol::Rerelease { version } => version,
    }
}

/// `q2DiscoveryWire`: discovery queries, donor-master query, and
/// heartbeat payloads. The `status` thunk mirrors the TS
/// `() => Q2Status` argument so `heartbeat` reflects the status
/// at send time; queries ignore the challenge.
pub struct Q2DiscoveryWire<F> {
    protocol: Q2Protocol,
    status: F,
}

/// `q2DiscoveryWire(protocol, status)`.
pub fn q2_discovery_wire<F>(protocol: Q2Protocol, status: F) -> Q2DiscoveryWire<F>
where
    F: Fn() -> Q2Status,
{
    Q2DiscoveryWire { protocol, status }
}

impl<F> DiscoveryWire for Q2DiscoveryWire<F>
where
    F: Fn() -> Q2Status,
{
    fn query(&self, kind: DiscoveryRequestKind, _challenge: &str) -> Vec<u8> {
        match kind {
            DiscoveryRequestKind::Info => {
                q2_out_of_band(&format!("info {}", q2_protocol_version(&self.protocol)))
            }
            DiscoveryRequestKind::Status => q2_out_of_band("status"),
        }
    }

    fn master_query(&self) -> Vec<u8> {
        // Existing donor master implementation uses this bare
        // request, outside OOB framing (`stringToBytes("query")`).
        b"query".to_vec()
    }

    fn heartbeat(&self, active: bool) -> Vec<u8> {
        if active {
            let status = (self.status)();
            let text = match q2_status_text(&status, 1384) {
                Ok(text) => text,
                Err(message) => panic!("{message}"),
            };
            q2_out_of_band(&format!("heartbeat\n{text}"))
        } else {
            q2_out_of_band("shutdown")
        }
    }
}

/// `Q2RconHost`: the rcon subset of `Q2ConnectionlessHost`
/// (`profile`, `reply`, `rconPassword`, `limitedRcon`,
/// `rconRateAllowed`, `rechargeRconRate`, `executeRcon`).
/// Mirrors the TS `Pick` type, so an rcon-only host satisfies
/// `handleQ2Rcon` without `protocols`/`connect`.
pub trait Q2RconHost {
    fn profile(&self) -> Q2Profile;
    fn reply(&self, to: &NetworkAddress, bytes: &[u8]);
    fn rcon_password(&self) -> &str;
    fn limited_rcon(&self) -> Option<Q2LimitedRcon>;
    fn rcon_rate_allowed(&self, now: i64) -> bool;
    fn recharge_rcon_rate(&self);
    fn execute_rcon(
        &self,
        command: &str,
        limited: bool,
        output: &mut dyn FnMut(&str),
    ) -> Result<(), String>;
}

/// Every `Q2ConnectionlessHost` is a `Q2RconHost` (the TS
/// structural `Pick` identity); an rcon-only host implements
/// `Q2RconHost` directly.
impl<T: Q2ConnectionlessHost> Q2RconHost for T {
    fn profile(&self) -> Q2Profile {
        Q2ConnectionlessHost::profile(self)
    }

    fn reply(&self, to: &NetworkAddress, bytes: &[u8]) {
        Q2ConnectionlessHost::reply(self, to, bytes)
    }

    fn rcon_password(&self) -> &str {
        Q2ConnectionlessHost::rcon_password(self)
    }

    fn limited_rcon(&self) -> Option<Q2LimitedRcon> {
        Q2ConnectionlessHost::limited_rcon(self)
    }

    fn rcon_rate_allowed(&self, now: i64) -> bool {
        Q2ConnectionlessHost::rcon_rate_allowed(self, now)
    }

    fn recharge_rcon_rate(&self) {
        Q2ConnectionlessHost::recharge_rcon_rate(self)
    }

    fn execute_rcon(
        &self,
        command: &str,
        limited: bool,
        output: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        Q2ConnectionlessHost::execute_rcon(self, command, limited, output)
    }
}
