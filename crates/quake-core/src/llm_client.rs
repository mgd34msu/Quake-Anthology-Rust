// SPDX-License-Identifier: GPL-2.0-or-later
//! LLM HTTP transport and subscription loopback.
//! Port of `src/llm/errors.ts` (`LlmSettingsError`, `LlmHttpError`),
//! `src/llm/request.ts` (`TransportRequest`, `fetchLlmResponse`,
//! `checkRequestAbort`), `src/llm/sse.ts` (`consumeSse`), the SSE
//! cursors in `src/llm/api.ts` / `src/llm/responses.ts`, and the
//! loopback half of `src/llm/auth.ts` / `src/llm/auth-worker.ts`.
//!
//! HTTP runs over `std::net::TcpStream` (plaintext `http://`); an
//! `https://` URL reports the named TLS remainder instead of a
//! generic reach failure. The OAuth browser flow binds the loopback
//! callback on `127.0.0.1` exactly like `auth-worker.ts`; opening
//! the browser itself stays caller-provided (`open_browser`).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

// ---------------------------------------------------------------------------
// errors.ts

/// Only messages constructed by the settings/auth boundary may reach
/// the UI (`LlmSettingsError`), with `LlmHttpError` carrying the status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmError {
    message: String,
    status: Option<u16>,
}

impl LlmError {
    pub fn message(message: &str) -> Self {
        Self {
            message: message.to_string(),
            status: None,
        }
    }

    pub fn http(status: u16) -> Self {
        Self {
            message: llm_http_error_message(status),
            status: Some(status),
        }
    }

    pub fn text(&self) -> &str {
        &self.message
    }

    pub fn status(&self) -> Option<u16> {
        self.status
    }

    pub fn is_cancelled(&self) -> bool {
        self.message == "LLM request cancelled."
    }
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LlmError {}

/// `LlmHttpError` advice per status (`errors.ts`).
pub fn llm_http_error_message(status: u16) -> String {
    let advice = if status == 401 || status == 403 {
        "Check the selected provider's credential or sign in again."
    } else if status == 429 {
        "The service limit was reached. Try again later."
    } else if status == 400 || status == 404 {
        "Check the model and service settings."
    } else {
        "Try again later."
    };
    format!("LLM service returned HTTP {status}. {advice}")
}

fn settings_error(message: &str) -> LlmError {
    LlmError::message(message)
}

fn cancelled_error() -> LlmError {
    settings_error("LLM request cancelled.")
}

/// `record` in `src/llm/auth.ts`: a stored document must be an object.
pub fn llm_record(value: &Value) -> Result<&serde_json::Map<String, Value>, LlmError> {
    value
        .as_object()
        .ok_or_else(|| settings_error("Invalid LLM settings data."))
}

// ---------------------------------------------------------------------------
// request.ts: abort + fetch

/// `checkRequestAbort` (`request.ts`).
pub fn check_request_abort(cancelled: &AtomicBool) -> Result<(), LlmError> {
    if cancelled.load(Ordering::SeqCst) {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

/// `LlmRequestInput` minus the Bun `AbortSignal` (callers pass the
/// shared `cancelled` flag where `request.ts` passes `signal`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmRequestInput {
    pub prompt: String,
    pub instructions: String,
    pub session_instructions: Option<String>,
    pub session_id: Option<String>,
}

/// Single prior conversation turn sent back on subsequent LLM requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmTurn {
    pub role: String,
    pub text: String,
}

/// `TransportRequest` (`request.ts`): model + optional reasoning
/// effort over a bound cancellation token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportRequest {
    pub prompt: String,
    pub instructions: String,
    pub session_instructions: Option<String>,
    pub session_id: Option<String>,
    pub model: String,
    pub reasoning_effort: Option<String>,
}

/// A completed HTTP exchange (`fetchLlmResponse` leg): the buffered
/// status, headers, and body. `cancel_response_body` is a no-op for
/// buffered bodies, kept for call-site parity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmHttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl LlmHttpResponse {
    pub fn ok(&self) -> bool {
        matches!(self.status, 200..=299)
    }

    pub fn content_type(&self) -> Option<String> {
        self.headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value.clone())
    }
}

/// `cancelResponseBody` (`request.ts`): dropping the buffered body is
/// the cancel; there is no stream to drain.
pub fn cancel_response_body(_response: &LlmHttpResponse) {}

/// `responseBody` (`request.ts`): present bodies are byte streams;
/// the buffered half answers with their length.
pub fn response_body_len(response: &LlmHttpResponse) -> Option<usize> {
    Some(response.body.len())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
    host_header: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, LlmError> {
    let (https, rest) = if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else {
        return Err(settings_error(
            "Could not reach the LLM service. Check its URL and connection.",
        ));
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(settings_error(
            "Could not reach the LLM service. Check its URL and connection.",
        ));
    }
    let (host, port) = if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() {
            return Err(settings_error(
                "Could not reach the LLM service. Check its URL and connection.",
            ));
        }
        let port = port.parse::<u16>().map_err(|_| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?;
        (host.to_string(), port)
    } else {
        let default = if https { 443 } else { 80 };
        (authority.to_string(), default)
    };
    Ok(ParsedUrl {
        https,
        host: host.clone(),
        port,
        path: path.to_string(),
        host_header: authority.to_string(),
    })
}

fn resolve_socket(host: &str, port: u16) -> Result<SocketAddr, LlmError> {
    (host, port)
        .to_socket_addrs()
        .map_err(|_| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?
        .next()
        .ok_or_else(|| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })
}

fn write_http_request(
    stream: &mut TcpStream,
    url: &ParsedUrl,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(), LlmError> {
    let mut request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        url.path, url.host_header
    );
    if !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|_| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })
}

fn decode_chunked(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
        let line = String::from_utf8_lossy(&rest[..end]).trim().to_string();
        let Some(size) = usize::from_str_radix(line.split(';').next().unwrap_or(""), 16).ok()
        else {
            break;
        };
        rest = &rest[end + 1..];
        if size == 0 || rest.len() < size {
            break;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        if rest.starts_with(b"\r\n") {
            rest = &rest[2..];
        } else if rest.starts_with(b"\n") {
            rest = &rest[1..];
        } else {
            break;
        }
    }
    out
}

fn split_http_response(raw: &[u8]) -> Result<LlmHttpResponse, LlmError> {
    let head_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|window| window == b"\n\n"))
        .ok_or_else(|| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?;
    let head = String::from_utf8(raw[..head_end].to_vec()).map_err(|_| {
        settings_error("Could not reach the LLM service. Check its URL and connection.")
    })?;
    let mut lines = head.lines();
    let status_line = lines.next().ok_or_else(|| {
        settings_error("Could not reach the LLM service. Check its URL and connection.")
    })?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|text| text.parse::<u16>().ok())
        .ok_or_else(|| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let mut body = raw[head_end..].to_vec();
    // Skip the blank-line separator itself.
    let separator = if raw[head_end..].starts_with(b"\r\n\r\n") {
        4
    } else {
        2
    };
    body.drain(..separator);
    if headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding") && value.to_lowercase().contains("chunked")
    }) {
        body = decode_chunked(&body);
    }
    Ok(LlmHttpResponse {
        status,
        headers,
        body,
    })
}

fn read_http_bytes(
    stream: &mut TcpStream,
    cancelled: &AtomicBool,
    read_timeout: Duration,
) -> Result<Vec<u8>, LlmError> {
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(|_| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?;
    let deadline = std::time::Instant::now() + read_timeout;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        check_request_abort(cancelled)?;
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => raw.extend_from_slice(&chunk[..count]),
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                if std::time::Instant::now() >= deadline {
                    return Err(settings_error(
                        "Could not reach the LLM service. Check its URL and connection.",
                    ));
                }
                continue;
            }
            Err(_) => {
                return Err(settings_error(
                    "Could not reach the LLM service. Check its URL and connection.",
                ))
            }
        }
    }
    Ok(raw)
}

