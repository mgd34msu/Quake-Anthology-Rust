// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake net_dgrm.c and QuakeWorld sv_main.c connectionless negotiation.
//! Port of `src/network/q1/handshake.ts` (NetQuake control subset).

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetQuakeControl {
    ConnectRequest {
        game: String,
        version: u8,
    },
    ServerInfoRequest {
        game: String,
        version: u8,
    },
    PlayerInfoRequest {
        player: u8,
    },
    RuleInfoRequest {
        previous: String,
    },
    Accept {
        port: u32,
    },
    Reject {
        reason: String,
    },
    ServerInfo {
        address: String,
        name: String,
        map: String,
        players: u8,
        max_players: u8,
        version: u8,
    },
    PlayerInfo {
        player: u8,
        name: String,
        colors: u32,
        frags: i32,
        seconds: i32,
        address: String,
    },
    RuleInfo {
        rule: Option<(String, String)>,
    },
}

pub const NETFLAG_CTL: u32 = 0x8000_0000;

fn write_byte(buf: &mut Vec<u8>, value: u8) {
    buf.push(value);
}
fn write_long(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}
fn write_string(buf: &mut Vec<u8>, value: &str) {
    buf.extend_from_slice(value.as_bytes());
    buf.push(0);
}

struct Reader<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> u8 {
        let value = *self.data.get(self.offset).unwrap_or(&0);
        self.offset += 1;
        value
    }
    fn long(&mut self) -> u32 {
        let value = u32::from_le_bytes([
            *self.data.get(self.offset).unwrap_or(&0),
            *self.data.get(self.offset + 1).unwrap_or(&0),
            *self.data.get(self.offset + 2).unwrap_or(&0),
            *self.data.get(self.offset + 3).unwrap_or(&0),
        ]);
        self.offset += 4;
        value
    }
    fn string(&mut self) -> String {
        let start = self.offset;
        while self.offset < self.data.len() && self.data[self.offset] != 0 {
            self.offset += 1;
        }
        let text = String::from_utf8_lossy(&self.data[start..self.offset]).to_string();
        self.offset += 1;
        text
    }
}

