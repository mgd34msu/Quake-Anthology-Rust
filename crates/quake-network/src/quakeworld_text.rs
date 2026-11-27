// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld out-of-band text.
//! Pure core of the text helpers in `src/network/q1/handshake.ts`:
//! OOB framing, backslash info strings, and challenge issue/
//! validation. The connectionless dispatch stays host-side.

use std::collections::{BTreeMap, HashMap};

/// `quakeWorldOutOfBand`.
pub fn quakeworld_out_of_band(text: &str, nul: bool) -> Vec<u8> {
    let mut bytes = vec![255, 255, 255, 255];
    for byte in text.bytes() {
        bytes.push(byte);
    }
    if nul {
        bytes.push(0);
    }
    bytes
}

/// `readQuakeWorldOutOfBand`.
pub fn read_quakeworld_out_of_band(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 4 || bytes[..4] != [255, 255, 255, 255] {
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

/// `quakeWorldHeartbeat`.
pub fn quakeworld_heartbeat(sequence: i64, active_clients: i64) -> Vec<u8> {
    quakeworld_out_of_band(&format!("a\n{sequence}\n{active_clients}\n"), false)
}

/// `quakeWorldShutdown`.
pub fn quakeworld_shutdown() -> Vec<u8> {
    quakeworld_out_of_band("C\n", false)
}

/// `quakeWorldCommandArguments`: loop `parseQ1Token` (quakeworld dialect).
pub fn quakeworld_command_arguments(text: &str) -> Vec<String> {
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

/// `quakeWorldInfo`: backslash key/value pairs.
pub fn quakeworld_info(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let parts: Vec<&str> = text.split('\\').collect();
    let offset = if parts.first() == Some(&"") { 1 } else { 0 };
    let mut i = offset;
    while i + 1 < parts.len() {
        out.insert(parts[i].to_string(), parts[i + 1].to_string());
        i += 2;
    }
    out
}

/// `infoString`.
pub fn info_string(values: &BTreeMap<String, String>) -> String {
    let mut text = String::new();
    for (key, value) in values {
        text.push('\\');
        text.push_str(key);
        text.push('\\');
        text.push_str(value);
    }
    text
}

/// `QuakeWorldChallenges`: challenge issue/validation with a
/// 30-second reuse window and oldest-first eviction.
pub struct QuakeWorldChallenges {
    random: Box<dyn Fn() -> i64>,
    capacity: usize,
    records: HashMap<String, (i64, i64)>,
}

impl QuakeWorldChallenges {
    pub fn new(random: Box<dyn Fn() -> i64>, capacity: usize) -> Self {
        Self {
            random,
            capacity,
            records: HashMap::new(),
        }
    }

    /// `issue`.
    pub fn issue(&mut self, address: &str, now_milliseconds: f64) -> i64 {
        let now_seconds = (now_milliseconds / 1000.0).trunc() as i64;
        if let Some((challenge, issued)) = self.records.get(address) {
            if now_seconds - *issued <= 30 {
                return *challenge;
            }
            self.records.remove(address);
        }
        if self.records.len() >= self.capacity {
            let oldest = self
                .records
                .iter()
                .min_by_key(|(_, (_, issued))| *issued)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.records.remove(&oldest);
            }
        }
        let challenge = (self.random)() & 0x7fff_ffff;
        let challenge = if challenge == 0 { 1 } else { challenge };
        self.records
            .insert(address.to_string(), (challenge, now_seconds));
        challenge
    }

    /// `validate`.
    pub fn validate(&self, address: &str, challenge: i64, now_milliseconds: Option<f64>) -> bool {
        let Some((issued_challenge, issued)) = self.records.get(address) else {
            return false;
        };
        if *issued_challenge != challenge {
            return false;
        }
        match now_milliseconds {
            None => true,
            Some(now) => (now / 1000.0).trunc() as i64 - *issued <= 30,
        }
    }
}