fn parse_curl_header_dump(raw_headers: &[u8]) -> Result<(u16, Vec<(String, String)>), LlmError> {
    let text = String::from_utf8_lossy(raw_headers);
    let mut blocks: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 3 < bytes.len() && &bytes[i..i + 4] == b"\r\n\r\n" {
            let block = text[start..i].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            i += 4;
            start = i;
            continue;
        }
        if i + 1 < bytes.len() && &bytes[i..i + 2] == b"\n\n" {
            let block = text[start..i].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            i += 2;
            start = i;
            continue;
        }
        i += 1;
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        blocks.push(tail);
    }
    // Use the final non-1xx HTTP header block (skipping `HTTP/1.1 100 Continue` or proxy CONNECT).
    let mut chosen: Option<(u16, Vec<(String, String)>)> = None;
    for block in blocks {
        let mut lines = block.lines();
        let Some(status_line) = lines.next() else {
            continue;
        };
        let Some(status) = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
        else {
            continue;
        };
        let mut hdrs = Vec::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                hdrs.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
        chosen = Some((status, hdrs));
    }
    chosen.ok_or_else(|| {
        settings_error("Could not reach the LLM service. Check its URL and connection.")
    })
}

fn curl_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => {}
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

struct TempFileGuard(std::path::PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn create_private_temp_file(prefix: &str) -> Result<TempFileGuard, LlmError> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("quake-anthology-{prefix}-{pid}-{nanos}-{seq}"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| {
                settings_error("Could not reach the LLM service. Check its URL and connection.")
            })?;
    }
    #[cfg(not(unix))]
    {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| {
                settings_error("Could not reach the LLM service. Check its URL and connection.")
            })?;
    }
    Ok(TempFileGuard(path))
}

fn fetch_https_via_curl(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    cancelled: &AtomicBool,
    read_timeout: Duration,
) -> Result<LlmHttpResponse, LlmError> {
    use std::process::{Command, Stdio};

    check_request_abort(cancelled)?;
    let cfg_guard = create_private_temp_file("curl-cfg")?;
    let hdr_guard = create_private_temp_file("curl-hdr")?;

    let mut cfg = String::new();
    cfg.push_str(&format!("url = {}\n", curl_quote(url)));
    cfg.push_str(&format!("request = {}\n", curl_quote(method)));
    cfg.push_str(&format!(
        "dump-header = {}\n",
        curl_quote(&hdr_guard.0.to_string_lossy())
    ));
    for (name, value) in headers {
        let line = format!("{name}: {value}");
        cfg.push_str(&format!("header = {}\n", curl_quote(&line)));
    }
    std::fs::write(&cfg_guard.0, cfg.as_bytes()).map_err(|_| {
        settings_error("Could not reach the LLM service. Check its URL and connection.")
    })?;

    let max_secs = read_timeout.as_secs().max(5).to_string();
    let mut cmd = Command::new("curl");
    cmd.args([
        "--silent",
        "--show-error",
        "--no-buffer",
        "--connect-timeout",
        "10",
        "--max-time",
        &max_secs,
        "--config",
    ])
    .arg(&cfg_guard.0);
    if !body.is_empty() {
        cmd.args(["--data-binary", "@-"]);
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|_| {
        settings_error(
            "TLS is unavailable in this build (curl not found); install curl to reach HTTPS LLM services.",
        )
    })?;

    if !body.is_empty() {
        if let Some(mut stdin) = child.stdin.take() {
            let payload = body.to_vec();
            std::thread::spawn(move || {
                let _ = stdin.write_all(&payload);
            });
        }
    }

    let stdout_pipe = child.stdout.take();
    let reader_handle = std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut out);
        }
        out
    });

    let deadline = std::time::Instant::now() + read_timeout + Duration::from_secs(5);
    loop {
        if cancelled.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader_handle.join();
            return Err(cancelled_error());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let body_bytes = reader_handle.join().unwrap_or_default();
                let raw_headers = std::fs::read(&hdr_guard.0).unwrap_or_default();
                if raw_headers.is_empty() && !status.success() {
                    return Err(settings_error(
                        "Could not reach the LLM service. Check its URL and connection.",
                    ));
                }
                let (http_status, resp_headers) = parse_curl_header_dump(&raw_headers)?;
                // Match TS `redirect: "error"`: never silently accept unfollowed 3xx redirects.
                if (300..=399).contains(&http_status) {
                    return Err(settings_error(
                        "Could not reach the LLM service. Unexpected redirect response.",
                    ));
                }
                check_request_abort(cancelled)?;
                return Ok(LlmHttpResponse {
                    status: http_status,
                    headers: resp_headers,
                    body: body_bytes,
                });
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader_handle.join();
                    return Err(settings_error(
                        "Could not reach the LLM service. Check its URL and connection.",
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader_handle.join();
                return Err(settings_error(
                    "Could not reach the LLM service. Check its URL and connection.",
                ));
            }
        }
    }
}

/// `fetchLlmResponse` (`request.ts`): plaintext `http://` over `TcpStream`, and
/// `https://` over TLS via system `curl` with private `0600` header config + cancel support.
pub fn fetch_llm_response(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    cancelled: &AtomicBool,
    read_timeout: Duration,
) -> Result<LlmHttpResponse, LlmError> {
    check_request_abort(cancelled)?;
    let parsed = parse_http_url(url)?;
    if parsed.https {
        return fetch_https_via_curl(url, method, headers, body, cancelled, read_timeout);
    }
    let address = resolve_socket(&parsed.host, parsed.port)?;
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(10)).map_err(|_| {
            settings_error("Could not reach the LLM service. Check its URL and connection.")
        })?;
    write_http_request(&mut stream, &parsed, method, headers, body)?;
    let raw = read_http_bytes(&mut stream, cancelled, read_timeout)?;
    check_request_abort(cancelled)?;
    split_http_response(&raw)
}

// ---------------------------------------------------------------------------
// sse.ts: consumeSse

/// `SseEvent` (`sse.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

/// `MAX_STREAM_BYTES` (`sse.ts`).
pub const SSE_MAX_STREAM_BYTES: usize = 1_048_576;

/// `responseFormat` (`sse.ts`).
pub fn response_format(status: u16, content_type: Option<&str>, has_body: bool) -> String {
    let format = match content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_lowercase())
    {
        None => "missing content type".to_string(),
        Some(ref value) if value == "text/event-stream" => "event stream".to_string(),
        Some(ref value) if value == "application/json" => "JSON".to_string(),
        Some(ref value) if value == "text/html" => "HTML".to_string(),
        Some(ref value) if value == "text/plain" => "plain text".to_string(),
        Some(_) => "other content type".to_string(),
    };
    let _ = has_body;
    format!("HTTP {status}, {format}")
}

#[derive(Debug)]
struct SseLineParser {
    buffer: String,
    event: String,
    data: Vec<String>,
    received: bool,
}

impl SseLineParser {
    fn new() -> Self {
        Self {
            buffer: String::new(),
            event: "message".to_string(),
            data: Vec::new(),
            received: false,
        }
    }

    fn dispatch(&mut self, cancelled: &AtomicBool) -> Result<Option<SseEvent>, LlmError> {
        check_request_abort(cancelled)?;
        if self.data.is_empty() {
            self.event = "message".to_string();
            return Ok(None);
        }
        self.received = true;
        let event = SseEvent {
            event: self.event.clone(),
            data: self.data.join("\n"),
        };
        self.event = "message".to_string();
        self.data.clear();
        Ok(Some(event))
    }

    fn line(&mut self, value: &str, cancelled: &AtomicBool) -> Result<Option<SseEvent>, LlmError> {
        if value.is_empty() {
            return self.dispatch(cancelled);
        }
        if value.starts_with(':') {
            return Ok(None);
        }
        let (field, content) = match value.find(':') {
            Some(index) => (
                &value[..index],
                value[index + 1..]
                    .strip_prefix(' ')
                    .unwrap_or(&value[index + 1..]),
            ),
            None => (value, ""),
        };
        if field == "data" {
            self.data.push(content.to_string());
        } else if field == "event" {
            self.event = content.to_string();
        }
        Ok(None)
    }

