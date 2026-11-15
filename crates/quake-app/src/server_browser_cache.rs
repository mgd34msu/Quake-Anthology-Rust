// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 browser cache read/write.
//! Port of `src/app/bootstrap/server-browser-cache.ts`
//! (`readQ3BrowserCache`, `writeQ3BrowserCache`).

use quake_network::endpoint::{address_key, parse_network_address, NetworkAddress, NetworkAddressFields};

/// Maximum serialized cache size (8 MiB).
pub const MAXIMUM_BYTES: usize = 8 << 20;

/// Maximum entries.
pub const MAX_ENTRIES: usize = 16384;

/// A cached server status.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserStatus {
    pub name: String,
    pub map: String,
    pub players: i64,
    pub max_players: i64,
    pub rules: Vec<(String, String)>,
    pub player_details: Vec<BrowserPlayer>,
}

/// One player detail row.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPlayer {
    pub name: String,
    pub score: i64,
    pub ping: i64,
}

/// A browser cache entry.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserEntry {
    pub address: NetworkAddress,
    pub sources: Vec<String>,
    pub status: Option<BrowserStatus>,
    pub ping_milliseconds: Option<f64>,
    pub updated_at: f64,
}

/// The cache: entries plus an optional view.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserCache {
    pub entries: Vec<BrowserEntry>,
    pub view: Option<serde_json::Value>,
}

const CACHED_SOURCES: [&str; 3] = ["master", "secondary-master", "favorite"];

fn text(value: &serde_json::Value, maximum: usize) -> Result<String, String> {
    let text = value.as_str().ok_or("Invalid browser cache text".to_string())?;
    if text.len() > maximum || text.contains('\0') {
        return Err("Invalid browser cache text".to_string());
    }
    Ok(text.to_string())
}

fn integer(value: &serde_json::Value, minimum: i64, maximum: i64) -> Result<i64, String> {
    let integer = value.as_i64().ok_or("Invalid browser cache integer".to_string())?;
    if !(minimum..=maximum).contains(&integer) {
        return Err("Invalid browser cache integer".to_string());
    }
    Ok(integer)
}

fn finite(value: &serde_json::Value) -> Result<f64, String> {
    let number = value.as_f64().ok_or("Invalid browser cache time".to_string())?;
    if !number.is_finite() || number < 0.0 {
        return Err("Invalid browser cache time".to_string());
    }
    Ok(number)
}

fn cache_address(value: &serde_json::Value) -> Result<NetworkAddress, String> {
    let object = value.as_object().ok_or("Invalid browser cache object".to_string())?;
    let kind = object
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or("Invalid browser cache object".to_string())?;
    let port = if kind == "loopback" {
        None
    } else {
        let port = object
            .get("port")
            .and_then(|v| v.as_u64())
            .ok_or("Invalid browser cache object".to_string())?;
        Some(port as u32)
    };
    let id = object.get("id").and_then(|v| v.as_str());
    let host_text = object.get("host").and_then(|v| v.as_str());
    let host_bytes: Option<Vec<u8>> = match object.get("host").and_then(|v| v.as_array()) {
        Some(arr) => Some(
            arr.iter()
                .map(|n| {
                    n.as_u64()
                        .filter(|v| *v <= 255)
                        .map(|v| v as u8)
                        .ok_or("Invalid network address fields".to_string())
                })
                .collect::<Result<Vec<u8>, String>>()?,
        ),
        None => None,
    };
    let node: Option<Vec<u8>> = match object.get("node").and_then(|v| v.as_array()) {
        Some(arr) => Some(
            arr.iter()
                .map(|n| {
                    n.as_u64()
                        .filter(|v| *v <= 255)
                        .map(|v| v as u8)
                        .ok_or("Invalid network address fields".to_string())
                })
                .collect::<Result<Vec<u8>, String>>()?,
        ),
        None => None,
    };
    let network = object.get("network").and_then(|v| v.as_u64()).map(|n| n as u32);
    let fields = NetworkAddressFields {
        kind,
        port,
        host_bytes: host_bytes.as_deref(),
        host_text,
        node: node.as_deref(),
        network,
        id,
    };
    let address = parse_network_address(&fields).map_err(|e| e.to_string())?;
    match address {
        NetworkAddress::Ipv4 { port, .. } if port != 0 => Ok(address),
        _ => Err("Browser cache requires an IPv4 endpoint".to_string()),
    }
}

