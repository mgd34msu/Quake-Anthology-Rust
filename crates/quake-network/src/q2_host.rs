// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_host; in crates/quake-network/src/lib.rs
//! Q2 client/server session hosts.
//! Port of `src/network/q2/handshake.ts` (`Q2ClientHandshake`,
//! `Q2ChallengeTable`, `q2KexSeatUserinfo`) and the rcon leg of
//! `src/network/q2/connectionless.ts` (`handleQ2Rcon`). The
//! connect/challenge codecs live in `q2_connect`, OOB framing in
//! `q2_q3`, the channel in `q2_channel`, and status text in
//! `q2_connectionless` / `q2_discovery`.

use crate::endpoint::{address_key, same_address, NetworkAddress};
use crate::q2_connect::{
    read_q2_challenge, read_q2_download_server, write_q2_connect, ConnectProtocol, Q2ConnectRequest,
};
use crate::q2_q3::{q2_out_of_band, read_q2_out_of_band, Q2ConnectionlessMessage};
use crate::rcon_guard::{password_matches, RconGuard};

/// Wire version of a connect dialect preference.
pub fn connect_protocol_version(protocol: &ConnectProtocol) -> i32 {
    match protocol {
        ConnectProtocol::Classic => 34,
        ConnectProtocol::R1Q2(_) => 35,
        ConnectProtocol::Q2Pro(_) => 36,
        ConnectProtocol::Rerelease => 1038,
        ConnectProtocol::PrivateClassic => 4038,
        ConnectProtocol::Kex => 2023,
    }
}

/// `Q2ClientHandshakeState`.
#[derive(Clone, Debug)]
pub enum Q2HandshakeState {
    Challenging {
        last_sent: Option<i64>,
    },
    Connecting {
        request: Q2ConnectRequest,
        last_sent: Option<i64>,
    },
    Connected {
        request: Q2ConnectRequest,
        download_server: Option<String>,
    },
    Rejected {
        reason: String,
    },
}

/// `Q2ClientHandshake`: getchallenge → challenge → connect →
/// client_connect with 3-second retries. Userinfo/social are
/// re-read on every poll, mirroring the TS closures.
pub struct Q2ClientHandshake {
    remote: NetworkAddress,
    preferences: Vec<ConnectProtocol>,
    qport: i64,
    userinfo: Box<dyn Fn() -> String>,
    payload_bytes: i64,
    retry_milliseconds: i64,
    social_id: Box<dyn Fn() -> String>,
    pub state: Q2HandshakeState,
}

impl Q2ClientHandshake {
    pub fn new(
        remote: NetworkAddress,
        preferences: Vec<ConnectProtocol>,
        qport: i64,
        userinfo: impl Fn() -> String + 'static,
        payload_bytes: i64,
        retry_milliseconds: i64,
        social_id: impl Fn() -> String + 'static,
    ) -> Result<Self, String> {
        if preferences.is_empty() {
            return Err("Q2 handshake needs an explicit protocol preference".to_string());
        }
        let state = if preferences[0] == ConnectProtocol::Kex {
            Q2HandshakeState::Connecting {
                request: Q2ConnectRequest {
                    protocol: ConnectProtocol::Kex,
                    qport: 0,
                    challenge: 0,
                    userinfo: userinfo(),
                    payload_bytes: 65527,
                    channel_new: false,
                    compression: false,
                    social_ids: vec![social_id()],
                },
                last_sent: None,
            }
        } else {
            Q2HandshakeState::Challenging { last_sent: None }
        };
        Ok(Self {
            remote,
            preferences,
            qport,
            userinfo: Box::new(userinfo),
            payload_bytes,
            retry_milliseconds,
            social_id: Box::new(social_id),
            state,
        })
    }