    fn drain(
        &mut self,
        final_read: bool,
        cancelled: &AtomicBool,
        sink: &mut Vec<SseEvent>,
    ) -> Result<bool, LlmError> {
        let stopped = false;
        loop {
            let bytes = self.buffer.as_bytes();
            let mut split = None;
            for (index, byte) in bytes.iter().enumerate() {
                if *byte == b'\r' || *byte == b'\n' {
                    if !final_read && index + 1 == bytes.len() && *byte == b'\r' {
                        split = None;
                        break;
                    }
                    let width = if bytes[index] == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
                        2
                    } else {
                        1
                    };
                    let length = index;
                    let value = self.buffer[..length].to_string();
                    self.buffer = self.buffer[index + width..].to_string();
                    split = Some(value);
                    break;
                }
            }
            let Some(value) = split else { break };
            if let Some(event) = self.line(&value, cancelled)? {
                sink.push(event);
            }
        }
        if final_read && !self.buffer.is_empty() {
            let tail = std::mem::take(&mut self.buffer);
            if let Some(event) = self.line(&tail, cancelled)? {
                sink.push(event);
            }
        }
        if final_read {
            if let Some(event) = self.line("", cancelled)? {
                sink.push(event);
            }
        }
        Ok(stopped)
    }
}

/// Decode the buffered body with the `consumeSse` line discipline
/// (`sse.ts`): fatal UTF-8, comments, `data:`/`event:` fields,
/// final-line flush, and the 1 MiB cap. `on_event` returns
/// `Ok(true)` to stop, mirroring the TS `=== true` check.
pub fn consume_sse_body(
    body: &[u8],
    status: u16,
    content_type: Option<&str>,
    require_content_type: bool,
    cancelled: &AtomicBool,
    on_event: &mut impl FnMut(SseEvent) -> Result<bool, LlmError>,
) -> Result<(), LlmError> {
    let declared = content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_lowercase());
    if require_content_type && declared.as_deref() != Some("text/event-stream") {
        return Err(settings_error(&format!(
            "LLM service did not return an event stream ({}).",
            response_format(status, content_type, !body.is_empty())
        )));
    }
    if body.len() > SSE_MAX_STREAM_BYTES {
        return Err(settings_error("LLM response exceeded the size limit."));
    }
    let text = std::str::from_utf8(body)
        .map_err(|_| settings_error("Could not read the LLM response stream."))?;
    check_request_abort(cancelled)?;
    let mut parser = SseLineParser::new();
    parser.buffer.push_str(text);
    let mut staged = Vec::new();
    parser.drain(true, cancelled, &mut staged)?;
    let received = parser.received || !staged.is_empty();
    for event in staged {
        check_request_abort(cancelled)?;
        if on_event(event)? {
            let _ = received;
            return Ok(());
        }
    }
    if !received {
        return Err(settings_error(&format!(
            "LLM service returned no event data ({}).",
            response_format(status, content_type, !body.is_empty())
        )));
    }
    Ok(())
}

fn json_object(value: &Value) -> Result<&serde_json::Map<String, Value>, LlmError> {
    value
        .as_object()
        .ok_or_else(|| settings_error("LLM service returned invalid completion data."))
}

// ---------------------------------------------------------------------------
// api.ts: chat completions

fn build_responses_input(history: &[LlmTurn], prompt: &str) -> Value {
    let mut items = Vec::with_capacity(history.len() + 1);
    for turn in history {
        let is_assistant = turn.role.eq_ignore_ascii_case("assistant");
        let role = if is_assistant { "assistant" } else { "user" };
        let content_type = if is_assistant {
            "output_text"
        } else {
            "input_text"
        };
        items.push(serde_json::json!({
            "role": role,
            "content": [{"type": content_type, "text": turn.text}],
        }));
    }
    items.push(serde_json::json!({
        "role": "user",
        "content": [{"type": "input_text", "text": prompt}],
    }));
    Value::Array(items)
}

fn build_chat_messages(instructions: &str, history: &[LlmTurn], prompt: &str) -> Value {
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(serde_json::json!({"role": "system", "content": instructions}));
    for turn in history {
        let role = if turn.role.eq_ignore_ascii_case("assistant") {
            "assistant"
        } else {
            "user"
        };
        messages.push(serde_json::json!({"role": role, "content": turn.text}));
    }
    messages.push(serde_json::json!({"role": "user", "content": prompt}));
    Value::Array(messages)
}

/// `requestChatCompletions` (`api.ts`): stream `/chat/completions`
/// and accumulate `choices[0].delta.content` (single-turn wrapper).
pub fn request_chat_completions(
    input: &TransportRequest,
    api_key: &str,
    base_url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_chat_completions_with_history(input, &[], api_key, base_url, cancelled, on_text)
}

/// Multi-turn `/chat/completions` request including prior conversation history.
pub fn request_chat_completions_with_history(
    input: &TransportRequest,
    history: &[LlmTurn],
    api_key: &str,
    base_url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    check_request_abort(cancelled)?;
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body = serde_json::json!({
        "model": input.model,
        "reasoning_effort": input.reasoning_effort,
        "messages": build_chat_messages(&input.instructions, history, &input.prompt),
        "stream": true,
    });
    let mut body = body
        .as_object()
        .cloned()
        .ok_or_else(|| settings_error("LLM service returned invalid completion data."))?;
    if input.reasoning_effort.is_none() {
        body.remove("reasoning_effort");
    }
    let payload = serde_json::to_string(&Value::Object(body))
        .map_err(|_| settings_error("LLM service returned invalid completion data."))?;
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {api_key}")),
        ("content-type".to_string(), "application/json".to_string()),
        ("accept".to_string(), "text/event-stream".to_string()),
    ];
    let response = fetch_llm_response(
        &url,
        "POST",
        &headers,
        payload.as_bytes(),
        cancelled,
        Duration::from_secs(120),
    )?;
    if !response.ok() {
        cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    let mut on_text = on_text;
    let mut text = String::new();
    let mut finished = false;
    let mut done = false;
    let mut handler = |event: SseEvent| -> Result<bool, LlmError> {
        if event.data == "[DONE]" {
            done = true;
            return Ok(true);
        }
        let value: Value = serde_json::from_str(&event.data)
            .map_err(|_| settings_error("LLM service returned invalid stream data."))?;
        let chunk = json_object(&value)?;
        if chunk.contains_key("error") || event.event == "error" {
            return Err(settings_error("LLM service reported a response error."));
        }
        let choices = chunk
            .get("choices")
            .ok_or_else(|| settings_error("LLM service returned invalid completion data."))?;
        let choices = choices
            .as_array()
            .ok_or_else(|| settings_error("LLM service returned invalid completion data."))?;
        for item in choices {
            let choice = json_object(item)?;
            if choice.get("index").and_then(Value::as_i64) != Some(0) {
                continue;
            }
            let delta = choice
                .get("delta")
                .ok_or_else(|| settings_error("LLM service returned invalid completion data."))?;
            let delta = json_object(delta)?;
            if delta.contains_key("tool_calls") || delta.contains_key("function_call") {
                return Err(settings_error(
                    "LLM service returned an unsupported tool call.",
                ));
            }
            if let Some(refusal) = delta.get("refusal") {
                if let Some(refusal) = refusal.as_str() {
                    if !refusal.is_empty() {
                        return Err(settings_error("LLM service declined the request."));
                    }
                }
            }
            let content = delta.get("content").cloned();
            if let Some(content) = content {
                if !content.is_null() {
                    let content = content.as_str().ok_or_else(|| {
                        settings_error("LLM service returned invalid completion content.")
                    })?;
                    if finished {
                        return Err(settings_error(
                            "LLM service returned invalid completion content.",
                        ));
                    }
                    text.push_str(content);
                    if !content.is_empty() {
                        if let Some(callback) = on_text.as_deref_mut() {
                            callback(content);
                        }
                    }
                }
            }
            let finish = choice.get("finish_reason").cloned();
            if let Some(finish) = finish {
                if !finish.is_null() {
                    if finish.as_str() != Some("stop") {
                        return Err(settings_error(
                            "LLM response was incomplete or declined. Try a shorter request.",
                        ));
                    }
                    finished = true;
                }
            }
        }
        Ok(false)
    };
    // Streamed bodies must carry the event-stream content type.
    consume_sse_body(
        &response.body,
        response.status,
        response.content_type().as_deref(),
        true,
        cancelled,
        &mut handler,
    )?;
    check_request_abort(cancelled)?;
    if !done || !finished {
        return Err(settings_error(
            "LLM response ended before completion. Try again.",
        ));
    }
    if text.trim().is_empty() {
        return Err(settings_error("LLM service returned an empty response."));
    }
    Ok(text)
}