fn cache_status(value: &serde_json::Value) -> Result<Option<BrowserStatus>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let object = value.as_object().ok_or("Invalid browser cache object".to_string())?;
    if object.get("protocol").and_then(|v| v.as_i64()) != Some(68) {
        return Err("Browser cache status requires Q3 protocol 68".to_string());
    }
    let rules_value = object.get("rules").ok_or("Invalid browser cache object".to_string())?;
    let rules_array = rules_value.as_array().ok_or("Invalid browser cache array".to_string())?;
    if rules_array.len() > 1024 {
        return Err("Too many browser cache rules".to_string());
    }
    let mut rules: Vec<(String, String)> = Vec::new();
    for pair in rules_array {
        let fields = pair.as_array().ok_or("Invalid browser cache rule".to_string())?;
        if fields.len() != 2 {
            return Err("Invalid browser cache rule".to_string());
        }
        rules.push((text(&fields[0], 1024)?, text(&fields[1], 8192)?));
    }
    let players_value = object.get("playerDetails").ok_or("Invalid browser cache object".to_string())?;
    let players_array = players_value.as_array().ok_or("Invalid browser cache array".to_string())?;
    if players_array.len() > 1024 {
        return Err("Too many browser cache players".to_string());
    }
    let mut player_details = Vec::new();
    for player in players_array {
        let player = player.as_object().ok_or("Invalid browser cache object".to_string())?;
        player_details.push(BrowserPlayer {
            name: text(player.get("name").ok_or("Invalid browser cache object".to_string())?, 1024)?,
            score: integer(player.get("score").ok_or("Invalid browser cache object".to_string())?, -0x8000_0000, 0x7fff_ffff)?,
            ping: integer(player.get("ping").ok_or("Invalid browser cache object".to_string())?, -0x8000_0000, 0x7fff_ffff)?,
        });
    }
    Ok(Some(BrowserStatus {
        name: text(object.get("name").ok_or("Invalid browser cache object".to_string())?, 1024)?,
        map: text(object.get("map").ok_or("Invalid browser cache object".to_string())?, 1024)?,
        players: integer(object.get("players").ok_or("Invalid browser cache object".to_string())?, 0, 1024)?,
        max_players: integer(object.get("maxPlayers").ok_or("Invalid browser cache object".to_string())?, 0, 1024)?,
        rules,
        player_details,
    }))
}

/// `readQ3BrowserCache`.
pub fn read_q3_browser_cache(serialized: &str) -> Result<BrowserCache, String> {
    if serialized.len() > MAXIMUM_BYTES {
        return Err("Browser cache is too large".to_string());
    }
    let parsed: serde_json::Value =
        serde_json::from_str(serialized).map_err(|_| "Invalid browser cache object".to_string())?;
    let root = parsed.as_object().ok_or("Invalid browser cache object".to_string())?;
    if root.get("version").and_then(|v| v.as_i64()) != Some(1) || root.get("protocol").and_then(|v| v.as_str()) != Some("q3") {
        return Err("Unsupported browser cache version or protocol".to_string());
    }
    let values = root.get("entries").and_then(|v| v.as_array()).ok_or("Invalid browser cache array".to_string())?;
    if values.len() > MAX_ENTRIES {
        return Err("Too many browser cache entries".to_string());
    }
    let mut seen: Vec<String> = Vec::new();
    let mut entries = Vec::new();
    for value in values {
        let entry = value.as_object().ok_or("Invalid browser cache object".to_string())?;
        let endpoint = entry
            .get("address")
            .map(cache_address)
            .ok_or("Invalid browser cache object".to_string())??;
        let key = address_key(&endpoint, true);
        if seen.contains(&key) {
            return Err("Duplicate browser cache endpoint".to_string());
        }
        seen.push(key);
        let sources_array = entry
            .get("sources")
            .and_then(|v| v.as_array())
            .ok_or("Invalid browser cache array".to_string())?;
        let mut sources = Vec::new();
        for source in sources_array {
            let source = source.as_str().ok_or("Invalid cached browser source".to_string())?;
            if !CACHED_SOURCES.contains(&source) {
                return Err("Invalid cached browser source".to_string());
            }
            sources.push(source.to_string());
        }
        if sources.is_empty() || {
            let mut unique = sources.clone();
            unique.sort();
            unique.dedup();
            unique.len() != sources.len()
        } {
            return Err("Invalid cached browser memberships".to_string());
        }
        let status = cache_status(entry.get("status").ok_or("Invalid browser cache object".to_string())?)?;
        let ping_value = entry.get("pingMilliseconds").ok_or("Invalid browser cache object".to_string())?;
        let ping_milliseconds = if ping_value.is_null() {
            None
        } else {
            Some(finite(ping_value)?)
        };
        entries.push(BrowserEntry {
            address: endpoint,
            sources,
            status,
            ping_milliseconds,
            updated_at: finite(entry.get("updatedAt").ok_or("Invalid browser cache object".to_string())?)?,
        });
    }
    Ok(BrowserCache {
        entries,
        view: root.get("view").cloned().filter(|v| !v.is_null()),
    })
}

