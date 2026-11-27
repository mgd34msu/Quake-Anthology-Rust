// NEEDS-LIB-REGISTRATION: pub mod app_startup_masterlist; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Server master list live layer.
//! Port of `src/app/bootstrap/server-master-list.ts`
//! (`fetchServerMasterList`, q2 `ParseMasterPlain` with bounded
//! ownership): `new URL` validation and normalization for the special
//! HTTP(S) schemes, `fetch`-style redirect following (301/302/303/307/
//! 308 with `Location`, resolved against the current URL), 1 MiB body
//! bound, 4096 server cap, BOM/`String.trim` line handling, dedup, and
//! skip-counting of invalid lines through the existing
//! `direct_server_text` kernel in `server_browser_addresses`.
//! The fetch runs over the plaintext transport pattern in
//! `quake_core::llm_client` (`fetch_llm_response` via `TcpStream`);
//! `https://` reports the named TLS remainder (`std` has no TLS client).
//! Remaining live remainders: the 1 MiB bound is checked on the
//! buffered body rather than incrementally as TS streams it, Bun's
//! redirect cap exceeds the WHATWG 20 used here, IDN and IPv4-number
//! host normalization and URL-userinfo authentication pass through to
//! the resolver, and network/abort failures surface the shared
//! transport's LLM-flavored messages (the TS `has no response body`
//! and non-byte-stream branches are unreachable over a buffered byte
//! body; Bun likewise gives 204 responses an empty stream).

use crate::server_browser_addresses::direct_server_text;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Maximum master-list body bytes.
pub const MASTER_LIST_MAX_BYTES: usize = 1024 * 1024;

/// Maximum servers in one master list.
pub const MASTER_LIST_MAX_SERVERS: usize = 4096;

/// Redirects `fetch` follows before failing (WHATWG fetch cap).
pub const MASTER_LIST_MAX_REDIRECTS: usize = 20;

/// Invalid-URL failure message (Bun's `new URL` error text).
pub fn master_list_invalid_url(url: &str) -> String {
    format!("\"{url}\" cannot be parsed as a URL.")
}

/// Parse and validate a master-list URL as `new URL(url)` plus the
/// TS protocol gate do: surrounding C0/space trimmed, tabs/newlines
/// removed, scheme must be `http:`/`https:`, and host/port/path
/// normalized. Returns the serialized URL (`new URL(url).href`).
pub fn validate_master_list_url(url: &str) -> Result<String, String> {
    Ok(parse_master_list_url(url)?.href())
}

/// Parsed, normalized master-list URL (`new URL(url)` for the special
/// `http:`/`https:` schemes). `path` is in serialized form (leading
/// `/`, dot segments resolved, percent-encoded) and `host` keeps its
/// IPv6 brackets; `port` is `None` when absent or the scheme default.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MasterListUrl {
    scheme: String,
    userinfo: Option<String>,
    host: String,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

impl MasterListUrl {
    /// Serialized URL, mirroring `new URL(url).href`.
    fn href(&self) -> String {
        let mut href = format!("{}://", self.scheme);
        if let Some(userinfo) = &self.userinfo {
            href.push_str(&userinfo.replace('@', "%40"));
            href.push('@');
        }
        href.push_str(&self.host);
        if let Some(port) = self.port {
            href.push_str(&format!(":{port}"));
        }
        href.push_str(&self.path);
        if let Some(query) = &self.query {
            href.push('?');
            href.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            href.push('#');
            href.push_str(fragment);
        }
        href
    }

    /// The URL `fetch` actually requests: no userinfo, no fragment.
    fn request_url(&self) -> String {
        let mut target = format!("{}://{}", self.scheme, self.host);
        if let Some(port) = self.port {
            target.push_str(&format!(":{port}"));
        }
        target.push_str(&self.path);
        if let Some(query) = &self.query {
            target.push('?');
            target.push_str(query);
        }
        target
    }
}

/// Percent-encode one URL component: C0 controls, space, DEL and
/// non-ASCII bytes plus the component's extra encode-set characters.
fn percent_encode(value: &str, extra: &[u8]) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte <= b' ' || byte > 0x7e || extra.contains(&byte) {
            encoded.push_str(&format!("%{byte:02X}"));
        } else {
            encoded.push(byte as char);
        }
    }
    encoded
}

fn is_single_dot_segment(segment: &str) -> bool {
    segment == "." || segment.eq_ignore_ascii_case("%2e")
}