// ---------------------------------------------------------------------------
// responses.ts

fn output_item_text(value: &Value, label: &str) -> Result<String, LlmError> {
    let item = value
        .as_object()
        .ok_or_else(|| settings_error("Invalid LLM response."))?;
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    if item_type != "message" && item_type != "reasoning" {
        return Err(settings_error(&format!(
            "{label} returned an unsupported output item."
        )));
    }
    let mut text = String::new();
    if item_type == "message" {
        if let Some(content) = item.get("content") {
            let content = content
                .as_array()
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            for part in content {
                let entry = part
                    .as_object()
                    .ok_or_else(|| settings_error("Invalid LLM response."))?;
                let part_type = entry.get("type").and_then(Value::as_str).unwrap_or("");
                if part_type == "refusal" {
                    return Err(settings_error(&format!("{label} declined the request.")));
                }
                if part_type != "output_text" {
                    return Err(settings_error(&format!(
                        "{label} returned unsupported content."
                    )));
                }
                let part_text = entry
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| settings_error("Invalid LLM response."))?;
                text.push_str(part_text);
            }
        }
    }
    Ok(text)
}

/// `readResponses` (`responses.ts`): OpenAI Responses SSE cursor.
/// `require_content_type` is the TS `requireContentType` leg.
pub fn read_responses(
    input: &TransportRequest,
    body: &[u8],
    status: u16,
    content_type: Option<&str>,
    label: &str,
    require_content_type: bool,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    check_request_abort(cancelled)?;
    let mut on_text = on_text;
    let mut text = String::new();
    let mut completed = false;
    let mut handler = |event: SseEvent| -> Result<bool, LlmError> {
        if event.data == "[DONE]" {
            return Ok(false);
        }
        let value: Value = serde_json::from_str(&event.data)
            .map_err(|_| settings_error("Invalid LLM response."))?;
        let item = value
            .as_object()
            .ok_or_else(|| settings_error("Invalid LLM response."))?;
        let kind = item
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| event.event.clone());
        if kind == "response.failed" || kind == "response.incomplete" || kind == "error" {
            return Err(settings_error(&format!(
                "{label} response failed. Try again."
            )));
        }
        if kind.starts_with("response.refusal.") {
            return Err(settings_error(&format!("{label} declined the request.")));
        }
        if kind.starts_with("response.function_call_arguments.") {
            return Err(settings_error(&format!(
                "{label} returned an unsupported tool call."
            )));
        }
        if kind == "response.output_item.added" || kind == "response.output_item.done" {
            let inner = item
                .get("item")
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            output_item_text(inner, label)?;
        }
        if kind == "response.content_part.added" || kind == "response.content_part.done" {
            let part = item
                .get("part")
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            let part = part
                .as_object()
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            if part.get("type").and_then(Value::as_str) == Some("refusal") {
                return Err(settings_error(&format!("{label} declined the request.")));
            }
        }
        if kind == "response.output_text.delta" {
            if completed {
                return Err(settings_error("Invalid LLM response."));
            }
            let delta = item
                .get("delta")
                .and_then(Value::as_str)
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            text.push_str(delta);
            if let Some(callback) = on_text.as_deref_mut() {
                let delta = delta.to_string();
                callback(&delta);
            }
        } else if kind == "response.completed" {
            let result = item
                .get("response")
                .and_then(Value::as_object)
                .ok_or_else(|| settings_error("Invalid LLM response."))?;
            if result.get("status").and_then(Value::as_str) != Some("completed") {
                return Err(settings_error(&format!(
                    "{label} response did not complete. Try again."
                )));
            }
            if let Some(output) = result.get("output") {
                let output = output
                    .as_array()
                    .ok_or_else(|| settings_error("Invalid LLM response."))?;
                let final_text = output
                    .iter()
                    .map(|entry| output_item_text(entry, label))
                    .collect::<Result<Vec<String>, _>>()?
                    .join("");
                if !output.is_empty() && !text.is_empty() && final_text != text {
                    return Err(settings_error(&format!(
                        "{label} returned inconsistent response text."
                    )));
                }
                if text.is_empty() && !final_text.is_empty() {
                    text = final_text.clone();
                    if let Some(callback) = on_text.as_deref_mut() {
                        callback(&final_text);
                    }
                }
            }
            completed = true;
            return Ok(true);
        }
        let _ = input;
        Ok(false)
    };
    consume_sse_body(
        body,
        status,
        content_type,
        require_content_type,
        cancelled,
        &mut handler,
    )?;
    check_request_abort(cancelled)?;
    if !completed {
        return Err(settings_error(&format!(
            "{label} response ended before completion. Try again."
        )));
    }
    if text.trim().is_empty() {
        return Err(settings_error(&format!(
            "{label} returned no text. Try again."
        )));
    }
    Ok(text)
}

/// `requestOpenAiResponses` (`api.ts`) at an explicit endpoint (single-turn wrapper).
pub fn request_openai_responses_at(
    input: &TransportRequest,
    api_key: &str,
    url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_openai_responses_at_with_history(input, &[], api_key, url, cancelled, on_text)
}

/// Multi-turn OpenAI Responses request at an explicit endpoint.
pub fn request_openai_responses_at_with_history(
    input: &TransportRequest,
    history: &[LlmTurn],
    api_key: &str,
    url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    check_request_abort(cancelled)?;
    let mut payload_map = serde_json::Map::new();
    payload_map.insert("model".to_string(), Value::String(input.model.clone()));
    payload_map.insert(
        "instructions".to_string(),
        Value::String(input.instructions.clone()),
    );
    payload_map.insert(
        "input".to_string(),
        build_responses_input(history, &input.prompt),
    );
    payload_map.insert("store".to_string(), Value::Bool(false));
    payload_map.insert("stream".to_string(), Value::Bool(true));
    if let Some(session_id) = &input.session_id {
        payload_map.insert(
            "prompt_cache_key".to_string(),
            Value::String(session_id.clone()),
        );
    }
    if let Some(effort) = &input.reasoning_effort {
        payload_map.insert(
            "reasoning".to_string(),
            serde_json::json!({"effort": effort}),
        );
    }
    let payload = serde_json::to_string(&Value::Object(payload_map))
        .map_err(|_| settings_error("Invalid LLM response."))?;
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {api_key}")),
        ("content-type".to_string(), "application/json".to_string()),
        ("accept".to_string(), "text/event-stream".to_string()),
    ];
    let response = fetch_llm_response(
        url,
        "POST",
        &headers,
        payload.as_bytes(),
        cancelled,
        Duration::from_secs(120),
    )?;
    if !response.ok() {
        cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    read_responses(
        input,
        &response.body,
        response.status,
        response.content_type().as_deref(),
        "OpenAI API",
        true,
        cancelled,
        on_text,
    )
}

/// Production endpoint (`api.ts`). Plaintext builds report the named
/// TLS remainder for this `https://` default; tests use the explicit
/// `http://` loopback endpoint above.
pub fn request_openai_responses(
    input: &TransportRequest,
    api_key: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_openai_responses_with_history(input, &[], api_key, cancelled, on_text)
}

/// Multi-turn production OpenAI Responses request.
pub fn request_openai_responses_with_history(
    input: &TransportRequest,
    history: &[LlmTurn],
    api_key: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_openai_responses_at_with_history(
        input,
        history,
        api_key,
        "https://api.openai.com/v1/responses",
        cancelled,
        on_text,
    )
}

// ---------------------------------------------------------------------------
// codex.ts + models.ts: Codex Responses and model discovery.
// ---------------------------------------------------------------------------