pub fn encode_control(message: &NetQuakeControl) -> Vec<u8> {
    let mut body = Vec::new();
    match message {
        NetQuakeControl::ConnectRequest { game, version } => {
            write_byte(&mut body, 1);
            write_string(&mut body, game);
            write_byte(&mut body, *version);
        }
        NetQuakeControl::ServerInfoRequest { game, version } => {
            write_byte(&mut body, 2);
            write_string(&mut body, game);
            write_byte(&mut body, *version);
        }
        NetQuakeControl::PlayerInfoRequest { player } => {
            write_byte(&mut body, 3);
            write_byte(&mut body, *player);
        }
        NetQuakeControl::RuleInfoRequest { previous } => {
            write_byte(&mut body, 4);
            write_string(&mut body, previous);
        }
        NetQuakeControl::Accept { port } => {
            write_byte(&mut body, 0x81);
            write_long(&mut body, *port);
        }
        NetQuakeControl::Reject { reason } => {
            write_byte(&mut body, 0x82);
            write_string(&mut body, reason);
        }
        NetQuakeControl::ServerInfo {
            address,
            name,
            map,
            players,
            max_players,
            version,
        } => {
            write_byte(&mut body, 0x83);
            write_string(&mut body, address);
            write_string(&mut body, name);
            write_string(&mut body, map);
            write_byte(&mut body, *players);
            write_byte(&mut body, *max_players);
            write_byte(&mut body, *version);
        }
        NetQuakeControl::PlayerInfo {
            player,
            name,
            colors,
            frags,
            seconds,
            address,
        } => {
            write_byte(&mut body, 0x84);
            write_byte(&mut body, *player);
            write_string(&mut body, name);
            write_long(&mut body, *colors);
            write_long(&mut body, *frags as u32);
            write_long(&mut body, *seconds as u32);
            write_string(&mut body, address);
        }
        NetQuakeControl::RuleInfo { rule } => {
            write_byte(&mut body, 0x85);
            if let Some((name, value)) = rule {
                write_string(&mut body, name);
                write_string(&mut body, value);
            }
        }
    }
    let total = 4 + body.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(NETFLAG_CTL | (total as u32)).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

pub fn decode_control(bytes: &[u8]) -> Result<NetQuakeControl, String> {
    if bytes.len() < 5 {
        return Err("Short control header".to_string());
    }
    let header = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if (header & 0xffff) != bytes.len() as u32 || (header >> 16) != 0x8000 {
        return Err("Invalid control header".to_string());
    }
    let mut reader = Reader {
        data: &bytes[4..],
        offset: 0,
    };
    let op = reader.byte();
    match op {
        1 | 2 => {
            let game = reader.string();
            let version = reader.byte();
            if op == 1 {
                Ok(NetQuakeControl::ConnectRequest { game, version })
            } else {
                Ok(NetQuakeControl::ServerInfoRequest { game, version })
            }
        }
        3 => Ok(NetQuakeControl::PlayerInfoRequest {
            player: reader.byte(),
        }),
        4 => Ok(NetQuakeControl::RuleInfoRequest {
            previous: reader.string(),
        }),
        0x81 => Ok(NetQuakeControl::Accept {
            port: reader.long(),
        }),
        0x82 => Ok(NetQuakeControl::Reject {
            reason: reader.string(),
        }),
        0x83 => {
            let address = reader.string();
            let name = reader.string();
            let map = reader.string();
            let players = reader.byte();
            let max_players = reader.byte();
            let version = reader.byte();
            Ok(NetQuakeControl::ServerInfo {
                address,
                name,
                map,
                players,
                max_players,
                version,
            })
        }
        0x84 => {
            let player = reader.byte();
            let name = reader.string();
            let colors = reader.long();
            let frags = reader.long() as i32;
            let seconds = reader.long() as i32;
            let address = reader.string();
            Ok(NetQuakeControl::PlayerInfo {
                player,
                name,
                colors,
                frags,
                seconds,
                address,
            })
        }
        0x85 => {
            if reader.offset >= reader.data.len() {
                return Ok(NetQuakeControl::RuleInfo { rule: None });
            }
            let name = reader.string();
            let value = reader.string();
            Ok(NetQuakeControl::RuleInfo {
                rule: Some((name, value)),
            })
        }
        _ => Err(format!("Unknown control opcode {}", op)),
    }
}


/// `answerNetQuakeControl` host hook result (`NetQuakeConnectionHost.connect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectResult {
    Accepted { port: u32 },
    Rejected { reason: String },
    Retry,
}

/// `NetQuakeConnectionHost` in `network/q1/handshake.ts`.
pub trait NetQuakeConnectionHost {
    fn server_info(&self) -> NetQuakeControl;
    fn player_info(&self, index: u8) -> Option<NetQuakeControl>;
    fn next_rule(&self, previous: &str) -> Option<(String, String)>;
    fn connect(&self, from: &crate::endpoint::NetworkAddress, now_ms: i64) -> ConnectResult;
}

/// `answerNetQuakeControl`: pure answer dispatch over the host hooks.
pub fn answer_net_quake_control(
    bytes: &[u8],
    from: &crate::endpoint::NetworkAddress,
    now_ms: i64,
    host: &dyn NetQuakeConnectionHost,
) -> Result<Option<Vec<u8>>, String> {
    let message = decode_control(bytes)?;
    Ok(match message {
        NetQuakeControl::ServerInfoRequest { game, .. } => {
            if game != "QUAKE" {
                None
            } else {
                Some(encode_control(&host.server_info()))
            }
        }
        NetQuakeControl::PlayerInfoRequest { player } => {
            host.player_info(player).map(|info| encode_control(&info))
        }
        NetQuakeControl::RuleInfoRequest { previous } => Some(encode_control(
            &NetQuakeControl::RuleInfo {
                rule: host.next_rule(&previous),
            },
        )),
        NetQuakeControl::ConnectRequest { game, version } => {
            if game != "QUAKE" {
                None
            } else if version != 3 {
                Some(encode_control(&NetQuakeControl::Reject {
                    reason: "Incompatible version.\n".to_string(),
                }))
            } else {
                match host.connect(from, now_ms) {
                    ConnectResult::Retry => None,
                    ConnectResult::Accepted { port } => {
                        Some(encode_control(&NetQuakeControl::Accept { port }))
                    }
                    ConnectResult::Rejected { reason } => {
                        Some(encode_control(&NetQuakeControl::Reject { reason }))
                    }
                }
            }
        }
        _ => None,
    })
}