fn is_double_dot_segment(segment: &str) -> bool {
    segment == ".."
        || segment.eq_ignore_ascii_case(".%2e")
        || segment.eq_ignore_ascii_case("%2e.")
        || segment.eq_ignore_ascii_case("%2e%2e")
}

/// Serialize a URL path the WHATWG way: `/`/`\` separated, dot
/// segments resolved, each segment percent-encoded, leading `/`.
fn serialize_url_path(raw_path: &str) -> String {
    let parts: Vec<&str> = raw_path.split(['/', '\\']).collect();
    let mut segments: Vec<String> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let last = index + 1 == parts.len();
        if index == 0 && part.is_empty() {
            continue;
        }
        if is_double_dot_segment(part) {
            segments.pop();
            if last {
                segments.push(String::new());
            }
        } else if is_single_dot_segment(part) {
            if last {
                segments.push(String::new());
            }
        } else {
            segments.push(percent_encode(part, b"\"#<>`{}"));
        }
    }
    format!("/{}", segments.join("/"))
}

/// Split the part after the authority into raw path, query, fragment.
fn split_url_tail(tail: &str) -> (&str, Option<&str>, Option<&str>) {
    let (before_fragment, fragment) = match tail.find('#') {
        Some(index) => (&tail[..index], Some(&tail[index + 1..])),
        None => (tail, None),
    };
    match before_fragment.find('?') {
        Some(index) => (
            &before_fragment[..index],
            Some(&before_fragment[index + 1..]),
            fragment,
        ),
        None => (before_fragment, None, fragment),
    }
}

/// Assemble a normalized URL from authority parts and a raw tail.
fn master_list_url(
    scheme: String,
    userinfo: Option<String>,
    host: String,
    port: Option<u16>,
    raw_path: &str,
    query: Option<&str>,
    fragment: Option<&str>,
) -> MasterListUrl {
    MasterListUrl {
        scheme,
        userinfo,
        host,
        port,
        path: serialize_url_path(raw_path),
        query: query.map(|value| percent_encode(value, b"\"#<>'")),
        fragment: fragment.map(|value| percent_encode(value, b"\"<>`")),
    }
}

/// URL input preprocessing: remove all tabs/newlines, then strip
/// leading and trailing C0 controls and spaces.
fn clean_url_text(url: &str) -> String {
    let without_tabs: String = url
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    without_tabs.trim_matches(|c: char| c <= ' ').to_string()
}

/// `new URL(url)` for the special HTTP(S) schemes, plus the TS
/// protocol gate. Hosts are lowercased but not IDN- or IPv4-number-
/// normalized (the resolver sees the textual host, as before).
fn parse_master_list_url(url: &str) -> Result<MasterListUrl, String> {
    let invalid = || master_list_invalid_url(url);
    let text = clean_url_text(url);
    let colon = text.find(':').ok_or_else(invalid)?;
    let scheme_raw = &text[..colon];
    let mut scheme_chars = scheme_raw.chars();
    let scheme_valid = scheme_chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_valid {
        return Err(invalid());
    }
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err("Master lists require HTTP or HTTPS".to_string());
    }
    // Special schemes ignore the slashes before the authority.
    let rest = text[colon + 1..].trim_start_matches(['/', '\\']);
    let authority_end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = (&rest[..authority_end], &rest[authority_end..]);
    let (userinfo, host_port) = match authority.rfind('@') {
        Some(at) => (
            Some(authority[..at].to_string()).filter(|value| !value.is_empty()),
            &authority[at + 1..],
        ),
        None => (None, authority),
    };
    let (host, port_text) = if let Some(inner) = host_port.strip_prefix('[') {
        let close = inner.find(']').ok_or_else(invalid)?;
        let address = inner[..close]
            .parse::<std::net::Ipv6Addr>()
            .map_err(|_| invalid())?;
        let after = &inner[close + 1..];
        let port_text = match after.strip_prefix(':') {
            Some(port) => Some(port),
            None if after.is_empty() => None,
            None => return Err(invalid()),
        };
        (format!("[{address}]"), port_text)
    } else {
        let (host_raw, port_text) = match host_port.find(':') {
            Some(index) => (&host_port[..index], Some(&host_port[index + 1..])),
            None => (host_port, None),
        };
        if host_raw.is_empty()
            || host_raw.chars().any(|c| {
                c <= ' '
                    || c == '\u{7f}'
                    || matches!(
                        c,
                        '#' | '/' | '?' | '@' | '[' | ']' | '\\' | '<' | '>' | '^' | '|' | '%'
                    )
            })
        {
            return Err(invalid());
        }
        (host_raw.to_lowercase(), port_text)
    };
    let default_port: u32 = if scheme == "https" { 443 } else { 80 };
    let port = match port_text {
        None | Some("") => None,
        Some(text) => {
            if !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid());
            }
            let value = text.parse::<u32>().map_err(|_| invalid())?;
            if value > 65535 {
                return Err(invalid());
            }
            if value == default_port {
                None
            } else {
                Some(value as u16)
            }
        }
    };
    let (raw_path, query, fragment) = split_url_tail(tail);
    Ok(master_list_url(
        scheme, userinfo, host, port, raw_path, query, fragment,
    ))
}