/// `writeQ3BrowserCache`: serialize entries the loader would accept.
pub fn write_q3_browser_cache(entries: &[BrowserEntry], view: Option<&serde_json::Value>) -> Result<String, String> {
    let mut output_entries: Vec<serde_json::Value> = Vec::new();
    for entry in entries {
        let sources: Vec<&str> = entry
            .sources
            .iter()
            .filter(|source| CACHED_SOURCES.contains(&source.as_str()))
            .map(|s| s.as_str())
            .collect();
        if sources.is_empty() {
            continue;
        }
        let status = match &entry.status {
            None => serde_json::Value::Null,
            Some(status) => {
                let rules: Vec<serde_json::Value> = status
                    .rules
                    .iter()
                    .map(|(key, value)| serde_json::json!([key, value]))
                    .collect();
                let players: Vec<serde_json::Value> = status
                    .player_details
                    .iter()
                    .map(|player| {
                        serde_json::json!({
                            "name": player.name,
                            "score": player.score,
                            "ping": player.ping,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "name": status.name,
                    "map": status.map,
                    "players": status.players,
                    "maxPlayers": status.max_players,
                    "protocol": 68,
                    "rules": rules,
                    "playerDetails": players,
                })
            }
        };
        // A status the loader would refuse is dropped.
        let storable = match &status {
            serde_json::Value::Null => serde_json::Value::Null,
            other => match cache_status(other) {
                Ok(_) => other.clone(),
                Err(_) => serde_json::Value::Null,
            },
        };
        let address = match &entry.address {
            NetworkAddress::Ipv4 { host, port } => serde_json::json!({
                "kind": "ipv4",
                "host": host,
                "port": port,
            }),
            _ => continue,
        };
        output_entries.push(serde_json::json!({
            "address": address,
            "sources": sources,
            "status": storable,
            "pingMilliseconds": entry.ping_milliseconds,
            "updatedAt": entry.updated_at,
        }));
    }
    let serialized = serde_json::json!({
        "version": 1,
        "protocol": "q3",
        "entries": output_entries,
        "view": view.cloned().unwrap_or(serde_json::Value::Null),
    })
    .to_string();
    read_q3_browser_cache(&serialized)?;
    Ok(serialized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> BrowserEntry {
        BrowserEntry {
            address: NetworkAddress::Ipv4 { host: [1, 2, 3, 4], port: 27960 },
            sources: vec!["master".to_string()],
            status: Some(BrowserStatus {
                name: "Server".to_string(),
                map: "q3dm1".to_string(),
                players: 2,
                max_players: 8,
                rules: vec![("sv_maxclients".to_string(), "8".to_string())],
                player_details: vec![BrowserPlayer {
                    name: "x".to_string(),
                    score: 10,
                    ping: 30,
                }],
            }),
            ping_milliseconds: Some(12.0),
            updated_at: 100.0,
        }
    }

    #[test]
    fn round_trips() {
        let serialized = write_q3_browser_cache(&[entry()], None).unwrap();
        let cache = read_q3_browser_cache(&serialized).unwrap();
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.entries[0].status.as_ref().unwrap().name, "Server");
        assert_eq!(cache.entries[0].ping_milliseconds, Some(12.0));
    }

    #[test]
    fn rejects_duplicate_endpoints() {
        let serialized = write_q3_browser_cache(&[entry()], None).unwrap();
        let mut parsed: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        parsed["entries"] = serde_json::json!([parsed["entries"][0].clone(), parsed["entries"][0]]);
        assert_eq!(
            read_q3_browser_cache(&parsed.to_string()).unwrap_err(),
            "Duplicate browser cache endpoint"
        );
    }

    #[test]
    fn rejects_bad_version_and_oversize() {
        assert_eq!(
            read_q3_browser_cache(r#"{"version":2,"protocol":"q1","entries":[],"view":null}"#).unwrap_err(),
            "Unsupported browser cache version or protocol"
        );
        let big = " ".repeat(MAXIMUM_BYTES + 1);
        assert_eq!(read_q3_browser_cache(&big).unwrap_err(), "Browser cache is too large");
    }

    #[test]
    fn drops_unstorable_status_on_write() {
        let mut bad = entry();
        bad.status.as_mut().unwrap().players = 5000;
        let serialized = write_q3_browser_cache(&[bad], None).unwrap();
        let cache = read_q3_browser_cache(&serialized).unwrap();
        assert!(cache.entries[0].status.is_none());
    }

    #[test]
    fn drops_entries_without_cached_sources() {
        let mut bad = entry();
        bad.sources = vec!["lan".to_string()];
        let serialized = write_q3_browser_cache(&[bad], None).unwrap();
        let cache = read_q3_browser_cache(&serialized).unwrap();
        assert!(cache.entries.is_empty());
    }
}