/// `quakeWorldOutOfBand`.
pub fn quake_world_out_of_band(text: &str, nul: bool) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xff, 0xff, 0xff];
    bytes.extend(text.chars().map(|c| c as u8 & 0xff));
    if nul {
        bytes.push(0);
    }
    bytes
}

/// `readQuakeWorldOutOfBand`.
pub fn read_quake_world_out_of_band(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 4 || i32::from_le_bytes(bytes[0..4].try_into().unwrap()) != -1 {
        return Err("Not an out-of-band packet".to_string());
    }
    let mut text = String::new();
    for byte in &bytes[4..] {
        if *byte == 0 {
            break;
        }
        text.push(*byte as char);
    }
    Ok(text)
}

/// `quakeWorldCommandArguments`.
pub fn quake_world_command_arguments(text: &str) -> Vec<String> {
    let mut state = quake_core::common_parse::LegacyParseState::new(text);
    let mut args = Vec::new();
    while let Some(token) = quake_core::common_parse::parse_q1_token(
        &mut state,
        quake_core::common_parse::Q1Dialect::Quakeworld,
    ) {
        args.push(token);
    }
    args
}

/// `quakeWorldInfo`.
pub fn quake_world_info(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let parts: Vec<&str> = text.split('\\').collect();
    let offset = if parts.first() == Some(&"") { 1 } else { 0 };
    let mut i = offset;
    while i + 1 < parts.len() {
        out.insert(parts[i].to_string(), parts[i + 1].to_string());
        i += 2;
    }
    out
}

fn info_string(values: &std::collections::BTreeMap<String, String>) -> String {
    let mut text = String::new();
    for (key, value) in values {
        text.push('\\');
        text.push_str(key);
        text.push('\\');
        text.push_str(value);
    }
    text
}

/// `QuakeWorldChallenges`.
pub struct QuakeWorldChallenges<R: FnMut() -> u32> {
    records: std::collections::BTreeMap<String, (u32, i64)>,
    capacity: usize,
    random: R,
}

impl<R: FnMut() -> u32> QuakeWorldChallenges<R> {
    pub fn new(random: R) -> Self {
        Self::with_capacity(random, 1024)
    }

    pub fn with_capacity(random: R, capacity: usize) -> Self {
        Self { records: std::collections::BTreeMap::new(), capacity, random }
    }

    /// `issue`.
    pub fn issue(&mut self, address: &crate::endpoint::NetworkAddress, now_ms: i64) -> u32 {
        let key = crate::endpoint::address_key(address, false);
        if let Some(&(challenge, issued)) = self.records.get(&key) {
            if now_ms / 1000 - issued <= 30 {
                return challenge;
            }
            self.records.remove(&key);
        }
        if self.records.len() >= self.capacity {
            let oldest = self
                .records
                .iter()
                .min_by_key(|(_, &(_, issued))| issued)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.records.remove(&oldest);
            }
        }
        let challenge = ((self.random)() & 0x7fff_ffff) | 1;
        self.records.insert(key, (challenge, now_ms / 1000));
        challenge
    }

    /// `validate`.
    pub fn validate(
        &self,
        address: &crate::endpoint::NetworkAddress,
        challenge: u32,
        now_ms: Option<i64>,
    ) -> bool {
        let key = crate::endpoint::address_key(address, false);
        match self.records.get(&key) {
            Some(&(stored, issued)) => {
                stored == challenge
                    && (now_ms.is_none() || now_ms.unwrap() / 1000 - issued <= 30)
            }
            None => false,
        }
    }
}

/// `QuakeWorldConnectRequest`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeWorldConnectRequest {
    pub qport: i64,
    pub challenge: i64,
    pub userinfo: String,
    pub spectator: bool,
    pub donor_wide: bool,
}

/// `QuakeWorldConnectionHost.connect` result.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeWorldConnectResult {
    Accepted,
    Rejected { reason: String },
    Duplicate,
}