    /// `poll`: emits the next OOB packet when the retry window
    /// has elapsed, else `None`.
    pub fn poll(&mut self, now: i64) -> Option<Vec<u8>> {
        let last_sent = match &self.state {
            Q2HandshakeState::Challenging { last_sent } => *last_sent,
            Q2HandshakeState::Connecting { last_sent, .. } => *last_sent,
            _ => return None,
        };
        if let Some(last) = last_sent {
            if now - last < self.retry_milliseconds {
                return None;
            }
        }
        match std::mem::replace(
            &mut self.state,
            Q2HandshakeState::Challenging { last_sent: None },
        ) {
            Q2HandshakeState::Challenging { .. } => {
                self.state = Q2HandshakeState::Challenging {
                    last_sent: Some(now),
                };
                Some(q2_out_of_band("getchallenge\n"))
            }
            Q2HandshakeState::Connecting { mut request, .. } => {
                request.userinfo = (self.userinfo)();
                if request.protocol == ConnectProtocol::Kex {
                    request.social_ids = vec![(self.social_id)()];
                }
                let bytes = write_q2_connect(&request).ok();
                let bytes = bytes?;
                self.state = Q2HandshakeState::Connecting {
                    request,
                    last_sent: Some(now),
                };
                Some(bytes)
            }
            _ => None,
        }
    }

    /// `receive`: handles `challenge` and `client_connect`
    /// replies from the remote; returns true when consumed.
    pub fn receive(&mut self, from: &NetworkAddress, message: &Q2ConnectionlessMessage) -> bool {
        if !same_address(from, &self.remote, false) {
            return false;
        }
        if message.command == "challenge"
            && !matches!(self.state, Q2HandshakeState::Connected { .. })
        {
            let Ok((challenge, versions)) = read_q2_challenge(message) else {
                return false;
            };
            let Some(protocol) = self
                .preferences
                .iter()
                .find(|candidate| versions.contains(&(connect_protocol_version(candidate) as i64)))
                .copied()
            else {
                self.state = Q2HandshakeState::Rejected {
                    reason: "No compatible advertised Quake II protocol".to_string(),
                };
                return true;
            };
            if protocol == ConnectProtocol::Kex {
                self.state = Q2HandshakeState::Rejected {
                    reason: "KEX native live transport connect is unbound".to_string(),
                };
                return true;
            }
            let version = connect_protocol_version(&protocol);
            self.state = Q2HandshakeState::Connecting {
                request: Q2ConnectRequest {
                    protocol,
                    qport: if version == 34 {
                        self.qport & 65535
                    } else {
                        self.qport & 255
                    },
                    challenge,
                    userinfo: (self.userinfo)(),
                    payload_bytes: self.payload_bytes,
                    channel_new: !(version == 34 || version == 35),
                    compression: version != 34,
                    social_ids: Vec::new(),
                },
                last_sent: None,
            };
            return true;
        }
        if message.command == "client_connect" {
            if let Q2HandshakeState::Connecting { request, .. } = self.state.clone() {
                if request.protocol != ConnectProtocol::Kex
                    || message.arguments.first().map(String::as_str) == Some("2023")
                {
                    let args: Vec<&str> = message.arguments.iter().map(String::as_str).collect();
                    self.state = Q2HandshakeState::Connected {
                        request,
                        download_server: read_q2_download_server(&args, Some(&self.remote)),
                    };
                    return true;
                }
            }
        }
        false
    }
}

/// `CHALLENGE_LIFETIME_MILLISECONDS`.
pub const Q2_CHALLENGE_LIFETIME_MILLISECONDS: i64 = 30000;

/// `Q2ChallengeTable`: per-address challenges valid for 30 s.
pub struct Q2ChallengeTable {
    entries: Vec<(String, i64, i64)>,
    random: Box<dyn FnMut() -> u32>,
    capacity: usize,
}

impl Q2ChallengeTable {
    pub fn new(random: impl FnMut() -> u32 + 'static) -> Self {
        Self::with_capacity(random, 1024)
    }