/// Production Codex responses endpoint (`llm/codex.ts`).
pub const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
/// Production Codex models endpoint (minimum compat client_version 0.171.0 so newer
/// subscription models such as gpt-6.2-sol are visible).
pub const CODEX_MODELS_URL: &str =
    "https://chatgpt.com/backend-api/codex/models?client_version=0.171.0";

fn parse_semver_triple(raw: &str) -> Option<(u32, u32, u32)> {
    for token in raw.split_whitespace() {
        let trimmed = token.trim_start_matches('v');
        let mut parts = trimmed.split('.');
        let (Some(a), Some(b), Some(c)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let c_digits: String = c.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let (Ok(maj), Ok(min), Ok(pat)) =
            (a.parse::<u32>(), b.parse::<u32>(), c_digits.parse::<u32>())
        {
            return Some((maj, min, pat));
        }
    }
    None
}

/// Resolve the Codex models URL, automatically adopting a newer installed `codex --version`
/// (cached once per process) while keeping `0.171.0` as the floor.
pub fn codex_models_url() -> String {
    static URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        const FLOOR: (u32, u32, u32) = (0, 171, 0);
        let detected = std::process::Command::new("codex")
            .arg("--version")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| parse_semver_triple(&s));
        let (maj, min, pat) = match detected {
            Some(v) if v > FLOOR => v,
            _ => FLOOR,
        };
        format!("https://chatgpt.com/backend-api/codex/models?client_version={maj}.{min}.{pat}")
    })
    .clone()
}
/// Production OpenAI models base (`llm/models.ts`).
pub const OPENAI_MODELS_BASE: &str = "https://api.openai.com/v1";
/// `modelJson` size cap (`llm/models.ts`).
pub const MODEL_LIST_LIMIT: usize = 4_194_304;

fn base64url_decode(segment: &str) -> Result<Vec<u8>, ()> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some((byte - b'A') as u32),
            b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    }
    if segment.is_empty() || !segment.bytes().all(|b| value(b).is_some()) {
        return Err(());
    }
    let mut out = Vec::new();
    let bytes = segment.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let chunk = &bytes[index..usize::min(index + 4, bytes.len())];
        if chunk.len() == 1 {
            return Err(());
        }
        let mut accumulator: u32 = 0;
        for byte in chunk {
            accumulator = (accumulator << 6) | value(*byte).unwrap();
        }
        let bits = chunk.len() * 6;
        let bytes_out = bits / 8;
        for take in 0..bytes_out {
            let shift = bits - 8 * (take + 1);
            out.push((accumulator >> shift) as u8);
        }
        index += chunk.len();
    }
    Ok(out)
}

/// `subscriptionAccountId` (`llm/codex.ts`): JWT payload
/// `https://api.openai.com/auth.chatgpt_account_id`.
pub fn subscription_account_id(token: &str) -> Result<String, LlmError> {
    let error = || {
        settings_error("Subscription credential has no valid ChatGPT account ID. Sign in again.")
    };
    let payload = token.split('.').nth(1).ok_or_else(error)?;
    if !payload
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || payload.is_empty()
    {
        return Err(error());
    }
    let bytes = base64url_decode(payload).map_err(|_| error())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| error())?;
    let auth = value
        .get("https://api.openai.com/auth")
        .and_then(|item| item.as_object())
        .ok_or_else(error)?;
    let id = auth
        .get("chatgpt_account_id")
        .and_then(|item| item.as_str())
        .ok_or_else(error)?;
    if id.trim().is_empty() || id.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(error());
    }
    Ok(id.to_string())
}

fn codex_model_name(model: &str) -> String {
    model
        .strip_prefix("openai:")
        .or_else(|| model.strip_prefix("openai/"))
        .unwrap_or(model)
        .to_string()
}

fn codex_user_agent() -> String {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| "0".to_string());
    format!("pi ({os} {release}; {arch})")
}

static SESSION_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn generated_session_id() -> String {
    let mut bytes = [0u8; 16];
    let mut filled = false;
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        filled = file.read_exact(&mut bytes).is_ok();
    }
    if !filled {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|span| span.as_nanos() as u64)
            .unwrap_or(0);
        let counter = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let seed =
            nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ counter;
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = ((seed >> ((index % 8) * 8))
                ^ (index as u64).wrapping_mul(0x85eb_ca6b)
                ^ counter) as u8;
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn session_id_of(input: &TransportRequest) -> String {
    input
        .session_id
        .clone()
        .unwrap_or_else(generated_session_id)
}

/// `promptCacheKey` (`llm/codex.ts`): stable per-model cache key.
pub fn prompt_cache_key(model: &str) -> String {
    let stripped = model
        .strip_prefix("openai:")
        .or_else(|| model.strip_prefix("openai/"))
        .unwrap_or(model);
    // Local SHA-256 hex (avoids a new dependency for one call site).
    fn sha256_hex(data: &[u8]) -> String {
        let mut hash: [u32; 8] = [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ];
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let bit_len = (data.len() as u64) * 8;
        let mut message = data.to_vec();
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend_from_slice(&bit_len.to_be_bytes());
        for block in message.as_chunks::<64>().0 {
            let mut schedule = [0u32; 64];
            for (index, word) in schedule.iter_mut().enumerate().take(16) {
                *word = u32::from_be_bytes(block[index * 4..index * 4 + 4].try_into().unwrap());
            }
            for index in 16..64 {
                let s0 = schedule[index - 15].rotate_right(7)
                    ^ schedule[index - 15].rotate_right(18)
                    ^ (schedule[index - 15] >> 3);
                let s1 = schedule[index - 2].rotate_right(17)
                    ^ schedule[index - 2].rotate_right(19)
                    ^ (schedule[index - 2] >> 10);
                schedule[index] = schedule[index - 16]
                    .wrapping_add(s0)
                    .wrapping_add(schedule[index - 7])
                    .wrapping_add(s1);
            }
            let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) = (
                hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7],
            );
            for index in 0..64 {
                let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let choose = (e & f) ^ ((!e) & g);
                let temp1 = h
                    .wrapping_add(sum1)
                    .wrapping_add(choose)
                    .wrapping_add(K[index])
                    .wrapping_add(schedule[index]);
                let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let majority = (a & b) ^ (a & c) ^ (b & c);
                let temp2 = sum0.wrapping_add(majority);
                h = g;
                g = f;
                f = e;
                e = d.wrapping_add(temp1);
                d = c;
                c = b;
                b = a;
                a = temp1.wrapping_add(temp2);
            }
            hash[0] = hash[0].wrapping_add(a);
            hash[1] = hash[1].wrapping_add(b);
            hash[2] = hash[2].wrapping_add(c);
            hash[3] = hash[3].wrapping_add(d);
            hash[4] = hash[4].wrapping_add(e);
            hash[5] = hash[5].wrapping_add(f);
            hash[6] = hash[6].wrapping_add(g);
            hash[7] = hash[7].wrapping_add(h);
        }
        let mut out = String::new();
        for word in hash {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }
    sha256_hex(format!("quake-typescript:{stripped}").as_bytes())
}

/// `requestCodex` (`llm/codex.ts`) at an explicit endpoint (single-turn wrapper).
pub fn request_codex_at(
    input: &TransportRequest,
    access_token: &str,
    url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_codex_at_with_history(input, &[], access_token, url, cancelled, on_text)
}

