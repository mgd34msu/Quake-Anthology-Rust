// NEEDS-LIB-REGISTRATION: pub mod app_startup_masterlist; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Server master list live layer.
//! Port of `src/app/bootstrap/server-master-list.ts`
//! (`fetchServerMasterList`, q2 `ParseMasterPlain` with bounded
//! ownership): HTTP(S) validation, 1 MiB body bound, 4096 server cap,
//! dedup, and skip-counting of invalid lines through the existing
//! `direct_server_text` kernel in `server_browser_addresses`.
//! The fetch runs over the plaintext transport pattern in
//! `quake_core::llm_client` (`fetch_llm_response` via `TcpStream`);
//! `https://` reports the named TLS remainder (`std` has no TLS client).

use crate::server_browser_addresses::direct_server_text;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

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

/// `fetchServerMasterList` in TS: HTTP GET with bounded body ownership,
/// plaintext transport (`llm_client` pattern), and the named TLS
/// remainder for `https://` (`std` has no TLS client).
///
/// Validates the URL, performs a real `TcpStream` HTTP/1.1 exchange
/// through `quake_core::llm_client::fetch_llm_response` (chunked
/// decoding, read-timeout, abort via `cancelled`), checks
/// `!response.ok` -> `master_list_http_error`, enforces the 1 MiB
/// bound, decodes UTF-8 fatal (TS `TextDecoder("utf-8", { fatal: true })`),
/// deduplicates, caps at 4096, and validates each entry via
/// `direct_server_text` with skip-counting.
pub fn fetch_server_master_list(
    url: &str,
    cancelled: &AtomicBool,
    read_timeout: Duration,
) -> Result<Vec<String>, String> {
    fetch_server_master_list_with_skipped(url, cancelled, read_timeout, None)
}

/// Same fetch with a `skipped` callback (`skipped?: (count) => void` in TS).
pub fn fetch_server_master_list_with_skipped(
    url: &str,
    cancelled: &AtomicBool,
    read_timeout: Duration,
    on_skipped: Option<&dyn Fn(usize)>,
) -> Result<Vec<String>, String> {
    validate_master_list_url(url)?;
    // Reuse the plaintext transport kernel; it already reports the named
    // TLS remainder for `https://` instead of a generic reach failure.
    let response = quake_core::llm_client::fetch_llm_response(url, "GET", &[], &[], cancelled, read_timeout)
        .map_err(|error| error.text().to_string())?;
    if !response.ok() {
        quake_core::llm_client::cancel_response_body(&response);
        return Err(master_list_http_error(response.status));
    }
    if response.body.len() > MASTER_LIST_MAX_BYTES {
        return Err(master_list_too_large());
    }
    // TS: `new TextDecoder("utf-8", { fatal: true }).decode(bytes)` — fatal UTF-8.
    let text = std::str::from_utf8(&response.body)
        .map_err(|_| "Master list response is not valid UTF-8".to_string())?;
    let (valid, skipped) = parse_master_list(text)?;
    if skipped > 0 {
        if let Some(callback) = on_skipped {
            callback(skipped);
        }
    }
    Ok(valid)
}

/// Convenience fetch with a fresh cancellation flag.
pub fn fetch_server_master_list_simple(url: &str) -> Result<Vec<String>, String> {
    let cancelled = AtomicBool::new(false);
    fetch_server_master_list(url, &cancelled, Duration::from_secs(10))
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

    #[test]
    fn fetch_https_is_tls_remainder() {
        let cancelled = AtomicBool::new(false);
        let err = fetch_server_master_list("https://masters.example/", &cancelled, Duration::from_secs(2))
            .unwrap_err();
        assert!(
            err.contains("TLS is unavailable"),
            "https should be named TLS remainder, got: {err}"
        );
    }

    #[test]
    fn fetch_http_success_over_plaintext() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = "# comment\n  10.0.0.1:27960\n\n10.0.0.1:27960\n10.0.0.2:27960  \n";
        let body_owned = body.to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            loop {
                let complete = request
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .is_some();
                if complete {
                    break;
                }
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => request.extend_from_slice(&chunk[..count]),
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body_owned.len(),
                body_owned
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        let cancelled = AtomicBool::new(false);
        let url = format!("http://127.0.0.1:{port}/master.txt");
        let servers = fetch_server_master_list(&url, &cancelled, Duration::from_secs(5)).unwrap();
        assert_eq!(servers.len(), 2);
        assert!(servers.contains(&"10.0.0.1:27960".to_string()));
    }

    #[test]
    fn fetch_http_error_status() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            loop {
                if request.windows(4).position(|w| w == b"\r\n\r\n").is_some() {
                    break;
                }
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => request.extend_from_slice(&chunk[..count]),
                }
            }
            let body = "not found";
            let response = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        let cancelled = AtomicBool::new(false);
        let url = format!("http://127.0.0.1:{port}/missing");
        assert_eq!(
            fetch_server_master_list(&url, &cancelled, Duration::from_secs(5)).unwrap_err(),
            "Master list returned HTTP 404"
        );
    }

    #[test]
    fn fetch_oversize_body_rejected() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let big_body = "a".repeat(MASTER_LIST_MAX_BYTES + 1);
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 8192];
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            loop {
                if request.windows(4).position(|w| w == b"\r\n\r\n").is_some() {
                    break;
                }
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => request.extend_from_slice(&chunk[..count]),
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                big_body.len(),
                big_body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        let cancelled = AtomicBool::new(false);
        let url = format!("http://127.0.0.1:{port}/big");
        assert_eq!(
            fetch_server_master_list(&url, &cancelled, Duration::from_secs(5)).unwrap_err(),
            "Master list exceeds 1 MiB"
        );
    }

    #[test]
    fn fetch_skipped_callback() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::Ordering;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = "10.0.0.1:27960\nbad address with spaces\n";
        let body_owned = body.to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            loop {
                if request.windows(4).position(|w| w == b"\r\n\r\n").is_some() {
                    break;
                }
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => request.extend_from_slice(&chunk[..count]),
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body_owned.len(),
                body_owned
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        let cancelled = AtomicBool::new(false);
        let url = format!("http://127.0.0.1:{port}/list");
        let skipped_seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let skipped_clone = skipped_seen.clone();
        let servers = fetch_server_master_list_with_skipped(
            &url,
            &cancelled,
            Duration::from_secs(5),
            Some(&move |count| {
                skipped_clone.store(count, Ordering::SeqCst);
            }),
        )
        .unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(skipped_seen.load(Ordering::SeqCst), 1);
    }
}
