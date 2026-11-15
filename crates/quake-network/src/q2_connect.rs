// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 connect/challenge codec.
//! Pure core of `src/network/q2/handshake.ts`:
//! `writeQ2Connect`, `readQ2Connect`, `readQ2Challenge`, and
//! `q2KexClientUserinfo`. The handshake state machine stays
//! host-side. OOB framing and `q2_protocol` live in `q2_q3.rs`.

use crate::common_kernels::is_private_host;
use crate::endpoint::{is_private_network_address, NetworkAddress};
use crate::q2_q3::{q2_out_of_band, Q2ConnectionlessMessage};

/// One connect request.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ConnectRequest {
    pub protocol: ConnectProtocol,
    pub qport: i64,
    pub challenge: i64,
    pub userinfo: String,
    pub payload_bytes: i64,
    pub channel_new: bool,
    pub compression: bool,
    pub social_ids: Vec<String>,
}

/// Connect dialect marker (subset of `Q2ProtocolIdentity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectProtocol {
    Classic,
    R1Q2(u32),
    Q2Pro(u32),
    Rerelease,
    PrivateClassic,
    Kex,
}

fn decimal(value: Option<&str>, fallback: Option<i64>) -> Result<i64, String> {
    let Some(value) = value else {
        return match fallback {
            Some(fallback) => Ok(fallback),
            None => Err("Invalid Q2 connection integer".to_string()),
        };
    };
    if value.is_empty()
        || !value
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))
    {
        return Err("Invalid Q2 connection integer".to_string());
    }
    value
        .parse::<i64>()
        .map_err(|_| "Q2 connection integer outside range".to_string())
}

fn bad_userinfo(text: &str) -> bool {
    text.chars().any(|c| c == '"' || c == '\r' || c == '\n' || c == '\0')
}