/// Multi-turn Codex Responses request at an explicit endpoint.
pub fn request_codex_at_with_history(
    input: &TransportRequest,
    history: &[LlmTurn],
    access_token: &str,
    url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    check_request_abort(cancelled)?;
    let account_id = subscription_account_id(access_token)?;
    let session = session_id_of(input);
    let model = codex_model_name(&input.model);
    let instructions = if input.instructions.trim().is_empty() {
        "You are a helpful assistant.".to_string()
    } else {
        input.instructions.trim().to_string()
    };
    let mut body = serde_json::Map::new();
    body.insert("model".to_string(), Value::String(model.clone()));
    body.insert("store".to_string(), Value::Bool(false));
    body.insert("stream".to_string(), Value::Bool(true));
    body.insert("instructions".to_string(), Value::String(instructions));
    body.insert(
        "input".to_string(),
        build_responses_input(history, &input.prompt),
    );
    if let Some(effort) = &input.reasoning_effort {
        body.insert(
            "reasoning".to_string(),
            serde_json::json!({"effort": effort}),
        );
    }
    body.insert("text".to_string(), serde_json::json!({"verbosity": "low"}));
    body.insert(
        "prompt_cache_key".to_string(),
        Value::String(prompt_cache_key(&model)),
    );
    let payload = serde_json::to_string(&Value::Object(body))
        .map_err(|_| settings_error("Invalid LLM response."))?;
    let headers = vec![
        (
            "authorization".to_string(),
            format!("Bearer {access_token}"),
        ),
        ("chatgpt-account-id".to_string(), account_id),
        ("originator".to_string(), "pi".to_string()),
        (
            "OpenAI-Beta".to_string(),
            "responses=experimental".to_string(),
        ),
        ("accept".to_string(), "text/event-stream".to_string()),
        ("content-type".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), codex_user_agent()),
        ("session_id".to_string(), session),
    ];
    let response = fetch_llm_response(
        url,
        "POST",
        &headers,
        payload.as_bytes(),
        cancelled,
        Duration::from_secs(120),
    )?;
    if !response.ok() {
        cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    read_responses(
        input,
        &response.body,
        response.status,
        response.content_type().as_deref(),
        "Subscription",
        false,
        cancelled,
        on_text,
    )
}

/// Production `requestCodex` (single-turn wrapper).
pub fn request_codex(
    input: &TransportRequest,
    access_token: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_codex_with_history(input, &[], access_token, cancelled, on_text)
}

/// Multi-turn production Codex Responses request.
pub fn request_codex_with_history(
    input: &TransportRequest,
    history: &[LlmTurn],
    access_token: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_codex_at_with_history(
        input,
        history,
        access_token,
        CODEX_RESPONSES_URL,
        cancelled,
        on_text,
    )
}

fn model_body(response: &LlmHttpResponse, cancelled: &AtomicBool) -> Result<Value, LlmError> {
    check_request_abort(cancelled)?;
    if response.body.len() > MODEL_LIST_LIMIT {
        return Err(settings_error(
            "The service model list exceeded the size limit.",
        ));
    }
    if response.body.is_empty() {
        return Err(settings_error(
            "The service returned an empty model list response.",
        ));
    }
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|_| settings_error("The service returned an invalid model list response."))?;
    check_request_abort(cancelled)?;
    Ok(value)
}

fn model_id(text: &Value) -> Result<String, LlmError> {
    let text = text
        .as_str()
        .ok_or_else(|| settings_error("The service returned invalid model metadata."))?;
    if text.trim().is_empty() || text.len() > 256 || text.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(settings_error(
            "The service returned invalid model metadata.",
        ));
    }
    Ok(text.trim().to_string())
}

fn json_reasoning_effort(value: Option<&Value>) -> Result<Option<String>, LlmError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty()
                || trimmed.len() > 256
                || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
            {
                return Err(settings_error(
                    "The service returned invalid model metadata.",
                ));
            }
            if trimmed.len() > 64 {
                return Err(settings_error("Invalid reasoning effort."));
            }
            if !trimmed
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            {
                return Err(settings_error("Invalid reasoning effort."));
            }
            let first = trimmed.as_bytes().first().copied().unwrap_or(b'!');
            if !first.is_ascii_lowercase() {
                return Err(settings_error("Invalid reasoning effort."));
            }
            Ok(Some(trimmed.to_string()))
        }
        Some(_) => Err(settings_error("Invalid reasoning effort.")),
    }
}

/// `parseApiModels` over the raw `data` list.
pub fn parse_api_models_value(
    value: &Value,
    openai: bool,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    use crate::llm_session::{api_model, LlmModel};
    let data = value
        .get("data")
        .and_then(|item| item.as_array())
        .ok_or_else(|| settings_error("The service returned an invalid model list."))?;
    let mut models: Vec<LlmModel> = Vec::new();
    for item in data {
        let id = model_id(item.get("id").unwrap_or(&Value::Null))?;
        if openai {
            // NON_CHAT filter (`models.ts`).
            let lower = id.to_ascii_lowercase();
            let non_chat = [
                "embedding",
                "whisper",
                "tts",
                "dall-e",
                "davinci",
                "babbage",
                "moderation",
                "text-search",
                "similarity",
                "transcribe",
                "speech",
                "realtime",
                "image",
            ]
            .iter()
            .any(|marker| lower.contains(marker))
                || lower.starts_with("ada");
            if non_chat {
                continue;
            }
            let model = api_model(&id);
            if let Some(existing) = models.iter_mut().find(|existing| existing.id == model.id) {
                *existing = model;
            } else {
                models.push(model);
            }
        } else {
            let model = LlmModel {
                id: id.clone(),
                name: id.clone(),
                reasoning_efforts: Vec::new(),
                default_reasoning_effort: None,
                recommended: false,
            };
            if let Some(existing) = models.iter_mut().find(|existing| existing.id == model.id) {
                *existing = model;
            } else {
                models.push(model);
            }
        }
    }
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

/// `parseCodexModels` over the raw `models` list.
pub fn parse_codex_models_value(
    value: &Value,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    use crate::llm_session::LlmModel;
    let list = value
        .get("models")
        .and_then(|item| item.as_array())
        .ok_or_else(|| {
            settings_error("The subscription service returned an invalid model list.")
        })?;
    let mut prioritized: Vec<(f64, LlmModel)> = Vec::new();
    for item in list {
        let record = item.as_object().ok_or_else(|| {
            settings_error("The subscription service returned an invalid model list.")
        })?;
        if record.get("visibility").and_then(|item| item.as_str()) != Some("list") {
            continue;
        }
        let slug = model_id(record.get("slug").unwrap_or(&Value::Null))?;
        let levels = record
            .get("supported_reasoning_levels")
            .and_then(|item| item.as_array())
            .ok_or_else(|| {
                settings_error("The subscription service returned invalid reasoning choices.")
            })?;
        let mut efforts: Vec<String> = Vec::new();
        for level in levels {
            let effort = json_reasoning_effort(level.get("effort"))?.ok_or_else(|| {
                settings_error("The subscription service returned invalid reasoning choices.")
            })?;
            if !efforts.contains(&effort) {
                efforts.push(effort);
            }
        }
        let default_effort = json_reasoning_effort(record.get("default_reasoning_level"))?;
        let priority = record
            .get("priority")
            .and_then(|item| item.as_f64())
            .filter(|number| number.is_finite())
            .ok_or_else(|| {
                settings_error("The subscription service returned invalid model priority metadata.")
            })?;
        let display = match record.get("display_name") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(model_id(&Value::String(text.clone()))?),
            Some(_) => {
                return Err(settings_error(
                    "The subscription service returned an invalid model list.",
                ))
            }
        };
        let is_default = record
            .get("is_default")
            .and_then(|item| item.as_bool())
            .unwrap_or(false);
        let model = LlmModel {
            id: slug.clone(),
            name: display.clone().unwrap_or_else(|| slug.clone()),
            reasoning_efforts: efforts.clone(),
            default_reasoning_effort: default_effort
                .clone()
                .filter(|default| efforts.contains(default)),
            recommended: is_default,
        };
        prioritized.push((priority, model));
    }
    prioritized.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut ordered: Vec<LlmModel> = Vec::new();
    for (_, model) in prioritized {
        if let Some(existing) = ordered.iter_mut().find(|existing| existing.id == model.id) {
            *existing = model;
        } else {
            ordered.push(model);
        }
    }
    let first = ordered.first().map(|model| model.id.clone());
    for model in &mut ordered {
        model.recommended = first.as_ref() == Some(&model.id);
    }
    Ok(ordered)
}

/// `discoverApiModels` at an explicit base URL (TcpStream transport).
pub fn discover_api_models_at(
    base_url: &str,
    api_key: &str,
    openai: bool,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    check_request_abort(cancelled)?;
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {api_key}")),
        ("accept".to_string(), "application/json".to_string()),
    ];
    let response = fetch_llm_response(
        &url,
        "GET",
        &headers,
        &[],
        cancelled,
        Duration::from_secs(30),
    )?;
    if !response.ok() {
        cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    parse_api_models_value(&model_body(&response, cancelled)?, openai)
}