/// `QuakeWorldConnectionHost` in `network/q1/handshake.ts`.
pub trait QuakeWorldConnectionHost {
    fn password(&self) -> &str;
    fn spectator_password(&self) -> &str;
    fn rcon_password(&self) -> &str;
    fn high_characters(&self) -> bool;
    fn blocked(&self, from: &crate::endpoint::NetworkAddress) -> bool;
    fn connect(
        &self,
        request: &QuakeWorldConnectRequest,
        now_ms: i64,
    ) -> QuakeWorldConnectResult;
    fn status(&self) -> String;
    fn log(&self, sequence: i64) -> Option<String>;
    fn execute_admin(&self, command: &str, write: &mut dyn FnMut(&str)) -> Result<(), String>;
}

/// `QuakeWorldConnectionlessServer.receive` (async rcon reply assembly
/// runs through `execute_admin` inline).
pub fn quake_world_connectionless_receive(
    bytes: &[u8],
    from: &crate::endpoint::NetworkAddress,
    now_ms: i64,
    host: &dyn QuakeWorldConnectionHost,
    challenges: &mut QuakeWorldChallenges<impl FnMut() -> u32>,
    rcon_guard: &mut crate::rcon_guard::RconGuard,
) -> Result<Vec<Vec<u8>>, String> {
    if host.blocked(from) {
        return Ok(vec![quake_world_out_of_band("n\nbanned.\n", false)]);
    }
    let text = read_quake_world_out_of_band(bytes)?;
    let first_line = text.split('\n').next().unwrap_or("");
    let args = quake_world_command_arguments(first_line);
    let command = args.first().map(String::as_str).unwrap_or("");
    if command == "ping" || text == "k" {
        return Ok(vec![quake_world_out_of_band("l", false)]);
    }
    if command == "getchallenge" {
        let challenge = challenges.issue(from, now_ms);
        return Ok(vec![quake_world_out_of_band(&format!("c{challenge}"), false)]);
    }
    if command == "status" {
        return Ok(vec![quake_world_out_of_band(&format!("n{}", host.status()), false)]);
    }
    if command == "log" {
        let sequence = args.get(1).map(|token| token.parse::<i64>().unwrap_or(-1)).unwrap_or(-1);
        let reply = host.log(sequence);
        return Ok(vec![quake_world_out_of_band(reply.as_deref().unwrap_or("m"), false)]);
    }
    if command == "rcon" {
        let source = crate::endpoint::address_key(from, false);
        if !rcon_guard.permitted(&source, now_ms as f64) {
            return Ok(Vec::new());
        }
        let supplied = args.get(1).map(String::as_str).unwrap_or("");
        if !crate::rcon_guard::password_matches(host.rcon_password(), supplied) {
            rcon_guard.failed(&source, now_ms as f64);
            return Ok(vec![quake_world_out_of_band("nBad rcon_password.\n", false)]);
        }
        rcon_guard.succeeded(&source);
        let mut replies = Vec::new();
        let mut output = String::new();
        let command_text = args[2..].iter().map(|arg| format!("{arg} ")).collect::<Vec<_>>().join("");
        let host_ref: &dyn QuakeWorldConnectionHost = host;
        host_ref.execute_admin(&command_text, &mut |part| {
            for ch in part.chars() {
                output.push(ch);
                if output.len() >= 7995 {
                    replies.push(quake_world_out_of_band(&format!("n{output}"), false));
                    output.clear();
                }
            }
        })?;
        if !output.is_empty() {
            replies.push(quake_world_out_of_band(&format!("n{output}"), false));
        }
        return Ok(replies);
    }
    if command != "connect" {
        return Ok(Vec::new());
    }
    if args.get(1).map(String::as_str) != Some("28") {
        return Ok(vec![quake_world_out_of_band("n\nServer uses QuakeWorld protocol 28.\n", false)]);
    }
    let qport = args.get(2).and_then(|token| token.parse::<i64>().ok()).unwrap_or(-1);
    let challenge = args.get(3).and_then(|token| token.parse::<i64>().ok()).unwrap_or(-1);
    if !(0..=65535).contains(&qport) || !challenges.validate(from, challenge as u32, Some(now_ms)) {
        return Ok(vec![quake_world_out_of_band("n\nBad challenge.\n", false)]);
    }
    let info_text = args.get(4).map(|token| token.chars().take(1022).collect::<String>()).unwrap_or_default();
    let mut info = quake_world_info(&info_text);
    let spectator_key = info.get("spectator").cloned().unwrap_or_default();
    let spectator = !spectator_key.is_empty() && spectator_key != "0";
    let password = if spectator { host.spectator_password() } else { host.password() };
    let supplied = if spectator { spectator_key.clone() } else { info.get("password").cloned().unwrap_or_default() };
    if !password.is_empty() && password.to_lowercase() != "none" && password != supplied {
        let reason = if spectator {
            "\nrequires a spectator password\n\n"
        } else {
            "\nserver requires a password\n\n"
        };
        return Ok(vec![quake_world_out_of_band(&format!("n{reason}"), false)]);
    }
    info.remove(if spectator { "spectator" } else { "password" });
    if spectator {
        info.insert("*spectator".to_string(), "1".to_string());
    }
    let donor_wide = info.get("*wide") == Some(&"1".to_string());
    let mut userinfo = info_string(&info);
    if !host.high_characters() {
        userinfo = userinfo
            .chars()
            .filter(|ch| (*ch as u32) > 31 && (*ch as u32) <= 127)
            .collect();
    }
    userinfo = userinfo.chars().take(195).collect();
    match host.connect(
        &QuakeWorldConnectRequest { qport, challenge, userinfo, spectator, donor_wide },
        now_ms,
    ) {
        QuakeWorldConnectResult::Duplicate => Ok(Vec::new()),
        QuakeWorldConnectResult::Accepted => Ok(vec![quake_world_out_of_band("j", false)]),
        QuakeWorldConnectResult::Rejected { reason } => {
            Ok(vec![quake_world_out_of_band(&format!("n{reason}"), false)])
        }
    }
}