/// `readQ2DownloadServer` (`handshake.ts`): validate the first
/// `dlserver=` argument — http(s) URLs under 512 chars with no user
/// info, query, or fragment, private hosts gated on a private server
/// address, trailing slash ensured. Returns None where TS returns null.
pub fn read_q2_download_server(args: &[&str], server: Option<&NetworkAddress>) -> Option<String> {
    let value = args.iter().find(|arg| arg.starts_with("dlserver=")).map(|arg| &arg[9..])?;
    if value.len() >= 512 {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    if !lower.starts_with("https://") && !lower.starts_with("http://") {
        return None;
    }
    let scheme_len = if lower.starts_with("https://") { 8 } else { 7 };
    let rest = &value[scheme_len..];
    let (authority, path) = match rest.find(|c| c == '/' || c == '?' || c == '#') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if path.contains(['?', '#']) {
        return None;
    }
    let (hostport, userinfo) = match authority.rfind('@') {
        Some(idx) => (&authority[idx + 1..], &authority[..idx]),
        None => (authority, ""),
    };
    if !userinfo.is_empty() {
        return None;
    }
    let hostname = if let Some(inner) = hostport.strip_prefix('[') {
        inner.split(']').next().unwrap_or(inner)
    } else {
        hostport.split(':').next().unwrap_or(hostport)
    };
    if hostname.is_empty() {
        return None;
    }
    if let Some(server) = server {
        if is_private_host(hostname) && !is_private_network_address(server) {
            return None;
        }
    }
    let pathname = if path.is_empty() { "/" } else { path };
    let pathname = if pathname.ends_with('/') { pathname.to_string() } else { format!("{pathname}/") };
    let scheme = &lower[..scheme_len];
    Some(format!("{scheme}{hostport}{pathname}"))
}

/// `q2KexClientUserinfo`: append `key_0` twins for seat-0 keys.
pub fn q2_kex_client_userinfo(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let parts: Vec<&str> = text.split('\\').collect();
    let mut keys = std::collections::HashSet::new();
    for index in (1..parts.len()).step_by(2) {
        if let Some(key) = parts.get(index) {
            keys.insert(*key);
        }
    }
    let mut result = text.to_string();
    for index in (1..parts.len()).step_by(2) {
        let (Some(key), Some(value)) = (parts.get(index), parts.get(index + 1)) else {
            return Err("Invalid KEX client userinfo".to_string());
        };
        let twin = format!("{key}_0");
        if !key.ends_with(|c: char| c.is_ascii_digit()) && !keys.contains(&twin.as_str()) {
            result.push('\\');
            result.push_str(&twin);
            result.push('\\');
            result.push_str(value);
        }
    }
    Ok(result)
}

/// `writeQ2Connect`.
pub fn write_q2_connect(request: &Q2ConnectRequest) -> Result<Vec<u8>, String> {
    if bad_userinfo(&request.userinfo) {
        return Err("Invalid Q2 connect userinfo".to_string());
    }
    if request.protocol == ConnectProtocol::Kex {
        let identities = if request.social_ids.is_empty() {
            vec![String::new()]
        } else {
            request.social_ids.clone()
        };
        if identities.len() > 8
            || identities.iter().any(|value| value.chars().any(|c| c == '"' || c == '\\' || c == '\r' || c == '\n' || c == '\0'))
        {
            return Err("Invalid KEX social identity".to_string());
        }
        let userinfo = q2_kex_client_userinfo(&request.userinfo)?;
        let chunks = chunk_userinfo(&userinfo, 510);
        let text = format!(
            "connect 2023 {} {} {}\n",
            identities.len(),
            identities
                .iter()
                .map(|value| format!("\"{value}\""))
                .collect::<Vec<_>>()
                .join(" "),
            chunks
                .iter()
                .map(|value| format!("\"{value}\""))
                .collect::<Vec<_>>()
                .join(" "),
        );
        return Ok(q2_out_of_band(&text));
    }
    let (version, tail) = match request.protocol {
        ConnectProtocol::Classic => (34, String::new()),
        ConnectProtocol::R1Q2(revision) => (35, format!(" {} {revision}", request.payload_bytes)),
        ConnectProtocol::Q2Pro(revision) => (
            36,
            format!(
                " {} {} {} {revision}",
                request.payload_bytes,
                request.channel_new as u8,
                request.compression as u8,
            ),
        ),
        ConnectProtocol::Rerelease | ConnectProtocol::PrivateClassic => (
            if request.protocol == ConnectProtocol::Rerelease {
                1038
            } else {
                4038
            },
            format!(" {} {}", request.payload_bytes, request.compression as u8),
        ),
        ConnectProtocol::Kex => unreachable!(),
    };
    let qport = if request.protocol == ConnectProtocol::Classic {
        request.qport & 0xffff
    } else {
        request.qport & 0xff
    };
    Ok(q2_out_of_band(&format!(
        "connect {version} {qport} {} \"{}\"{tail}\n",
        request.challenge, request.userinfo
    )))
}

fn chunk_userinfo(userinfo: &str, limit: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut chunk = String::new();
    for character in userinfo.chars() {
        if chunk.len() + character.len_utf8() > limit && !chunk.is_empty() {
            chunks.push(chunk);
            chunk = String::new();
        }
        chunk.push(character);
    }
    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

/// `readQ2Connect`.
pub fn read_q2_connect(message: &Q2ConnectionlessMessage) -> Result<Q2ConnectRequest, String> {
    if message.command != "connect" {
        return Err("Not a Q2 connection request".to_string());
    }
    let args = &message.arguments;
    if args.first().map(String::as_str) == Some("2023") {
        let count = decimal(args.get(1).map(String::as_str), None)?;
        if count < 1 || count > 8 || args.len() < 3 + count as usize {
            return Err("Invalid KEX connection players".to_string());
        }
        let social_ids: Vec<String> = args[2..2 + count as usize].to_vec();
        let userinfo: String = args[2 + count as usize..].concat();
        if userinfo.len() > 8192 || bad_userinfo(&userinfo) {
            return Err("Invalid KEX userinfo".to_string());
        }
        return Ok(Q2ConnectRequest {
            protocol: ConnectProtocol::Kex,
            qport: 0,
            challenge: 0,
            userinfo,
            payload_bytes: 65527,
            channel_new: false,
            compression: false,
            social_ids,
        });
    }
    let get = |index: usize| args.get(index).map(String::as_str);
    let version = decimal(get(0), None)?;
    let qport = decimal(get(1), None)?;
    let challenge = decimal(get(2), None)?;
    let userinfo = get(3).ok_or_else(|| "Missing or invalid Q2 userinfo".to_string())?;
    if bad_userinfo(userinfo) {
        return Err("Missing or invalid Q2 userinfo".to_string());
    }
    let payload_bytes = if version == 34 {
        1390
    } else {
        decimal(get(4), Some(1390))?.clamp(512, 4086)
    };
    let minor = if version == 35 {
        decimal(get(5), Some(1903))?
    } else if version == 36 {
        decimal(get(7), Some(1015))?
    } else {
        0
    };
    let protocol = match version {
        34 => ConnectProtocol::Classic,
        35 => ConnectProtocol::R1Q2(minor as u32),
        36 => ConnectProtocol::Q2Pro(minor as u32),
        1038 => ConnectProtocol::Rerelease,
        4038 => ConnectProtocol::PrivateClassic,
        2023 => ConnectProtocol::Kex,
        _ => return Err("KEX native connect is unbound".to_string()),
    };
    let (channel_new, compression) = if version == 36 {
        (decimal(get(5), Some(1))? == 1, decimal(get(6), Some(0))? != 0)
    } else if version == 1038 || version == 4038 {
        (true, decimal(get(5), Some(0))? != 0)
    } else if version == 35 {
        (false, true)
    } else {
        (false, false)
    };
    Ok(Q2ConnectRequest {
        protocol,
        qport: if version == 34 { qport & 0xffff } else { qport & 0xff },
        challenge,
        userinfo: userinfo.to_string(),
        payload_bytes,
        channel_new,
        compression,
        social_ids: Vec::new(),
    })
}

/// `readQ2Challenge`.
pub fn read_q2_challenge(message: &Q2ConnectionlessMessage) -> Result<(i64, Vec<i64>), String> {
    if message.command != "challenge" {
        return Err("Not a Q2 challenge".to_string());
    }
    let challenge = decimal(message.arguments.first().map(String::as_str), None)?;
    let offer = message.arguments.iter().find(|value| value.starts_with("p="));
    match offer {
        None => Ok((challenge, vec![34])),
        Some(offer) => {
            let mut versions = Vec::new();
            for value in offer[2..].split(',') {
                versions.push(decimal(Some(value), None)?);
            }
            Ok((challenge, versions))
        }
    }
}

#[cfg(test)]
mod q2_connect_tests {
    use super::*;

    fn message(command: &str, args: &[&str]) -> Q2ConnectionlessMessage {
        Q2ConnectionlessMessage {
            command: command.to_string(),
            arguments: args.iter().map(|s| s.to_string()).collect(),
            text: String::new(),
            body: String::new(),
        }
    }

    #[test]
    fn classics() {
        let request = Q2ConnectRequest {
            protocol: ConnectProtocol::Classic,
            qport: 65535 + 5,
            challenge: 77,
            userinfo: "\\name\\Al".to_string(),
            payload_bytes: 1390,
            channel_new: false,
            compression: false,
            social_ids: Vec::new(),
        };
        let bytes = write_q2_connect(&request).unwrap();
        assert_eq!(&bytes[..4], &[255, 255, 255, 255]);
        let text = String::from_utf8_lossy(&bytes[4..]);
        assert!(text.starts_with("connect 34 4 77 \"\\name\\Al\""));
        let parsed = read_q2_connect(&message("connect", &["34", "4", "77", "\\name\\Al"])).unwrap();
        assert_eq!(parsed.challenge, 77);
        assert_eq!(parsed.payload_bytes, 1390);
        assert!(read_q2_connect(&message("ping", &[])).is_err());
        let mut bad = request.clone();
        bad.userinfo = "has \"quote\"".to_string();
        assert!(write_q2_connect(&bad).is_err());
    }

    #[test]
    fn kex_connect_roundtrip() {
        let request = Q2ConnectRequest {
            protocol: ConnectProtocol::Kex,
            qport: 0,
            challenge: 0,
            userinfo: "\\name\\Bo".to_string(),
            payload_bytes: 65527,
            channel_new: false,
            compression: false,
            social_ids: vec!["alice".to_string()],
        };
        let bytes = write_q2_connect(&request).unwrap();
        let text = String::from_utf8_lossy(&bytes[4..]);
        assert!(text.starts_with("connect 2023 1 \"alice\" \"\\name\\Bo\\name_0\\Bo\""));
        let parsed = read_q2_connect(&message("connect", &["2023", "1", "alice", "\\name\\Bo"]))  .unwrap();
        assert_eq!(parsed.social_ids, vec!["alice"]);
        assert_eq!(parsed.userinfo, "\\name\\Bo");
    }

    #[test]
    fn challenges() {
        let (number, versions) = read_q2_challenge(&message("challenge", &["123"])).unwrap();
        assert_eq!((number, versions), (123, vec![34]));
        let (number, versions) = read_q2_challenge(&message("challenge", &["7", "p=34,36"])).unwrap();
        assert_eq!((number, versions), (7, vec![34, 36]));
        assert!(read_q2_challenge(&message("connect", &[])).is_err());
    }

    #[test]
    fn kex_userinfo() {
        let out = q2_kex_client_userinfo("\\name\\Al\\hand\\3").unwrap();
        assert_eq!(out, "\\name\\Al\\hand\\3\\name_0\\Al\\hand_0\\3");
        assert_eq!(q2_kex_client_userinfo("").unwrap(), "");
        assert_eq!(q2_kex_client_userinfo("\\name_0\\Al").unwrap(), "\\name_0\\Al");
    }

    #[test]
    fn download_servers() {
        let args = ["dlserver=https://cdn.example.com/files"];
        assert_eq!(
            read_q2_download_server(&args, None).as_deref(),
            Some("https://cdn.example.com/files/")
        );
        assert_eq!(
            read_q2_download_server(&["dlserver=http://example.com"], None).as_deref(),
            Some("http://example.com/")
        );
        assert_eq!(read_q2_download_server(&["dlserver=https://user@example.com/"], None), None);
        assert_eq!(read_q2_download_server(&["dlserver=https://example.com/p?q=1"], None), None);
        assert_eq!(read_q2_download_server(&["dlserver=https://example.com/p#f"], None), None);
        assert_eq!(read_q2_download_server(&["dlserver=ftp://example.com/"], None), None);
        let public = NetworkAddress::Ipv4 { host: [8, 8, 8, 8], port: 27910 };
        assert_eq!(read_q2_download_server(&["dlserver=http://127.0.0.1/files/"], Some(&public)), None);
        let loopback = NetworkAddress::Loopback { id: "local".to_string() };
        assert_eq!(
            read_q2_download_server(&["dlserver=http://127.0.0.1/files/"], Some(&loopback)).as_deref(),
            Some("http://127.0.0.1/files/")
        );
    }
}