/// Production `discoverApiModels` (TLS remainder in plaintext builds).
pub fn discover_api_models(
    api_key: &str,
    path: &str,
    openai: bool,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    let base = if path.is_empty() {
        OPENAI_MODELS_BASE
    } else {
        path
    };
    discover_api_models_at(base, api_key, openai, cancelled)
}

/// `discoverCodexModels` at an explicit URL (TcpStream transport).
pub fn discover_codex_models_at(
    access_token: &str,
    url: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    check_request_abort(cancelled)?;
    let account_id = subscription_account_id(access_token)?;
    let headers = vec![
        (
            "authorization".to_string(),
            format!("Bearer {access_token}"),
        ),
        ("chatgpt-account-id".to_string(), account_id),
        ("originator".to_string(), "pi".to_string()),
        ("accept".to_string(), "application/json".to_string()),
    ];
    let response = fetch_llm_response(
        url,
        "GET",
        &headers,
        &[],
        cancelled,
        Duration::from_secs(30),
    )?;
    if !response.ok() {
        cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    parse_codex_models_value(&model_body(&response, cancelled)?)
}

/// Production `discoverCodexModels` (uses `codex_models_url()` so newer models like gpt-6.2-sol are listed).
pub fn discover_codex_models(
    access_token: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::llm_session::LlmModel>, LlmError> {
    let url = codex_models_url();
    discover_codex_models_at(access_token, &url, cancelled)
}

// ---------------------------------------------------------------------------
// auth.ts / auth-worker.ts: subscription loopback

/// `CLIENT_ID` in `src/llm/auth.ts`.
pub const OAUTH_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
/// Production OAuth authorize URL (`src/llm/auth.ts`).
pub const OAUTH_AUTHORIZE_URL: &str = "https://auth.openai.com/oauth/authorize";
/// Production OAuth token URL (`src/llm/auth.ts`).
pub const OAUTH_TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
/// `callbackPort ?? 1455` in `loginSubscription` (`auth.ts`).
pub const OAUTH_CALLBACK_PORT_DEFAULT: u16 = 1455;
/// `callbackTimeoutMs ?? 180_000` in `loginSubscription` (`auth.ts`).
pub const OAUTH_CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);
/// `fetchTimeoutMs ?? 30_000` in `tokenRequest` (`auth.ts`).
pub const OAUTH_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// `SubscriptionCredential` in `src/llm/auth.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SubscriptionCredential {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_at: f64,
    pub scopes: Vec<String>,
}

fn nonempty_field(value: &Value) -> Result<String, LlmError> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| settings_error("Invalid subscription credential."))
}

/// `parseSubscription` (`auth.ts`).
pub fn parse_subscription(value: &Value) -> Result<SubscriptionCredential, LlmError> {
    let item = llm_record(value)?;
    let expires_at = item
        .get("expiresAt")
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
        .ok_or_else(|| settings_error("Invalid subscription credential."))?;
    let scopes = item
        .get("scopes")
        .and_then(Value::as_array)
        .ok_or_else(|| settings_error("Invalid subscription credential."))?;
    let scopes = scopes
        .iter()
        .map(nonempty_field)
        .collect::<Result<Vec<String>, _>>()?;
    Ok(SubscriptionCredential {
        access_token: nonempty_field(
            item.get("accessToken")
                .ok_or_else(|| settings_error("Invalid subscription credential."))?,
        )?,
        refresh_token: nonempty_field(
            item.get("refreshToken")
                .ok_or_else(|| settings_error("Invalid subscription credential."))?,
        )?,
        token_type: nonempty_field(
            item.get("tokenType")
                .ok_or_else(|| settings_error("Invalid subscription credential."))?,
        )?,
        expires_at,
        scopes,
    })
}

/// `cancelled` / `checkAbort` (`auth.ts`).
pub fn oauth_cancelled() -> LlmError {
    settings_error("Subscription sign-in cancelled.")
}

pub fn check_oauth_abort(cancelled: &AtomicBool) -> Result<(), LlmError> {
    if cancelled.load(Ordering::SeqCst) {
        Err(oauth_cancelled())
    } else {
        Ok(())
    }
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Authorize URL with the `loginSubscription` query shape (`auth.ts`).
pub fn build_authorize_url(
    authorize_url: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let separator = if authorize_url.contains('?') {
        '&'
    } else {
        '?'
    };
    let mut url = format!("{authorize_url}{separator}");
    let params: &[(&str, &str)] = &[
        ("response_type", "code"),
        ("client_id", OAUTH_CLIENT_ID),
        ("redirect_uri", redirect_uri),
        ("scope", "openid profile email offline_access"),
        ("state", state),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("id_token_add_organizations", "true"),
        ("codex_cli_simplified_flow", "true"),
        ("originator", "pi"),
    ];
    for (index, (key, value)) in params.iter().enumerate() {
        if index > 0 {
            url.push('&');
        }
        url.push_str(&percent_encode(key));
        url.push('=');
        url.push_str(&percent_encode(value));
    }
    url
}

fn base64url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 63] as char);
        }
    }
    out
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut hash: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (index, word) in schedule.iter_mut().enumerate().take(16) {
            *word = u32::from_be_bytes(block[index * 4..index * 4 + 4].try_into().unwrap());
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) = (
            hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7],
        );
        for index in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choose = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(sum1)
                .wrapping_add(choose)
                .wrapping_add(K[index])
                .wrapping_add(schedule[index]);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = sum0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        hash[0] = hash[0].wrapping_add(a);
        hash[1] = hash[1].wrapping_add(b);
        hash[2] = hash[2].wrapping_add(c);
        hash[3] = hash[3].wrapping_add(d);
        hash[4] = hash[4].wrapping_add(e);
        hash[5] = hash[5].wrapping_add(f);
        hash[6] = hash[6].wrapping_add(g);
        hash[7] = hash[7].wrapping_add(h);
    }
    let mut digest = [0u8; 32];
    for (index, word) in hash.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

/// `code_challenge` (`auth.ts`): base64url(SHA-256(verifier)).
pub fn pkce_challenge(verifier: &str) -> String {
    base64url_encode(&sha256(verifier.as_bytes()))
}

fn random_base64url(bytes: usize) -> Result<String, LlmError> {
    let mut buffer = vec![0u8; bytes];
    let read = match std::fs::File::open("/dev/urandom") {
        Ok(mut file) => file.read(&mut buffer),
        Err(_) => Err(std::io::Error::other("urandom unavailable")),
    };
    match read {
        Ok(_) => Ok(base64url_encode(&buffer)),
        Err(_) => {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            for (index, byte) in buffer.iter_mut().enumerate() {
                *byte = ((seed >> (index % 8 * 8)) ^ (std::process::id() as u128) ^ index as u128)
                    as u8;
            }
            if std::fs::File::open("/dev/urandom").is_err() {
                return Err(settings_error("Subscription sign-in failed."));
            }
            Ok(base64url_encode(&buffer))
        }
    }
}

/// Loopback callback outcome (`auth-worker.ts`): `code` ends the flow,
/// `denied` rejects it, and a state mismatch is answered with 400
/// while still waiting for the real callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackOutcome {
    Code(String),
    Denied,
}

/// `Bun.serve` loopback listener (`auth-worker.ts`) over `TcpListener`
/// on `127.0.0.1`. The listener stays bound until the code arrives or
/// the timeout/cancel fires.
pub struct LoopbackListener {
    listener: TcpListener,
    expected_state: String,
    port: u16,
}

impl LoopbackListener {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn expected_state(&self) -> &str {
        &self.expected_state
    }
}

fn listen_failure() -> LlmError {
    settings_error("Could not open the local sign-in callback. Close other sign-in windows or applications using port 1455, then retry.")
}