/// `QuakeWorldConnectState`.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeWorldConnectState {
    Challenge { sent_at: f64 },
    Connect { challenge: i64, sent_at: f64 },
    Connected,
    Rejected { reason: String },
}

/// `QuakeWorldConnectClient`.
pub struct QuakeWorldConnectClient {
    pub qport: i64,
    pub userinfo: String,
    pub state: QuakeWorldConnectState,
}

impl QuakeWorldConnectClient {
    pub fn new(qport: i64, userinfo: String) -> Self {
        Self { qport, userinfo, state: QuakeWorldConnectState::Challenge { sent_at: f64::NEG_INFINITY } }
    }

    /// `next`.
    pub fn next(&mut self, now_ms: i64) -> Option<Vec<u8>> {
        let state = self.state.clone();
        let sent_at = match &state {
            QuakeWorldConnectState::Challenge { sent_at }
            | QuakeWorldConnectState::Connect { sent_at, .. } => *sent_at,
            _ => return None,
        };
        if (now_ms as f64) - sent_at < 5000.0 {
            return None;
        }
        match state {
            QuakeWorldConnectState::Challenge { .. } => {
                self.state = QuakeWorldConnectState::Challenge { sent_at: now_ms as f64 };
                Some(quake_world_out_of_band("getchallenge\n", false))
            }
            QuakeWorldConnectState::Connect { challenge, .. } => {
                self.state = QuakeWorldConnectState::Connect { challenge, sent_at: now_ms as f64 };
                Some(quake_world_out_of_band(
                    &format!("connect 28 {} {} \"{}\"\n", self.qport, challenge, self.userinfo),
                    false,
                ))
            }
            _ => None,
        }
    }

    /// `receive`.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), String> {
        let text = read_quake_world_out_of_band(bytes)?;
        if let Some(rest) = text.strip_prefix('c') {
            if let Ok(challenge) = rest.parse::<i64>() {
                self.state = QuakeWorldConnectState::Connect { challenge, sent_at: f64::NEG_INFINITY };
            }
        } else if text == "j" {
            self.state = QuakeWorldConnectState::Connected;
        } else if let Some(reason) = text.strip_prefix('n') {
            self.state = QuakeWorldConnectState::Rejected { reason: reason.to_string() };
        }
        Ok(())
    }
}

/// `quakeWorldHeartbeat`.
pub fn quake_world_heartbeat(sequence: i64, active_clients: i64) -> Vec<u8> {
    quake_world_out_of_band(&format!("a\n{sequence}\n{active_clients}\n"), false)
}

/// `quakeWorldShutdown`.
pub fn quake_world_shutdown() -> Vec<u8> {
    quake_world_out_of_band("C\n", false)
}