fn has_url_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            return false;
        }
    }
    false
}

/// Resolve a redirect `Location` against the current URL
/// (`new URL(location, current)` in `fetch`'s redirect handling).
fn resolve_master_list_url(base: &MasterListUrl, location: &str) -> Result<MasterListUrl, String> {
    let text = clean_url_text(location);
    if text.is_empty() {
        let mut same = base.clone();
        same.fragment = None;
        return Ok(same);
    }
    if has_url_scheme(&text) {
        return parse_master_list_url(&text);
    }
    let mut chars = text.chars();
    let first = chars.next().unwrap_or_default();
    let second = chars.next().unwrap_or_default();
    if matches!(first, '/' | '\\') && matches!(second, '/' | '\\') {
        return parse_master_list_url(&format!("{}:{text}", base.scheme));
    }
    let (raw_path, query, fragment) = split_url_tail(&text);
    if first == '#' {
        let mut same = base.clone();
        same.fragment = fragment.map(|value| percent_encode(value, b"\"<>`"));
        return Ok(same);
    }
    let merged_path;
    let effective_path: &str = if matches!(first, '/' | '\\') {
        raw_path
    } else if first == '?' {
        &base.path
    } else {
        let directory = base
            .path
            .rfind('/')
            .map(|index| &base.path[..=index])
            .unwrap_or("/");
        merged_path = format!("{directory}{raw_path}");
        &merged_path
    };
    Ok(master_list_url(
        base.scheme.clone(),
        base.userinfo.clone(),
        base.host.clone(),
        base.port,
        effective_path,
        query,
        fragment,
    ))
}

/// HTTP status failure message.
pub fn master_list_http_error(status: u16) -> String {
    format!("Master list returned HTTP {status}")
}

/// Oversize body message.
pub fn master_list_too_large() -> String {
    "Master list exceeds 1 MiB".to_string()
}

/// JS `String.prototype.trim` characters: ECMAScript WhiteSpace
/// (Unicode White_Space except U+0085, plus U+FEFF) and line
/// terminators (already inside White_Space).
fn is_js_trim_char(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// Parse a master-list body: trim, drop empties/comments, dedup.
/// A leading U+FEFF is dropped first, mirroring the BOM sniffing
/// of TS `TextDecoder("utf-8", { fatal: true })` on the fetch path.
pub fn parse_master_list_body(text: &str) -> Result<Vec<String>, String> {
    if text.len() > MASTER_LIST_MAX_BYTES {
        return Err(master_list_too_large());
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut seen = std::collections::HashSet::new();
    let mut servers = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_matches(is_js_trim_char);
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
/// Validates and normalizes the URL (`new URL`), performs real
/// `TcpStream` HTTP/1.1 exchanges through
/// `quake_core::llm_client::fetch_llm_response` (chunked decoding,
/// read-timeout, abort via `cancelled`), following 301/302/303/307/
/// 308 redirects with a `Location` header as `fetch` does, checks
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
    let mut target = parse_master_list_url(url)?;
    // Reuse the plaintext transport kernel; it already reports the named
    // TLS remainder for `https://` instead of a generic reach failure.
    // Redirects are followed here, since the kernel is one exchange.
    let mut redirects = 0usize;
    let response = loop {
        let response = quake_core::llm_client::fetch_llm_response(
            &target.request_url(),
            "GET",
            &[],
            &[],
            cancelled,
            read_timeout,
        )
        .map_err(|error| error.text().to_string())?;
        if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            break response;
        }
        let Some(location) = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.clone())
        else {
            break response;
        };
        if redirects == MASTER_LIST_MAX_REDIRECTS {
            return Err("Master list redirected too many times".to_string());
        }
        redirects += 1;
        quake_core::llm_client::cancel_response_body(&response);
        target = resolve_master_list_url(&target, &location)?;
    };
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
