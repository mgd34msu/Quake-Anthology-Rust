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
        bytes.push(byte & 0xff);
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
        let challenge = ((self.random)() & 0x7fff_ffff) | 0;
        let challenge = if challenge == 0 { 1 } else { challenge };
        self.records.insert(address.to_string(), (challenge, now_seconds));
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

#[cfg(test)]
mod quakeworld_text_tests {
    use super::*;

    #[test]
    fn oob() {
        let bytes = quakeworld_out_of_band("ping", false);
        assert_eq!(&bytes[..4], &[255, 255, 255, 255]);
        assert_eq!(read_quakeworld_out_of_band(&bytes).unwrap(), "ping");
        let bytes = quakeworld_out_of_band("abc", true);
        assert_eq!(bytes.last(), Some(&0));
        assert_eq!(read_quakeworld_out_of_band(&bytes).unwrap(), "abc");
        assert!(read_quakeworld_out_of_band(&[1, 2, 3]).is_err());
    }

    #[test]
    fn info() {
        let info = quakeworld_info("\\hostname\\Test\\mapname\\q1dm1");
        assert_eq!(info.get("hostname").map(String::as_str), Some("Test"));
        assert_eq!(info.get("mapname").map(String::as_str), Some("q1dm1"));
        assert_eq!(info_string(&info), "\\hostname\\Test\\mapname\\q1dm1");
        // Odd trailing key dropped.
        let info = quakeworld_info("\\a\\1\\dangling");
        assert!(!info.contains_key("dangling"));
    }

    #[test]
    fn challenges() {
        let mut challenges = QuakeWorldChallenges::new(Box::new(|| 12345), 2);
        let first = challenges.issue("1.1.1.1", 1000.0);
        assert_eq!(first, 12345);
        // Within 30s the same challenge is reused.
        assert_eq!(challenges.issue("1.1.1.1", 20_000.0), first);
        assert!(challenges.validate("1.1.1.1", first, Some(30_000.0)));
        assert!(challenges.validate("1.1.1.1", first, None));
        assert!(!challenges.validate("1.1.1.1", 999, None));
        assert!(!challenges.validate("1.1.1.1", first, Some(40_000.0)));
        // After expiry a new issue replaces the record.
        challenges.issue("2.2.2.2", 40_000.0);
        challenges.issue("3.3.3.3", 41_000.0);
        assert_eq!(challenges.records.len(), 2);
    }

    #[test]
    fn heartbeat_shutdown_args() {
        let bytes = quakeworld_heartbeat(7, 3);
        assert_eq!(read_quakeworld_out_of_band(&bytes).unwrap(), "a\n7\n3\n");
        assert_eq!(
            read_quakeworld_out_of_band(&quakeworld_shutdown()).unwrap(),
            "C\n"
        );
        assert_eq!(quakeworld_command_arguments("set foo bar"), ["set", "foo", "bar"]);
        assert_eq!(quakeworld_command_arguments(""), Vec::<String>::new());
    }
}
