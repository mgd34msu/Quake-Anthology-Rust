// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 connectionless status.
//! Pure core of `src/network/q2/connectionless.ts`:
//! `q2StatusText`, `readQ2Status`, and `readQ2MasterReply`.
//! Handshake, rcon, and OOB framing stay host-side.

use std::collections::{BTreeMap, HashSet};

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

fn parse_player_line(line: &str) -> Option<Q2StatusPlayer> {
    let (score, rest) = line.split_once(' ')?;
    let (ping, name) = rest.split_once(' ')?;
    let name = name.strip_prefix('"')?.strip_suffix('"')?;
    Some(Q2StatusPlayer {
        score: score.parse::<i64>().ok()?,
        ping: ping.parse::<i64>().ok()?,
        name: name.to_string(),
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
    if prefix.len() != 8
        || prefix != b"servers "
        && prefix != b"servers\n"
    {
        return Ok(None);
    }
    start += 8;
    if (bytes.len() - start) % 6 != 0 {
        return Err("Partial Q2 master address".to_string());
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut offset = start;
    while offset < bytes.len() {
        let port = u16::from_be_bytes([bytes[offset + 4], bytes[offset + 5]]);
        if port != 0 {
            let address = ([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]], port);
            if seen.insert(address) {
                found.push(address);
            }
        }
        offset += 6;
    }
    Ok(Some(found))
}

#[cfg(test)]
mod q2_connectionless_tests {
    use super::*;

    #[test]
    fn status_text() {
        let status = Q2Status {
            server_info: "\\hostname\\Test\\mapname\\q2dm1".to_string(),
            players: vec![Q2StatusPlayer {
                score: -5,
                ping: 12,
                name: "Al".to_string(),
            }],
        };
        let text = q2_status_text(&status, 1384).unwrap();
        assert_eq!(text, "\\hostname\\Test\\mapname\\q2dm1\n-5 12 \"Al\"\n");
        let tight = Q2Status {
            server_info: "x".repeat(1400),
            players: vec![],
        };
        assert!(q2_status_text(&tight, 1384).is_err());
        // Player lines stop at the capacity.
        let many = Q2Status {
            server_info: "info".to_string(),
            players: (0..5000)
                .map(|i| Q2StatusPlayer {
                    score: i,
                    ping: i,
                    name: "p".to_string(),
                })
                .collect(),
        };
        let text = q2_status_text(&many, 1384).unwrap();
        assert!(text.len() < 1384);
    }

    #[test]
    fn status_parse() {
        let parsed = read_q2_status("\\hostname\\Test\\mapname\\q2dm1\\maxclients\\16\n1 20 \"Bob\"\n-3 40 \"\"\nbad").unwrap();
        assert_eq!(parsed.name, "Test");
        assert_eq!(parsed.map, "q2dm1");
        assert_eq!(parsed.max_players, 16);
        assert_eq!(parsed.players, 2);
        assert_eq!(parsed.player_details[0].name, "Bob");
        assert!(read_q2_status("plain text").is_none());
        assert!(read_q2_status("").is_none());
    }

    #[test]
    fn master_reply() {
        let mut bytes = vec![255, 255, 255, 255];
        bytes.extend_from_slice(b"servers ");
        bytes.extend_from_slice(&[1, 2, 3, 4, 0, 40]);
        bytes.extend_from_slice(&[1, 2, 3, 4, 0, 40]); // duplicate
        bytes.extend_from_slice(&[9, 9, 9, 9, 0, 0]); // zero port skipped
        let found = read_q2_master_reply(&bytes).unwrap().unwrap();
        assert_eq!(found, vec![([1, 2, 3, 4], 40)]);
        assert_eq!(read_q2_master_reply(b"nope").unwrap(), None);
        let mut partial = vec![255, 255, 255, 255];
        partial.extend_from_slice(b"servers ");
        partial.extend_from_slice(&[1, 2, 3]);
        assert!(read_q2_master_reply(&partial).is_err());
    }
}
