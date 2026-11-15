// NEEDS-LIB-REGISTRATION: pub mod app_startup_masterlist; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Server master list live layer.
//! Port of `src/app/bootstrap/server-master-list.ts`
//! (`fetchServerMasterList`, q2 `ParseMasterPlain` with bounded
//! ownership): HTTP(S) validation, 1 MiB body bound, 4096 server cap,
//! dedup, and skip-counting of invalid lines through the existing
//! `direct_server_text` kernel in `server_browser_addresses`.
//! The fetch itself stays host-bound; parsing/validation is live.

use crate::server_browser_addresses::direct_server_text;

/// Maximum master-list body bytes.
pub const MASTER_LIST_MAX_BYTES: usize = 1024 * 1024;

/// Maximum servers in one master list.
pub const MASTER_LIST_MAX_SERVERS: usize = 4096;

/// Master lists require HTTP or HTTPS.
pub fn validate_master_list_url(url: &str) -> Result<String, String> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(url.to_string())
    } else {
        Err("Master lists require HTTP or HTTPS".to_string())
    }
}

/// HTTP status failure message.
pub fn master_list_http_error(status: u16) -> String {
    format!("Master list returned HTTP {status}")
}

/// Oversize body message.
pub fn master_list_too_large() -> String {
    "Master list exceeds 1 MiB".to_string()
}

/// Parse a master-list body: trim, drop empties/comments, dedup.
pub fn parse_master_list_body(text: &str) -> Result<Vec<String>, String> {
    if text.len() > MASTER_LIST_MAX_BYTES {
        return Err(master_list_too_large());
    }
    let mut seen = std::collections::HashSet::new();
    let mut servers = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            servers.push(trimmed.to_string());
        }
    }
    if servers.len() > MASTER_LIST_MAX_SERVERS {
        return Err("Master list exceeds 4096 servers".to_string());
    }
    Ok(servers)
}

/// Validate parsed entries, counting skipped invalid lines.
pub fn validate_master_list_entries(servers: &[String]) -> (Vec<String>, usize) {
    let mut valid = Vec::new();
    let mut skipped = 0usize;
    for server in servers {
        match direct_server_text(server) {
            Ok(text) => valid.push(text),
            Err(_) => skipped += 1,
        }
    }
    (valid, skipped)
}

/// Full body parse plus validation.
pub fn parse_master_list(text: &str) -> Result<(Vec<String>, usize), String> {
    let servers = parse_master_list_body(text)?;
    Ok(validate_master_list_entries(&servers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_scheme_gate() {
        assert!(validate_master_list_url("http://masters.example/").is_ok());
        assert!(validate_master_list_url("https://masters.example/").is_ok());
        assert!(validate_master_list_url("ftp://masters.example/").is_err());
        assert_eq!(
            validate_master_list_url("file:///x").unwrap_err(),
            "Master lists require HTTP or HTTPS"
        );
    }

    #[test]
    fn http_and_size_errors() {
        assert_eq!(master_list_http_error(404), "Master list returned HTTP 404");
        let big = "a".repeat(MASTER_LIST_MAX_BYTES + 1);
        assert_eq!(
            parse_master_list_body(&big).unwrap_err(),
            "Master list exceeds 1 MiB"
        );
    }

    #[test]
    fn parse_dedups_skips_comments() {
        let body = "# comment\n  1.2.3.4:27960\n\n1.2.3.4:27960\n5.6.7.8:27960  \n";
        let (valid, skipped) = parse_master_list(body).unwrap();
        assert_eq!(valid.len(), 2);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn invalid_lines_counted_not_fatal() {
        let body = "1.2.3.4:27960\nbad address with spaces\n";
        let (valid, skipped) = parse_master_list(body).unwrap();
        assert_eq!(valid.len(), 1);
        assert_eq!(skipped, 1);
    }

    #[test]
    fn server_cap() {
        let body = (0..5000)
            .map(|i| format!("10.0.0.{i}:27960"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            parse_master_list_body(&body).unwrap_err(),
            "Master list exceeds 4096 servers"
        );
    }
}