/// `NetQuakeConnectState`.
#[derive(Clone, Debug, PartialEq)]
pub enum NetQuakeConnectState {
    Waiting { attempts: u32, sent_at: f64 },
    Connected { port: u32 },
    Rejected { reason: String },
}

/// `NetQuakeConnectClient`.
pub struct NetQuakeConnectClient {
    pub state: NetQuakeConnectState,
}

impl NetQuakeConnectClient {
    pub fn new() -> Self {
        Self {
            state: NetQuakeConnectState::Waiting { attempts: 0, sent_at: f64::NEG_INFINITY },
        }
    }

    /// `next`.
    pub fn next(&mut self, now_ms: i64) -> Option<Vec<u8>> {
        let NetQuakeConnectState::Waiting { attempts, sent_at } = self.state else {
            return None;
        };
        if (now_ms as f64) - sent_at < 2500.0 {
            return None;
        }
        if attempts == 3 {
            self.state = NetQuakeConnectState::Rejected { reason: "No response".to_string() };
            return None;
        }
        self.state = NetQuakeConnectState::Waiting { attempts: attempts + 1, sent_at: now_ms as f64 };
        Some(encode_control(&NetQuakeControl::ConnectRequest { game: "QUAKE".to_string(), version: 3 }))
    }

    /// `receive`.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), String> {
        let message = decode_control(bytes)?;
        match message {
            NetQuakeControl::Reject { reason } => {
                self.state = NetQuakeConnectState::Rejected { reason };
            }
            NetQuakeControl::Accept { port } => {
                if !(1..=65535).contains(&port) {
                    return Err("Invalid accepted port".to_string());
                }
                self.state = NetQuakeConnectState::Connected { port };
            }
            _ => {}
        }
        Ok(())
    }
}

/// `QuakeWorldMasterHeartbeat`.
pub struct QuakeWorldMasterHeartbeat {
    previous_ms: f64,
    sequence: i64,
}

impl QuakeWorldMasterHeartbeat {
    pub fn new() -> Self {
        Self { previous_ms: f64::NEG_INFINITY, sequence: 0 }
    }