    pub fn with_capacity(random: impl FnMut() -> u32 + 'static, capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            random: Box::new(random),
            capacity,
        }
    }

    fn slot(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(entry, _, _)| entry == key)
    }

    pub fn issue(&mut self, from: &NetworkAddress, now: i64) -> i64 {
        let key = address_key(from, false);
        if let Some(index) = self.slot(&key) {
            if now - self.entries[index].2 <= Q2_CHALLENGE_LIFETIME_MILLISECONDS {
                return self.entries[index].1;
            }
            self.entries.remove(index);
        }
        if self.entries.len() >= self.capacity {
            let mut oldest = 0;
            for index in 1..self.entries.len() {
                if self.entries[index].2 < self.entries[oldest].2 {
                    oldest = index;
                }
            }
            self.entries.remove(oldest);
        }
        let value = ((self.random)() & 0x7fffffff) as i64;
        self.entries.push((key, value, now));
        value
    }

    pub fn validate(&self, from: &NetworkAddress, challenge: i64, now: i64) -> bool {
        if matches!(from, NetworkAddress::Loopback { .. }) {
            return true;
        }
        let key = address_key(from, false);
        match self.slot(&key) {
            Some(index) => {
                let (_, value, time) = &self.entries[index];
                *value == challenge
                    && (now == 0 || now - time <= Q2_CHALLENGE_LIFETIME_MILLISECONDS)
            }
            None => false,
        }
    }

    /// `reply`: OOB `challenge <n> p=<versions>`.
    pub fn reply(
        &mut self,
        from: &NetworkAddress,
        now: i64,
        protocols: &[ConnectProtocol],
    ) -> Vec<u8> {
        let number = self.issue(from, now);
        let mut versions: Vec<i64> = protocols
            .iter()
            .map(|p| connect_protocol_version(p) as i64)
            .collect();
        versions.sort_unstable();
        versions.dedup();
        q2_out_of_band(&format!(
            "challenge {number} p={}",
            versions
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ))
    }
}

/// `q2KexSeatUserinfo`: folds the `_<seat>` suffixed twins back
/// onto their base keys for one seat.
pub fn q2_kex_seat_userinfo(text: &str, seat: i64) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let parts: Vec<&str> = text.split('\\').collect();
    let start = if text.starts_with('\\') { 1 } else { 0 };
    let mut base: Vec<(String, String)> = Vec::new();
    let mut selected: Vec<(String, String)> = Vec::new();
    let mut index = start;
    while index < parts.len() {
        let key = parts[index];
        let value = parts
            .get(index + 1)
            .ok_or_else(|| "Invalid KEX userinfo pairs".to_string())?;
        if let Some(underscore) = key.rfind('_') {
            let suffix = &key[underscore + 1..];
            if let Ok(number) = suffix.parse::<i64>() {
                if number == seat {
                    let base_key = key[..underscore].to_string();
                    match selected.iter_mut().find(|(entry, _)| *entry == base_key) {
                        Some(slot) => slot.1 = (*value).to_string(),
                        None => selected.push((base_key, (*value).to_string())),
                    }
                }
                index += 2;
                continue;
            }
        }
        match base.iter_mut().find(|(entry, _)| *entry == *key) {
            Some(slot) => slot.1 = (*value).to_string(),
            None => base.push((key.to_string(), (*value).to_string())),
        }
        index += 2;
    }
    for (key, value) in selected {
        match base.iter_mut().find(|(entry, _)| *entry == key) {
            Some(slot) => slot.1 = value,
            None => base.push((key, value)),
        }
    }
    Ok(base
        .iter()
        .map(|(key, value)| format!("\\{key}\\{value}"))
        .collect())
}

/// Q2 rcon host profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2Profile {
    Classic,
    Rerelease,
}

/// `Q2ConnectAdmission`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ConnectAdmission {
    Accepted { response_arguments: Option<String> },
    Rejected { reason: String },
}

/// Limited rcon credentials (rerelease).
#[derive(Clone, Debug)]
pub struct Q2LimitedRcon {
    pub password: String,
    pub prefixes: Vec<String>,
}