/// Bind the `127.0.0.1` callback listener. A `port` of `0` picks an
/// ephemeral port (tests); production callers pass `1455`.
pub fn bind_loopback_listener(
    port: u16,
    expected_state: &str,
) -> Result<LoopbackListener, LlmError> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|_| listen_failure())?;
    let bound = listener.local_addr().map_err(|_| listen_failure())?.port();
    listener
        .set_nonblocking(true)
        .map_err(|_| listen_failure())?;
    Ok(LoopbackListener {
        listener,
        expected_state: expected_state.to_string(),
        port: bound,
    })
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((key, value)) = pair.split_once('=') {
            if percent_decode(key) == name {
                return Some(percent_decode(value));
            }
        }
    }
    None
}

fn write_plain_response(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Accept callbacks until the real one arrives (worker semantics:
/// wrong path 404, wrong method 405, state mismatch 400-continue,
/// denied ends, code ends). Returns `Ok(())` with the outcome sent on
/// `tx`, or the timeout/cancel error.
pub fn wait_for_callback(
    server: &LoopbackListener,
    timeout: Duration,
    cancelled: &AtomicBool,
    tx: mpsc::Sender<CallbackOutcome>,
) -> Result<(), LlmError> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        check_oauth_abort(cancelled)?;
        if std::time::Instant::now() >= deadline {
            return Err(settings_error("Subscription sign-in timed out."));
        }
        let accepted = server.listener.accept();
        let (mut stream, _) = match accepted {
            Ok((stream, _)) => (stream, ()),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(_) => return Err(settings_error("Subscription sign-in failed.")),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_nonblocking(false);
        let mut buffered = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => buffered.extend_from_slice(&chunk[..count]),
                Err(_) => break,
            }
            if buffered.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
            if buffered.len() > 8192 {
                break;
            }
        }
        let head = String::from_utf8_lossy(&buffered).into_owned();
        let mut lines = head.lines();
        let request_line = lines.next().unwrap_or("").to_string();
        let mut request_parts = request_line.split_whitespace();
        let method = request_parts.next().unwrap_or("GET");
        let target = request_parts.next().unwrap_or("");
        let (path, query) = match target.split_once('?') {
            Some((path, query)) => (path, query),
            None => (target, ""),
        };
        if path != "/auth/callback" {
            write_plain_response(&mut stream, 404, "Not Found", "Not found");
            continue;
        }
        if method != "GET" {
            write_plain_response(&mut stream, 405, "Method Not Allowed", "Method not allowed");
            continue;
        }
        if query_param(query, "state").as_deref() != Some(server.expected_state.as_str()) {
            write_plain_response(
                &mut stream,
                400,
                "Bad Request",
                "Sign-in failed. State mismatch.",
            );
            continue;
        }
        if query.contains("error=")
            || query_param(query, "code")
                .map(|code| code.is_empty())
                .unwrap_or(true)
        {
            write_plain_response(
                &mut stream,
                400,
                "Bad Request",
                "Sign-in was not authorized.",
            );
            let _ = tx.send(CallbackOutcome::Denied);
            return Ok(());
        }
        let code = query_param(query, "code").unwrap_or_default();
        write_plain_response(
            &mut stream,
            200,
            "OK",
            "Authorization received. You can return to the game.",
        );
        let _ = tx.send(CallbackOutcome::Code(code));
        return Ok(());
    }
}

fn form_encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn parse_token_response(
    value: &Value,
    previous: Option<&SubscriptionCredential>,
    now_ms: f64,
) -> Result<SubscriptionCredential, LlmError> {
    let item = llm_record(value)?;
    let expires = item
        .get("expires_in")
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && *number > 0.0);
    let Some(expires) = expires else {
        return Err(settings_error("Invalid subscription token response."));
    };
    let expires_at = now_ms + expires * 1000.0;
    if !expires_at.is_finite() {
        return Err(settings_error("Invalid subscription token response."));
    }
    let access = nonempty_field(
        item.get("access_token")
            .ok_or_else(|| settings_error("Invalid subscription token response."))?,
    )?;
    let refresh = match item.get("refresh_token") {
        None if previous.is_some() => previous.expect("previous is present").refresh_token.clone(),
        value => nonempty_field(
            value.ok_or_else(|| settings_error("Invalid subscription token response."))?,
        )?,
    };
    let token_type = match item.get("token_type") {
        None => "Bearer".to_string(),
        value => nonempty_field(
            value.ok_or_else(|| settings_error("Invalid subscription token response."))?,
        )?,
    };
    let scopes = match item.get("scope") {
        Some(Value::String(scope)) => scope
            .split_whitespace()
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect(),
        _ => previous
            .map(|previous| previous.scopes.clone())
            .unwrap_or_default(),
    };
    Ok(SubscriptionCredential {
        access_token: access,
        refresh_token: refresh,
        token_type,
        expires_at,
        scopes,
    })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// `tokenRequest` (`auth.ts`): form-encoded POST over the plaintext
/// transport. The production `https://` token URL is the named TLS
/// remainder; tests point it at `http://` loopback.
pub fn token_request(
    token_url: &str,
    fields: &[(&str, &str)],
    previous: Option<&SubscriptionCredential>,
    cancelled: &AtomicBool,
) -> Result<SubscriptionCredential, LlmError> {
    check_oauth_abort(cancelled)?;
    let form = form_encode(fields);
    let headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let response = match fetch_llm_response(
        token_url,
        "POST",
        &headers,
        form.as_bytes(),
        cancelled,
        OAUTH_FETCH_TIMEOUT,
    ) {
        Ok(response) => response,
        Err(error) if error.is_cancelled() => return Err(oauth_cancelled()),
        Err(error) if error.text().contains("TLS is unavailable") => return Err(error),
        Err(_) => {
            return Err(settings_error(
                "Subscription token request failed. Try signing in again.",
            ))
        }
    };
    if !response.ok() {
        return Err(settings_error("Subscription token request failed."));
    }
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|_| settings_error("Subscription token request failed. Try signing in again."))?;
    parse_token_response(&value, previous, now_ms())
}

/// `refreshSubscription` (`auth.ts`).
pub fn refresh_subscription(
    token_url: &str,
    credential: &SubscriptionCredential,
    cancelled: &AtomicBool,
) -> Result<SubscriptionCredential, LlmError> {
    token_request(
        token_url,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", OAUTH_CLIENT_ID),
            ("refresh_token", credential.refresh_token.as_str()),
        ],
        Some(credential),
        cancelled,
    )
}

/// `loginSubscription` skeleton (`auth.ts`): bind the loopback
/// listener, open the browser through the caller's hook, wait for the
/// code, then exchange it. Opening the browser in a real window and
/// reaching the production `https://` token endpoint are the named
/// remainders (caller-provided browser; TLS remainder above).
pub fn login_subscription(
    authorize_url: &str,
    token_url: &str,
    callback_port: u16,
    callback_timeout: Duration,
    cancelled: &AtomicBool,
    open_browser: &mut dyn FnMut(&str) -> Result<(), LlmError>,
) -> Result<SubscriptionCredential, LlmError> {
    check_oauth_abort(cancelled)?;
    let state = random_base64url(32)?;
    let verifier = random_base64url(32)?;
    let server = bind_loopback_listener(callback_port, &state)?;
    let redirect = format!("http://localhost:{}/auth/callback", server.port());
    let url = build_authorize_url(authorize_url, &redirect, &state, &pkce_challenge(&verifier));
    open_browser(&url)?;
    let (tx, rx) = mpsc::channel();
    // The channel is pre-filled even if the browser has already
    // redirected before we start accepting; the buffered outcome is
    // in `rx` through `wait_for_callback`'s send.
    let waited = wait_for_callback(&server, callback_timeout, cancelled, tx);
    waited?;
    let outcome = rx
        .recv_timeout(callback_timeout)
        .map_err(|_| settings_error("Subscription sign-in timed out. Try again."))?;
    let code = match outcome {
        CallbackOutcome::Code(code) => code,
        CallbackOutcome::Denied => {
            return Err(settings_error("Subscription sign-in was not authorized."))
        }
    };
    check_oauth_abort(cancelled)?;
    token_request(
        token_url,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", OAUTH_CLIENT_ID),
            ("redirect_uri", redirect.as_str()),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
        ],
        None,
        cancelled,
    )
}
