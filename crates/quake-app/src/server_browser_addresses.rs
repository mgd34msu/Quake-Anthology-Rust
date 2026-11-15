// SPDX-License-Identifier: GPL-2.0-or-later
//! Direct server browser addresses.
//! Port of `src/app/bootstrap/server-browser-addresses.ts`
//! (`directServerText`, `readDirectServers`, `maximumDirectServers`).

use quake_network::endpoint::{parse_network_address, NetworkAddress, NetworkAddressFields};

/// Maximum direct servers in a saved list.
pub const MAXIMUM_DIRECT_SERVERS: usize = 16;

/// Maximum byte size of a saved direct server list.
pub const DIRECT_SERVERS_MAX_BYTES: usize = 65536;

/// A direct server entry.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectServerAddress {
    pub remote: String,
    pub address: NetworkAddress,
}

/// `directServerText`: 1-255 chars, no whitespace or control chars.
pub fn direct_server_text(value: &str) -> Result<String, String> {
    if value.is_empty()
        || value.len() > 255
        || value.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return Err("Invalid direct server address".to_string());
    }
    Ok(value.to_string())
}

/// `readDirectServers`: validate the saved JSON list.
pub fn read_direct_servers(text: &str) -> Result<Vec<DirectServerAddress>, String> {
    if text.len() > DIRECT_SERVERS_MAX_BYTES {
        return Err("Saved direct server list is too large".to_string());
    }
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "Invalid direct server list".to_string())?;
    let object = value.as_object().ok_or("Invalid direct server list".to_string())?;
    if object.get("version").and_then(|v| v.as_i64()) != Some(1) {
        return Err("Invalid direct server list".to_string());
    }
    let servers = object
        .get("servers")
        .and_then(|v| v.as_array())
        .ok_or("Invalid direct server list".to_string())?;
    if servers.len() > MAXIMUM_DIRECT_SERVERS {
        return Err("Invalid direct server list".to_string());
    }
    let mut out = Vec::new();
    for entry in servers {
        let entry = entry.as_object().ok_or("Invalid direct server entry".to_string())?;
        let remote_value = entry.get("remote").ok_or("Invalid direct server entry".to_string())?;
        let address_value = entry.get("address").ok_or("Invalid direct server entry".to_string())?;
        let remote_text = remote_value.as_str().ok_or("Invalid direct server entry".to_string())?;
        let remote = direct_server_text(remote_text)?;
        let address = parse_address_value(address_value)?;
        match address {
            NetworkAddress::Ipv4 { .. } | NetworkAddress::Ipv6 { .. } => {}
            _ => return Err("Direct server requires an IP address".to_string()),
        }
        out.push(DirectServerAddress { remote, address });
    }
    Ok(out)
}

fn parse_address_value(value: &serde_json::Value) -> Result<NetworkAddress, String> {
    let object = value.as_object().ok_or("Invalid network address record".to_string())?;
    let kind = object
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or("Invalid network address record".to_string())?;
    let port = if kind == "loopback" {
        None
    } else {
        let port = object
            .get("port")
            .and_then(|v| v.as_u64())
            .ok_or("Network address has no port".to_string())?;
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
    parse_network_address(&fields).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_list() {
        let text = r#"{"version":1,"servers":[{"remote":"alpha","address":{"kind":"ipv4","host":[1,2,3,4],"port":27960}}]}"#;
        let servers = read_direct_servers(text).unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].remote, "alpha");
        assert_eq!(servers[0].address, NetworkAddress::Ipv4 { host: [1, 2, 3, 4], port: 27960 });
    }

    #[test]
    fn rejects_bad_version_and_oversize() {
        assert!(read_direct_servers(r#"{"version":2,"servers":[]}"#).is_err());
        let big = " ".repeat(DIRECT_SERVERS_MAX_BYTES + 1);
        assert_eq!(read_direct_servers(&big).unwrap_err(), "Saved direct server list is too large");
        let many = format!(
            "{{\"version\":1,\"servers\":[{}]}}",
            (0..MAXIMUM_DIRECT_SERVERS + 1)
                .map(|_| r#"{"remote":"a","address":{"kind":"ipv4","host":[1,2,3,4],"port":1}}"#)
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(read_direct_servers(&many).unwrap_err(), "Invalid direct server list");
    }

    #[test]
    fn rejects_non_ip_and_bad_remote() {
        let text = r#"{"version":1,"servers":[{"remote":"a","address":{"kind":"loopback","id":"x"}}]}"#;
        assert_eq!(read_direct_servers(text).unwrap_err(), "Direct server requires an IP address");
        let text = r#"{"version":1,"servers":[{"remote":"bad name","address":{"kind":"ipv4","host":[1,2,3,4],"port":1}}]}"#;
        assert_eq!(read_direct_servers(text).unwrap_err(), "Invalid direct server address");
    }

    #[test]
    fn text_bounds() {
        assert!(direct_server_text("a").is_ok());
        assert!(direct_server_text("").is_err());
        assert!(direct_server_text(&"x".repeat(256)).is_err());
        assert!(direct_server_text("a b").is_err());
    }
}