/// `Q2ConnectionlessHost` (sync form; rcon execution is
/// blocking and output is streamed through `output`).
pub trait Q2ConnectionlessHost {
    fn profile(&self) -> Q2Profile;
    fn protocols(&self) -> Vec<ConnectProtocol>;
    fn connect(&self, from: &NetworkAddress, request: &Q2ConnectRequest) -> Q2ConnectAdmission;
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

/// `handleQ2Rcon`: rate gate → password guard → prefix gate →
/// byte-bounded output assembly (`print\n` replies, 1383-char
/// buffer, final flush even on error).
pub fn handle_q2_rcon(
    host: &dyn Q2ConnectionlessHost,
    from: &NetworkAddress,
    message: &Q2ConnectionlessMessage,
    now: i64,
    guard: &mut RconGuard,
) -> Result<(), String> {
    let reply = |text: &str| host.reply(from, &q2_out_of_band(text));
    let profile = host.profile();
    if profile == Q2Profile::Rerelease && !host.rcon_rate_allowed(now) {
        return Ok(());
    }
    let source = address_key(from, false);
    if !guard.permitted(&source, now as f64) {
        return Ok(());
    }
    let password = message.arguments.first().map(String::as_str).unwrap_or("");
    let full = host.rcon_password();
    let limit = host.limited_rcon();
    let full_match = password_matches(full, password);
    let limited = !full_match
        && profile == Q2Profile::Rerelease
        && limit
            .as_ref()
            .is_some_and(|limit| password_matches(&limit.password, password));
    if !full_match && !limited {
        guard.failed(&source, now as f64);
        reply("print\nBad rcon_password.\n");
        return Ok(());
    }
    guard.succeeded(&source);
    if profile == Q2Profile::Rerelease {
        host.recharge_rcon_rate();
    }
    let cursor = skip_two_tokens(&message.text);
    let command = match profile {
        Q2Profile::Classic => message.arguments[1..].join(" ") + " ",
        Q2Profile::Rerelease => message.text[cursor..].trim_start().to_string(),
    };
    if limited {
        let allowed = limit.as_ref().is_some_and(|limit| {
            limit
                .prefixes
                .iter()
                .any(|prefix| command.starts_with(prefix.as_str()))
        });
        if !allowed {
            reply("print\nThis command is not permitted.\n");
            return Ok(());
        }
    }
    let mut buffered = String::new();
    let mut error: Option<String> = None;
    host.execute_rcon(&command, limited, &mut |part| {
        for character in part.chars() {
            if character as u32 > 255 {
                error = Some("Q2 rcon output requires byte characters".to_string());
                return;
            }
            if buffered.len() == 1383 {
                reply(&format!("print\n{buffered}"));
                buffered.clear();
            }
            buffered.push(character);
        }
    })?;
    if let Some(message) = error {
        if !buffered.is_empty() {
            reply(&format!("print\n{buffered}"));
        }
        return Err(message);
    }
    if !buffered.is_empty() {
        reply(&format!("print\n{buffered}"));
    }
    Ok(())
}

fn skip_two_tokens(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    for _ in 0..2 {
        while cursor < bytes.len() && bytes[cursor] != b' ' {
            cursor += 1;
        }
        while cursor < bytes.len() && bytes[cursor] == b' ' {
            cursor += 1;
        }
    }
    cursor
}

/// `readQ2OutOfBand` convenience for host ports.
pub fn read_q2_connectionless(bytes: &[u8]) -> Option<Q2ConnectionlessMessage> {
    read_q2_out_of_band(bytes)
}

#[cfg(test)]
mod q2_host_tests {
    use super::*;

    fn remote() -> NetworkAddress {
        NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 27910,
        }
    }

