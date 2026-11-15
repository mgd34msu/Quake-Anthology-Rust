// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 discovery wire.
//! Port of `src/network/q3/discovery.ts` (`q3DiscoveryWire`,
//! `decodeQ3MasterPacket`, `decodeQ3MasterResponse`,
//! `decodeQ3ServerStatus`, `encodeQ3Status`, `encodeQ3Info`) and
//! `q3InfoValue` from `src/network/q3/admission.ts`.

use crate::q3_connectionless::{decode_connectionless, encode_connectionless_text};
use crate::q3_tokenize::tokenize_command as tokenize_q3;
use quake_core::numeric::native_atoi;

/// Q3 wire protocol version.
pub const Q3_PROTOCOL: i32 = 68;

/// `q3InfoValue`
pub fn q3_info_value(info: &str, key: &str) -> Result<String, String> {
    if info.len() >= 8192 {
        return Err("Info_ValueForKey: oversize infostring".to_string());
    }
    let fields: Vec<&str> = info.split('\\').collect();
    let start = usize::from(info.starts_with('\\'));
    for index in (start..fields.len()).step_by(2) {
        let (field, value) = match (fields.get(index), fields.get(index + 1)) {
            (Some(field), Some(value)) => (*field, *value),
            _ => break,
        };
        if field.to_ascii_lowercase() == key.to_ascii_lowercase() {
            return Ok(value.to_string());
        }
    }
    Ok(String::new())
}

/// `q3DiscoveryWire` bound queries.
pub struct Q3DiscoveryWire {
    pub keywords: Vec<String>,
    pub protocol: i64,
}

/// `q3DiscoveryWire`
pub fn q3_discovery_wire(keywords: Option<&[String]>, protocol: Option<i64>) -> Result<Q3DiscoveryWire, String> {
    let protocol = protocol.unwrap_or(68);
    if !protocol.is_safe_int() || protocol <= 0 || protocol > 0x7fff_ffff {
        return Err("Invalid Q3 master protocol".to_string());
    }
    let keywords = keywords.unwrap_or(&[]).to_vec();
    for keyword in &keywords {
        if keyword.chars().any(|c| c.is_whitespace() || c == '\0') {
            return Err("Q3 master keywords must be source words".to_string());
        }
    }
    Ok(Q3DiscoveryWire { keywords, protocol })
}

trait SafeInt {
    fn is_safe_int(self) -> bool;
}

impl SafeInt for i64 {
    fn is_safe_int(self) -> bool {
        self > i64::MIN / 2 && self < i64::MAX / 2
    }
}

impl Q3DiscoveryWire {
    pub fn query(&self, kind: &str, challenge: &str) -> Result<Vec<u8>, String> {
        encode_connectionless_text(&format!("{} {challenge}", if kind == "info" { "getinfo" } else { "getstatus" }))
    }

    pub fn master_query(&self) -> Result<Vec<u8>, String> {
        let suffix = if self.keywords.is_empty() {
            String::new()
        } else {
            format!(" {}", self.keywords.join(" "))
        };
        encode_connectionless_text(&format!("getservers {}{}", self.protocol, suffix))
    }

    pub fn heartbeat(&self) -> Result<Vec<u8>, String> {
        encode_connectionless_text("heartbeat QuakeArena-1\n")
    }
}

/// IPv4 address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4Address {
    pub host: [u8; 4],
    pub port: i64,
}

/// `decodeQ3MasterPacket`
pub fn decode_q3_master_packet(bytes: &[u8]) -> Result<(Vec<Ipv4Address>, bool), String> {
    let prefix = b"getserversResponse";
    if bytes.len() < prefix.len() + 4 || bytes[0..4] != [255, 255, 255, 255] || bytes[4..4 + prefix.len()] != *prefix {
        return Err("Not a Q3 master response".to_string());
    }
    let mut result = Vec::new();
    let mut cursor = 4 + prefix.len();
    while cursor < bytes.len() && bytes[cursor] != 92 {
        cursor += 1;
    }
    while cursor < bytes.len() && bytes[cursor] == 92 {
        cursor += 1;
        if bytes.get(cursor) == Some(&69) && bytes.get(cursor + 1) == Some(&79) && bytes.get(cursor + 2) == Some(&84) {
            return Ok((result, true));
        }
        if result.len() >= 256 {
            break;
        }
        let fields = |index: usize| bytes.get(cursor + index).copied();
        let (Some(a), Some(b), Some(c), Some(d), Some(high), Some(low)) =
            (fields(0), fields(1), fields(2), fields(3), fields(4), fields(5))
        else {
            break;
        };
        cursor += 6;
        if bytes.get(cursor) != Some(&92) {
            break;
        }
        result.push(Ipv4Address { host: [a, b, c, d], port: ((high as i64) << 8) | low as i64 });
    }
    Ok((result, false))
}

/// `decodeQ3MasterResponse`
pub fn decode_q3_master_response(bytes: &[u8]) -> Result<Vec<Ipv4Address>, String> {
    decode_q3_master_packet(bytes).map(|(addresses, _)| addresses)
}

fn payload_text(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in bytes {
        if *byte == 0 {
            break;
        }
        text.push((*byte as i32 == 37 || *byte > 127).then(|| '.').unwrap_or(*byte as char));
    }
    text
}