    /// `next`.
    pub fn next(&mut self, now_ms: i64, active_clients: i64, force: bool) -> Option<Vec<u8>> {
        if !force && (now_ms as f64) - self.previous_ms < 300000.0 {
            return None;
        }
        self.previous_ms = now_ms as f64;
        self.sequence += 1;
        Some(quake_world_heartbeat(self.sequence, active_clients))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_round_trips() {
        let message = NetQuakeControl::ConnectRequest {
            game: "QW".to_string(),
            version: 28,
        };
        let encoded = encode_control(&message);
        assert_eq!(decode_control(&encoded).unwrap(), message);
    }

    #[test]
    fn rejects_bad_header() {
        assert!(decode_control(b"bad").is_err());
        let mut bytes = encode_control(&NetQuakeControl::Reject {
            reason: "full".to_string(),
        });
        bytes[0] = 0;
        assert!(decode_control(&bytes).is_err());
    }

    #[test]
    fn out_of_band_round_trip() {
        let bytes = quake_world_out_of_band("ping", true);
        assert_eq!(bytes[0..4], [0xff, 0xff, 0xff, 0xff]);
        assert_eq!(read_quake_world_out_of_band(&bytes).unwrap(), "ping");
        assert!(read_quake_world_out_of_band(b"nope").is_err());
    }

    #[test]
    fn challenges_issue_and_validate() {
        use crate::endpoint::NetworkAddress;
        let from = NetworkAddress::Ipv4 { host: [1, 2, 3, 4], port: 27015 };
        let mut challenges = QuakeWorldChallenges::new(|| 42);
        let first = challenges.issue(&from, 1_000);
        assert_eq!(first, 43); // 42 | 1
        assert_eq!(challenges.issue(&from, 2_000), first);
        assert!(challenges.validate(&from, first, Some(2_000)));
        assert!(!challenges.validate(&from, first + 1, Some(2_000)));
        assert!(!challenges.validate(&from, first, Some(100_000)));
    }

    #[test]
    fn connect_client_state_machine() {
        let mut client = QuakeWorldConnectClient::new(27015, "name\\player".to_string());
        let send = client.next(10_000).unwrap();
        assert_eq!(read_quake_world_out_of_band(&send).unwrap(), "getchallenge\n");
        assert!(client.next(10_100).is_none());
        client.receive(&quake_world_out_of_band("c12345", false)).unwrap();
        let connect = client.next(16_000).unwrap();
        assert_eq!(
            read_quake_world_out_of_band(&connect).unwrap(),
            "connect 28 27015 12345 \"name\\player\"\n"
        );
        client.receive(&quake_world_out_of_band("j", false)).unwrap();
        assert_eq!(client.state, QuakeWorldConnectState::Connected);
    }

    #[test]
    fn connectionless_ping_and_status() {
        use crate::endpoint::NetworkAddress;
        struct Host;
        impl QuakeWorldConnectionHost for Host {
            fn password(&self) -> &str { "" }
            fn spectator_password(&self) -> &str { "" }
            fn rcon_password(&self) -> &str { "" }
            fn high_characters(&self) -> bool { true }
            fn blocked(&self, _from: &NetworkAddress) -> bool { false }
            fn connect(&self, _request: &QuakeWorldConnectRequest, _now: i64) -> QuakeWorldConnectResult {
                QuakeWorldConnectResult::Accepted
            }
            fn status(&self) -> String { "stat".to_string() }
            fn log(&self, _sequence: i64) -> Option<String> { None }
            fn execute_admin(&self, _command: &str, _write: &mut dyn FnMut(&str)) -> Result<(), String> { Ok(()) }
        }
        let from = NetworkAddress::Loopback { id: "0".to_string() };
        let mut challenges = QuakeWorldChallenges::new(|| 1);
        let mut guard = crate::rcon_guard::RconGuard::new(4, 64);
        let host = Host;
        let ping = quake_world_connectionless_receive(
            &quake_world_out_of_band("ping\n", false),
            &from, 0, &host, &mut challenges, &mut guard,
        )
        .unwrap();
        assert_eq!(read_quake_world_out_of_band(&ping[0]).unwrap(), "l");
        let status = quake_world_connectionless_receive(
            &quake_world_out_of_band("status\n", false),
            &from, 0, &host, &mut challenges, &mut guard,
        )
        .unwrap();
        assert_eq!(read_quake_world_out_of_band(&status[0]).unwrap(), "nstat");
    }

    #[test]
    fn netquake_client_retries() {
        let mut client = NetQuakeConnectClient::new();
        assert!(client.next(10_000).is_some());
        assert!(client.next(10_100).is_none());
        client.next(13_000);
        client.next(16_000);
        assert!(client.next(19_000).is_none());
        assert!(matches!(client.state, NetQuakeConnectState::Rejected { .. }));
    }

    #[test]
    fn answer_dispatch() {
        use crate::endpoint::NetworkAddress;
        struct Host;
        impl NetQuakeConnectionHost for Host {
            fn server_info(&self) -> NetQuakeControl {
                NetQuakeControl::ServerInfo {
                    address: "1.2.3.4".to_string(),
                    name: "x".to_string(),
                    map: "start".to_string(),
                    players: 0,
                    max_players: 8,
                    version: 3,
                }
            }
            fn player_info(&self, _player: u8) -> Option<NetQuakeControl> {
                None
            }
            fn next_rule(&self, _previous: &str) -> Option<(String, String)> {
                None
            }
            fn connect(&self, _from: &NetworkAddress, _now: i64) -> ConnectResult {
                ConnectResult::Retry
            }
        }
        let from = NetworkAddress::Loopback { id: "0".to_string() };
        let host = Host;
        let req = encode_control(&NetQuakeControl::ServerInfoRequest {
            game: "QUAKE".to_string(),
            version: 3,
        });
        assert!(answer_net_quake_control(&req, &from, 0, &host).unwrap().is_some());
        let other = encode_control(&NetQuakeControl::ServerInfoRequest {
            game: "OTHER".to_string(),
            version: 3,
        });
        assert_eq!(answer_net_quake_control(&other, &from, 0, &host).unwrap(), None);
        let connect = encode_control(&NetQuakeControl::ConnectRequest {
            game: "QUAKE".to_string(),
            version: 3,
        });
        assert_eq!(answer_net_quake_control(&connect, &from, 0, &host).unwrap(), None);
    }
}