    #[test]
    fn client_handshake_loopback() {
        let remote = remote();
        let mut client = Q2ClientHandshake::new(
            remote.clone(),
            vec![ConnectProtocol::Classic],
            27910,
            || "\\name\\Al".to_string(),
            1390,
            3000,
            || String::new(),
        )
        .unwrap();
        let challenge_request = client.poll(0).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&challenge_request[4..]),
            "getchallenge\n"
        );
        assert!(client.poll(1).is_none());
        let challenge_packet = q2_out_of_band("challenge 77 p=34");
        let message = read_q2_out_of_band(&challenge_packet).unwrap();
        assert!(client.receive(&remote, &message));
        let connect = client.poll(3000).unwrap();
        let text = String::from_utf8_lossy(&connect[4..]).to_string();
        assert!(text.starts_with("connect 34"));
        let done_packet = q2_out_of_band("client_connect");
        let done = read_q2_out_of_band(&done_packet).unwrap();
        assert!(client.receive(&remote, &done));
        assert!(matches!(client.state, Q2HandshakeState::Connected { .. }));
        // Foreign address and terminal polling.
        let other = NetworkAddress::Ipv4 {
            host: [8, 8, 8, 8],
            port: 27910,
        };
        assert!(!client.receive(&other, &message));
        assert!(client.poll(6000).is_none());
    }

    #[test]
    fn challenge_rejects_incompatible() {
        let remote = remote();
        let mut client = Q2ClientHandshake::new(
            remote.clone(),
            vec![ConnectProtocol::Classic],
            27910,
            || "\\name\\Al".to_string(),
            1390,
            3000,
            || String::new(),
        )
        .unwrap();
        client.poll(0);
        let packet = q2_out_of_band("challenge 5 p=36");
        let message = read_q2_out_of_band(&packet).unwrap();
        assert!(client.receive(&remote, &message));
        assert!(matches!(client.state, Q2HandshakeState::Rejected { .. }));
    }

    #[test]
    fn challenge_table_lifetime() {
        let mut table = Q2ChallengeTable::new(|| 12345);
        let from = remote();
        let value = table.issue(&from, 0);
        assert_eq!(value, 12345);
        assert_eq!(table.issue(&from, 1000), 12345);
        assert!(table.validate(&from, 12345, 30000));
        assert!(!table.validate(&from, 12345, 30001));
        let loopback = NetworkAddress::Loopback {
            id: "local".to_string(),
        };
        assert!(table.validate(&loopback, 1, 99999));
        let reply = table.reply(
            &from,
            40000,
            &[ConnectProtocol::Classic, ConnectProtocol::Q2Pro(1015)],
        );
        let text = String::from_utf8_lossy(&reply[4..]).to_string();
        assert!(text.starts_with("challenge "));
        assert!(text.contains("p=34,36"));
    }

    #[test]
    fn kex_userinfo_roundtrip() {
        let folded = q2_kex_seat_userinfo("\\name\\Al\\name_1\\Bo\\hand\\3\\hand_1\\4", 1).unwrap();
        assert!(folded.contains("\\name\\Bo"));
        assert!(folded.contains("\\hand\\4"));
        assert_eq!(q2_kex_seat_userinfo("", 0).unwrap(), "");
        let mut table = Q2ChallengeTable::new(|| 1);
        let _ = table.issue(&remote(), 0);
        let _ = read_q2_challenge(&read_q2_out_of_band(&q2_out_of_band("challenge 9")).unwrap())
            .unwrap();
    }

    #[test]
    fn rcon_handle_flow() {
        struct Host {
            replies: std::sync::Mutex<Vec<Vec<u8>>>,
        }
        impl Q2ConnectionlessHost for Host {
            fn profile(&self) -> Q2Profile {
                Q2Profile::Classic
            }
            fn protocols(&self) -> Vec<ConnectProtocol> {
                vec![ConnectProtocol::Classic]
            }
            fn connect(
                &self,
                _from: &NetworkAddress,
                _request: &Q2ConnectRequest,
            ) -> Q2ConnectAdmission {
                Q2ConnectAdmission::Accepted {
                    response_arguments: None,
                }
            }
            fn reply(&self, _to: &NetworkAddress, bytes: &[u8]) {
                self.replies.lock().unwrap().push(bytes.to_vec());
            }
            fn rcon_password(&self) -> &str {
                "pw"
            }
            fn limited_rcon(&self) -> Option<Q2LimitedRcon> {
                None
            }
            fn rcon_rate_allowed(&self, _now: i64) -> bool {
                true
            }
            fn recharge_rcon_rate(&self) {}
            fn execute_rcon(
                &self,
                command: &str,
                _limited: bool,
                output: &mut dyn FnMut(&str),
            ) -> Result<(), String> {
                assert!(command.starts_with("status"));
                output("ok\n");
                Ok(())
            }
        }
        let host = Host {
            replies: std::sync::Mutex::new(Vec::new()),
        };
        let mut guard = RconGuard::new(3, 16);
        let from = remote();
        let bad = read_q2_out_of_band(&q2_out_of_band("rcon wrong status")).unwrap();
        handle_q2_rcon(&host, &from, &bad, 0, &mut guard).unwrap();
        assert_eq!(host.replies.lock().unwrap().len(), 1);
        let good = read_q2_out_of_band(&q2_out_of_band("rcon pw status")).unwrap();
        handle_q2_rcon(&host, &from, &good, 1000, &mut guard).unwrap();
        let replies = host.replies.lock().unwrap();
        assert_eq!(replies.len(), 2);
        assert!(String::from_utf8_lossy(&replies[1]).contains("print\nok\n"));
    }
}