/// Server status view.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerStatusView {
    pub challenge: String,
    pub name: String,
    pub map: String,
    pub players: i32,
    pub max_players: i32,
    pub rules: Vec<(String, String)>,
    pub player_details: Vec<(String, i32, i32)>,
    pub wire_protocol: i32,
}

/// `decodeQ3ServerStatus`
pub fn decode_q3_server_status(bytes: &[u8]) -> Result<ServerStatusView, String> {
    let packet = decode_connectionless(bytes, crate::q3_connectionless::Receiver::Client, "<q3-status>")?;
    let command = packet.command.to_ascii_lowercase();
    if command != "inforesponse" && command != "statusresponse" {
        return Err("Not a Q3 server browser response".to_string());
    }
    let text = payload_text(&packet.payload);
    let lines: Vec<&str> = text.split('\n').collect();
    let info = lines.first().copied().unwrap_or("");
    let mut rules = Vec::new();
    let fields: Vec<&str> = info.split('\\').collect();
    for index in (usize::from(info.starts_with('\\'))..fields.len()).step_by(2) {
        let (key, value) = match (fields.get(index), fields.get(index + 1)) {
            (Some(key), Some(value)) => (*key, *value),
            _ => break,
        };
        rules.push((key.to_string(), value.to_string()));
    }
    if command == "inforesponse" {
        let protocol = native_atoi(&q3_info_value(info, "protocol")?);
        if protocol as i32 != Q3_PROTOCOL {
            return Err("Server uses another Q3 wire version".to_string());
        }
    }
    let mut player_details = Vec::new();
    if command == "statusresponse" {
        for line in &lines[1..] {
            if line.is_empty() {
                continue;
            }
            if let Ok(tokens) = tokenize_q3(line) {
                if tokens.argv.len() >= 3 {
                    player_details.push((
                        tokens.argv.get(2).cloned().unwrap_or_default(),
                        native_atoi(tokens.argv.first().map(String::as_str).unwrap_or("")) as i32,
                        native_atoi(tokens.argv.get(1).map(String::as_str).unwrap_or("")) as i32,
                    ));
                }
            }
        }
    }
    let players = if command == "statusresponse" {
        player_details.len() as i32
    } else {
        native_atoi(&q3_info_value(info, "clients")?) as i32
    };
    let hostname = q3_info_value(info, "hostname")?;
    let server_hostname = q3_info_value(info, "sv_hostname")?;
    Ok(ServerStatusView {
        challenge: q3_info_value(info, "challenge")?,
        name: if hostname.is_empty() { server_hostname } else { hostname },
        map: q3_info_value(info, "mapname")?,
        players,
        max_players: native_atoi(&q3_info_value(info, "sv_maxclients")?) as i32,
        rules,
        player_details,
        wire_protocol: Q3_PROTOCOL,
    })
}

/// `encodeQ3Status`
pub fn encode_q3_status(info: &str, players: &[(i32, i32, &str)]) -> Result<Vec<u8>, String> {
    let mut rows = String::new();
    for (score, ping, name) in players {
        let row = format!("{score} {ping} \"{name}\"\n");
        let row: String = row.chars().take(1023).collect();
        if rows.len() + row.len() >= 16384 {
            break;
        }
        rows.push_str(&row);
    }
    encode_connectionless_text(&format!("statusResponse\n{info}\n{rows}"))
}

/// `encodeQ3Info`
pub fn encode_q3_info(info: &str) -> Result<Vec<u8>, String> {
    encode_connectionless_text(&format!("infoResponse\n{info}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_packet_parses_addresses() {
        let mut bytes = vec![255, 255, 255, 255];
        bytes.extend_from_slice(b"getserversResponse");
        bytes.extend_from_slice(&[92, 1, 2, 3, 4, 0, 81, 92, 69, 79, 84]);
        let (addresses, complete) = decode_q3_master_packet(&bytes).unwrap();
        assert!(complete);
        assert_eq!(addresses.len(), 1);
        assert_eq!(addresses[0].host, [1, 2, 3, 4]);
        assert_eq!(addresses[0].port, 81);
        assert!(decode_q3_master_packet(b"nope").is_err());
    }

    #[test]
    fn discovery_wire_formats_queries() {
        let wire = q3_discovery_wire(Some(&["ffa".to_string()]), Some(68)).unwrap();
        assert!(wire.master_query().is_ok());
        assert!(q3_discovery_wire(Some(&["bad word".to_string()]), Some(68)).is_err());
        assert!(q3_discovery_wire(Some(&[]), Some(0)).is_err());
    }

    #[test]
    fn status_round_trips_through_info() {
        let encoded = encode_q3_status("\\hostname\\Test\\mapname\\q3dm1", &[(10, 50, "Alice")]).unwrap();
        let decoded = decode_q3_server_status(&encoded).unwrap();
        assert_eq!(decoded.name, "Test");
        assert_eq!(decoded.map, "q3dm1");
        assert_eq!(decoded.player_details.len(), 1);
    }

    #[test]
    fn info_value_reads_pairs() {
        assert_eq!(q3_info_value("\\protocol\\68\\challenge\\abc", "PROTOCOL").unwrap(), "68");
        assert_eq!(q3_info_value("\\protocol\\68", "missing").unwrap(), "");
    }
}
