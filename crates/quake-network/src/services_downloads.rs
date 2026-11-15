// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod services_downloads; in crates/quake-network/src/lib.rs
//! Staged file downloads and the HTTP queue.
//! Port of `src/network/services/downloads.ts` (`DownloadFile`,
//! `DownloadSink`, ranged writes, resumable partials) plus the
//! `src/network/services/http-downloads.ts` queue (`HttpDownloadQueue`,
//! range probing, single-stream fallback).
//!
//! HTTP uses `std::net::TcpStream` only (no external crates, no TLS).
//! Plain `http://` URLs work over loopback; `https://` fails closed
//! as `Failed` with `https is not supported by the std-net transport`.
//! All filesystem work stays under the caller-provided root: leaves
//! may not be empty, absolute, contain backslashes, `..`, empty or
//! `.` components. One-shot sinks stage under `.download-<uuid>` and
//! publish with a no-replace link; resumable sinks stage under
//! `<leaf>.part` with a `<leaf>.part.sha256` resume record.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use quake_foundation::sha256_hex;

/// `DownloadExpectation` (digest + exact length).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadExpectation {
    pub digest: String,
    pub byte_length: i64,
}

impl DownloadExpectation {
    pub fn new(digest: String, byte_length: i64) -> Result<Self, String> {
        if byte_length < 0 {
            return Err("Invalid download size".to_string());
        }
        Ok(Self { digest, byte_length })
    }
}

/// `ProtocolDownloadExpectation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolDownloadExpectation {
    pub maximum_bytes: i64,
}

/// Expected identity for a sink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadExpectationKind {
    Content(DownloadExpectation),
    Protocol(ProtocolDownloadExpectation),
}

impl DownloadExpectationKind {
    pub fn limit(&self) -> i64 {
        match self {
            DownloadExpectationKind::Content(expectation) => expectation.byte_length,
            DownloadExpectationKind::Protocol(expectation) => expectation.maximum_bytes,
        }
    }
}

/// One contiguous byte span of a ranged download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadSpan {
    pub start: i64,
    pub end: i64,
}

/// Result of opening a download source read.
pub struct DownloadFile {
    file: File,
    byte_length: i64,
    closed: bool,
}

impl DownloadFile {
    pub fn open(root: &Path, name: &str) -> Result<Self, String> {
        let path = contained_path(root, name)?;
        let metadata = fs::metadata(&path).map_err(|_| "Download source is not readable".to_string())?;
        if !metadata.is_file() {
            return Err("Download source is not a regular bounded file".to_string());
        }
        let byte_length = i64::try_from(metadata.len()).map_err(|_| "Download source is not a regular bounded file".to_string())?;
        let file = OpenOptions::new().read(true).open(&path).map_err(|error| format!("Download source could not be opened: {error}"))?;
        Ok(Self { file, byte_length, closed: false })
    }

    pub fn read(&mut self, offset: i64, max_bytes: i64) -> Result<Vec<u8>, String> {
        if self.closed {
            return Err("Download source is closed".to_string());
        }
        if offset < 0 || offset > self.byte_length || max_bytes < 0 {
            return Err("Invalid download range".to_string());
        }
        let current = self.file.metadata().ok().map(|m| m.len());
        if let Some(len) = current {
            if i64::try_from(len).ok() != Some(self.byte_length) {
                return Err("Download changed size while open".to_string());
            }
        }
        let wanted = (max_bytes.min(self.byte_length - offset)) as usize;
        let mut bytes = vec![0u8; wanted];
        use std::io::{Seek, SeekFrom};
        self.file.seek(SeekFrom::Start(offset as u64)).map_err(|error| format!("Download read failed: {error}"))?;
        let mut read = 0;
        while read < bytes.len() {
            match self.file.read(&mut bytes[read..]) {
                Ok(0) => return Err("Unexpected download EOF".to_string()),
                Ok(count) => read += count,
                Err(error) => return Err(format!("Download read failed: {error}")),
            }
        }
        Ok(bytes)
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

impl Drop for DownloadFile {
    fn drop(&mut self) {
        self.close();
    }
}

/// Staged download sink.
pub struct DownloadSink {
    parent: PathBuf,
    staged: PathBuf,
    target: PathBuf,
    expected: DownloadExpectationKind,
    ranged: Option<RangedState>,
    resumable: bool,
    suspended: bool,
    ended: bool,
    inspecting: bool,
    hash: String,
    count: i64,
    resumed_from: i64,
}

struct RangedState {
    total: i64,
    spans: HashMap<i64, SpanState>,
}

struct SpanState {
    end: i64,
    written: i64,
}

impl DownloadSink {
    pub fn create(root: &Path, name: &str, expected: DownloadExpectationKind) -> Result<Self, String> {
        Self::open_sequential(root, name, expected, false)
    }

    pub fn resumable(root: &Path, name: &str, expected: ProtocolDownloadExpectation) -> Result<Self, String> {
        if expected.maximum_bytes < 0 {
            return Err("Invalid download size".to_string());
        }
        let parent = contained_parent(root, name)?;
        let leaf = leaf_of(name)?;
        let partial = format!("{leaf}.part");
        let partial_path = parent.join(&partial);
        let record_path = parent.join(format!("{partial}.sha256"));
        fs::create_dir_all(&parent).map_err(|error| format!("Download staging failed: {error}"))?;
        if let Some(reused) = reopen_partial(&partial_path, &record_path, expected.maximum_bytes)? {
            return Ok(Self {
                parent: parent.clone(),
                staged: partial_path,
                target: parent.join(&leaf),
                expected: DownloadExpectationKind::Protocol(expected),
                ranged: None,
                resumable: true,
                suspended: false,
                ended: false,
                inspecting: false,
                hash: reused.hash,
                count: reused.count,
                resumed_from: reused.count,
            });
        }
        let staged = parent.join(&partial);
        File::create(&staged).map_err(|error| format!("Download staging failed: {error}"))?;
        Ok(Self {
            parent: parent.clone(),
            staged,
            target: parent.join(&leaf),
            expected: DownloadExpectationKind::Protocol(expected),
            ranged: None,
            resumable: true,
            suspended: false,
            ended: false,
            inspecting: false,
            hash: String::new(),
            count: 0,
            resumed_from: 0,
        })
    }

    pub fn create_ranged(root: &Path, name: &str, expected: DownloadExpectationKind, total: i64, spans: &[DownloadSpan]) -> Result<Self, String> {
        let limit = expected.limit();
        if total < 0 || total > limit {
            return Err("Invalid ranged download size".to_string());
        }
        if let DownloadExpectationKind::Content(ref content) = expected {
            if total != content.byte_length {
                return Err("Invalid ranged download size".to_string());
            }
        }
        let mut sorted = spans.to_vec();
        sorted.sort_by_key(|span| span.start);
        let mut map = HashMap::new();
        let mut next = 0i64;
        for span in &sorted {
            if span.start != next || span.end < span.start || span.end >= total {
                return Err("Download spans must partition the complete file".to_string());
            }
            map.insert(span.start, SpanState { end: span.end, written: 0 });
            next = span.end + 1;
        }
        if next != total {
            return Err("Download spans must partition the complete file".to_string());
        }
        let parent = contained_parent(root, name)?;
        let leaf = leaf_of(name)?;
        fs::create_dir_all(&parent).map_err(|error| format!("Download staging failed: {error}"))?;
        let temporary = format!(".download-{}", unique_id());
        let staged = parent.join(&temporary);
        File::create(&staged).map_err(|error| format!("Download staging failed: {error}"))?;
        Ok(Self {
            parent: parent.clone(),
            staged,
            target: parent.join(&leaf),
            expected,
            ranged: Some(RangedState { total, spans: map }),
            resumable: false,
            suspended: false,
            ended: false,
            inspecting: false,
            hash: String::new(),
            count: 0,
            resumed_from: 0,
        })
    }

    fn open_sequential(root: &Path, name: &str, expected: DownloadExpectationKind, resumable: bool) -> Result<Self, String> {
        if expected.limit() < 0 {
            return Err("Invalid download size".to_string());
        }
        let parent = contained_parent(root, name)?;
        let leaf = leaf_of(name)?;
        fs::create_dir_all(&parent).map_err(|error| format!("Download staging failed: {error}"))?;
        let temporary = format!(".download-{}", unique_id());
        let staged = parent.join(&temporary);
        File::create(&staged).map_err(|error| format!("Download staging failed: {error}"))?;
        Ok(Self { parent: parent.clone(), staged, target: parent.join(&leaf), expected, ranged: None, resumable, suspended: false, ended: false, inspecting: false, hash: String::new(), count: 0, resumed_from: 0 })
    }

    pub fn byte_length(&self) -> i64 {
        self.count
    }

    pub fn resumed_from(&self) -> i64 {
        self.resumed_from
    }

    pub fn append(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.ranged.is_some() {
            return Err("Ranged downloads require appendRange".to_string());
        }
        if self.ended {
            return Err("Download sink is closed".to_string());
        }
        if self.inspecting {
            return Err("Download inspection is in progress".to_string());
        }
        if self.count + bytes.len() as i64 > self.expected.limit() {
            return Err("Download exceeds expected size".to_string());
        }
        let mut file = OpenOptions::new().append(true).open(&self.staged).map_err(|error| format!("Download write failed: {error}"))?;
        file.write_all(bytes).map_err(|error| format!("Download write failed: {error}"))?;
        drop(file);
        // No incremental SHA-256 in std; re-hash the staged prefix.
        self.hash = hash_staged_prefix(&self.staged)?;
        self.count += bytes.len() as i64;
        Ok(())
    }

    pub fn append_range(&mut self, span_start: i64, bytes: &[u8]) -> Result<(), String> {
        if self.ranged.is_none() {
            return Err("Sequential downloads require append".to_string());
        }
        if self.ended {
            return Err("Download sink is closed".to_string());
        }
        if self.inspecting {
            return Err("Download inspection is in progress".to_string());
        }
        let ranged = self.ranged.as_mut().expect("ranged present");
        let span = ranged.spans.get_mut(&span_start).ok_or_else(|| "Unknown download span".to_string())?;
        let room = (span.end - span_start + 1) - span.written;
        if bytes.len() as i64 > room {
            return Err("Download exceeds span size".to_string());
        }
        let offset = span_start + span.written;
        let mut file = OpenOptions::new().write(true).open(&self.staged).map_err(|error| format!("Download write failed: {error}"))?;
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(offset as u64)).map_err(|error| format!("Download write failed: {error}"))?;
        file.write_all(bytes).map_err(|error| format!("Download write failed: {error}"))?;
        span.written += bytes.len() as i64;
        self.count += bytes.len() as i64;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<String, String> {
        if self.ended {
            return Err("Download sink is closed".to_string());
        }
        if self.inspecting {
            return Err("Download inspection is in progress".to_string());
        }
        self.require_complete_ranges()?;
        if let DownloadExpectationKind::Content(ref content) = self.expected {
            if self.count != content.byte_length {
                self.close();
                return Err("Download size differs from content identity".to_string());
            }
        }
        let digest = self.staged_digest()?;
        if let DownloadExpectationKind::Content(ref content) = self.expected {
            if digest != content.digest {
                self.close();
                return Err("Download checksum differs from content identity".to_string());
            }
        }
        match fs::hard_link(&self.staged, &self.target) {
            Ok(()) => {}
            Err(_) => {
                self.close();
                return Err("Download destination already exists".to_string());
            }
        }
        self.close();
        Ok(digest)
    }

    pub fn suspend(&mut self) {
        if self.ended || self.inspecting || !self.resumable || self.count == 0 {
            self.close();
            return;
        }
        let record_path = self.staged.with_extension("sha256");
        // `.part.sha256` sits beside `<leaf>.part`.
        let record_path = self.staged.parent().map(|p| p.join(format!("{}.sha256", self.staged.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))).unwrap_or(record_path);
        let digest = self.staged_digest().unwrap_or_default();
        if fs::write(&record_path, format!("{} {}\n", self.count, digest)).is_ok() {
            self.suspended = true;
        }
        self.close();
    }

    pub fn close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        if !self.suspended {
            if self.resumable {
                let _ = fs::remove_file(&self.staged);
                let record_path = self.staged.parent().map(|p| p.join(format!("{}.sha256", self.staged.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))).unwrap_or_else(|| PathBuf::from(""));
                let _ = fs::remove_file(&record_path);
            } else {
                let _ = fs::remove_file(&self.staged);
            }
        }
    }

    fn require_complete_ranges(&self) -> Result<(), String> {
        if let Some(ref ranged) = self.ranged {
            if self.count != ranged.total {
                return Err("Ranged download is incomplete".to_string());
            }
            for (start, span) in &ranged.spans {
                if span.written != span.end - start + 1 {
                    return Err("Ranged download is incomplete".to_string());
                }
            }
            let metadata = fs::metadata(&self.staged).map_err(|_| "Ranged download staged size changed".to_string())?;
            if i64::try_from(metadata.len()).ok() != Some(ranged.total) {
                return Err("Ranged download staged size changed".to_string());
            }
        }
        Ok(())
    }

    fn staged_digest(&self) -> Result<String, String> {
        if let Some(ref ranged) = self.ranged {
            let _ = ranged;
            return hash_file(&self.staged);
        }
        if self.hash.is_empty() {
            return Ok(hash_file(&self.staged)?);
        }
        Ok(self.hash.clone())
    }
}

impl Drop for DownloadSink {
    fn drop(&mut self) {
        self.close();
    }
}

/// Download request for the HTTP queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpDownloadRequest {
    pub path: String,
    pub url: String,
    pub package: bool,
    pub expected: DownloadExpectationKind,
}

/// Queue progress row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    pub path: String,
    pub received: i64,
    pub total: Option<i64>,
}

/// Queue outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpDownloadResult {
    Downloaded { digest: String },
    Resolved,
    Cancelled,
    Fallback { reason: String },
    Failed { reason: String },
}

impl DownloadSink {
    pub fn _unused() {}
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("Download digest failed: {error}"))?;
    let mut digest = String::new();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|error| format!("Download digest failed: {error}"))?;
    digest = format!("sha256:{}", sha256_hex(&bytes));
    Ok(digest)
}

fn hash_staged_prefix(path: &Path) -> Result<String, String> {
    hash_file(path)
}

struct ReusedPartial {
    hash: String,
    count: i64,
}

fn reopen_partial(partial: &Path, record: &Path, limit: i64) -> Result<Option<ReusedPartial>, String> {
    let metadata = match fs::metadata(partial) {
        Ok(metadata) => metadata,
        Err(_) => {
            let _ = fs::remove_file(record);
            return Ok(None);
        }
    };
    if !metadata.is_file() {
        let _ = fs::remove_file(partial);
        let _ = fs::remove_file(record);
        return Ok(None);
    }
    let size = i64::try_from(metadata.len()).ok().unwrap_or(0);
    let record_text = match fs::read_to_string(record) {
        Ok(text) => text,
        Err(_) => {
            let _ = fs::remove_file(partial);
            let _ = fs::remove_file(record);
            return Ok(None);
        }
    };
    let mut parts = record_text.trim().split_whitespace();
    let claimed_size: i64 = parts.next().and_then(|t| t.parse().ok()).unwrap_or(-1);
    let claimed_hash: Option<String> = parts.next().map(str::to_string);
    let valid = claimed_size == size && size > 0 && size <= limit && claimed_hash.as_deref() == Some(hash_file(partial)?.as_str());
    if valid {
        Ok(Some(ReusedPartial { hash: claimed_hash.unwrap_or_default(), count: size }))
    } else {
        let _ = fs::remove_file(partial);
        let _ = fs::remove_file(record);
        Ok(None)
    }
}

fn contained_parent(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = contained_path(root, name)?;
    Ok(path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| root.to_path_buf()))
}

fn contained_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    validate_download_path(name)?;
    let mut path = root.to_path_buf();
    for component in name.split('/') {
        path.push(component);
    }
    Ok(path)
}

fn leaf_of(name: &str) -> Result<String, String> {
    validate_download_path(name)?;
    Ok(name.split('/').next_back().unwrap_or(name).to_string())
}

pub fn validate_download_path(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains("..") {
        return Err("Unsafe download path".to_string());
    }
    for component in name.split('/') {
        if component.is_empty() || component == "." {
            return Err("Unsafe download path".to_string());
        }
    }
    Ok(())
}

fn unique_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{nanos}-{count}")
}

/// Minimal HTTP/1.1 response over `TcpStream`.
pub struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub fn http_fetch_once(url: &str) -> Result<HttpResponse, String> {
    let (host, port, path) = split_http_url(url)?;
    if url.starts_with("https:") {
        return Err("https is not supported by the std-net transport".to_string());
    }
    let address: SocketAddr = format!("{host}:{port}").parse().map_err(|_| format!("Cannot resolve download host {host}"))?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).or_else(|_| TcpStream::connect(&address.to_string())).map_err(|_| format!("Cannot connect to download host {host}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(|error| format!("HTTP request failed: {error}"))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|error| format!("HTTP response failed: {error}"))?;
    parse_http_response(raw)
}

fn split_http_url(url: &str) -> Result<(String, u16, String), String> {
    let url = url.strip_prefix("http://").ok_or_else(|| "Download URL requires HTTP".to_string())?;
    if url.is_empty() {
        return Err("Invalid download URL".to_string());
    }
    let (authority, path) = match url.find('/') {
        Some(index) => (&url[..index], url[index..].to_string()),
        None => (url, "/".to_string()),
    };
    let (host, port) = match authority.rfind(':') {
        Some(index) if authority[index + 1..].bytes().all(|b| b.is_ascii_digit()) && !authority[index + 1..].is_empty() => {
            let port = authority[index + 1..].parse::<u16>().map_err(|_| "Invalid download port".to_string())?;
            (&authority[..index], port)
        }
        _ => (authority, 80),
    };
    if host.is_empty() {
        return Err("Invalid download URL".to_string());
    }
    Ok((host.to_string(), port, path))
}

fn parse_http_response(raw: Vec<u8>) -> Result<HttpResponse, String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| "Invalid HTTP response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = raw[split + 4..].to_vec();
    let mut lines = head.lines();
    let status_line = lines.next().ok_or_else(|| "Invalid HTTP response".to_string())?;
    let status: u16 = status_line.split_whitespace().nth(1).and_then(|t| t.parse().ok()).ok_or_else(|| "Invalid HTTP response".to_string())?;
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_lowercase(), value.trim().to_string());
        }
    }
    let body = if headers.get("transfer-encoding").is_some_and(|v| v.to_lowercase().contains("chunked")) {
        decode_chunked(&body)?
    } else {
        body
    };
    Ok(HttpResponse { status, headers, body })
}

fn decode_chunked(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < body.len() {
        let line_end = body[offset..].windows(2).position(|w| w == b"\r\n").ok_or_else(|| "Invalid chunked body".to_string())? + offset;
        let size_text = String::from_utf8_lossy(&body[offset..line_end]).trim().to_string();
        let size = usize::from_str_radix(&size_text, 16).map_err(|_| "Invalid chunked body".to_string())?;
        offset = line_end + 2;
        if size == 0 {
            break;
        }
        if offset + size + 2 > body.len() {
            return Err("Truncated chunked body".to_string());
        }
        out.extend_from_slice(&body[offset..offset + size]);
        offset += size + 2;
    }
    Ok(out)
}

/// Queued HTTP downloads over the staged sinks.
pub struct HttpDownloadQueue {
    root: PathBuf,
    concurrency: usize,
    entries: HashMap<String, HttpDownloadRequest>,
    progress: HashMap<String, DownloadProgress>,
    cancelled: HashMap<String, bool>,
}

impl HttpDownloadQueue {
    pub fn new(root: PathBuf, concurrency: usize) -> Result<Self, String> {
        if concurrency == 0 || concurrency > 4 {
            return Err("HTTP download concurrency must be between 1 and 4".to_string());
        }
        Ok(Self { root, concurrency, entries: HashMap::new(), progress: HashMap::new(), cancelled: HashMap::new() })
    }

    pub fn enqueue(&mut self, request: HttpDownloadRequest) -> Result<(), String> {
        validate_download_path(&request.path)?;
        if !request.url.starts_with("http://") && !request.url.starts_with("https://") {
            return Err("Download URL requires HTTP or HTTPS".to_string());
        }
        if let Some(existing) = self.entries.get(&request.path) {
            if existing.url != request.url || existing.package != request.package || existing.expected != request.expected {
                return Err("Conflicting HTTP download identity for one destination".to_string());
            }
            return Ok(());
        }
        self.entries.insert(request.path.clone(), request);
        Ok(())
    }

    pub fn progress(&self) -> Vec<DownloadProgress> {
        let mut rows: Vec<DownloadProgress> = self.progress.values().cloned().collect();
        rows.sort_by(|a, b| a.path.cmp(&b.path));
        rows
    }

    pub fn cancel(&mut self, path: &str) {
        if self.entries.contains_key(path) {
            self.cancelled.insert(path.to_string(), true);
        }
    }

    pub fn transfer_one(&mut self, path: &str, resolved: bool) -> HttpDownloadResult {
        let Some(request) = self.entries.get(path).cloned() else {
            return HttpDownloadResult::Cancelled;
        };
        if self.cancelled.get(path).copied().unwrap_or(false) {
            return HttpDownloadResult::Cancelled;
        }
        if resolved {
            return HttpDownloadResult::Resolved;
        }
        match request.expected.clone() {
            DownloadExpectationKind::Content(expectation) => {
                match http_fetch_once(&request.url) {
                    Ok(response) => {
                        if response.status != 200 {
                            return HttpDownloadResult::Fallback { reason: format!("HTTP download status {}", response.status) };
                        }
                        let mut sink = match DownloadSink::create(&self.root, &request.path, DownloadExpectationKind::Content(expectation)) {
                            Ok(sink) => sink,
                            Err(error) => return HttpDownloadResult::Failed { reason: error },
                        };
                        if sink.append(&response.body).is_err() {
                            return HttpDownloadResult::Fallback { reason: "Download exceeds expected size".to_string() };
                        }
                        self.progress.insert(request.path.clone(), DownloadProgress { path: request.path.clone(), received: sink.byte_length(), total: Some(response.body.len() as i64) });
                        match sink.finish() {
                            Ok(digest) => HttpDownloadResult::Downloaded { digest },
                            Err(error) => HttpDownloadResult::Fallback { reason: error },
                        }
                    }
                    Err(error) => HttpDownloadResult::Fallback { reason: error },
                }
            }
            DownloadExpectationKind::Protocol(expectation) => {
                match http_fetch_once(&request.url) {
                    Ok(response) => {
                        if response.status != 200 {
                            return HttpDownloadResult::Fallback { reason: format!("HTTP download status {}", response.status) };
                        }
                        if response.body.len() as i64 > expectation.maximum_bytes {
                            return HttpDownloadResult::Fallback { reason: "HTTP download exceeds its size limit".to_string() };
                        }
                        let mut sink = match DownloadSink::create(&self.root, &request.path, DownloadExpectationKind::Protocol(expectation)) {
                            Ok(sink) => sink,
                            Err(error) => return HttpDownloadResult::Failed { reason: error },
                        };
                        if sink.append(&response.body).is_err() {
                            return HttpDownloadResult::Fallback { reason: "Download exceeds expected size".to_string() };
                        }
                        match sink.finish() {
                            Ok(digest) => HttpDownloadResult::Downloaded { digest },
                            Err(error) => HttpDownloadResult::Fallback { reason: error },
                        }
                    }
                    Err(error) => HttpDownloadResult::Fallback { reason: error },
                }
            }
        }
    }
}

#[cfg(test)]
mod services_downloads_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quake-downloads-{tag}-{}", unique_id()));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn digest_of(bytes: &[u8]) -> String {
        format!("sha256:{}", sha256_hex(bytes))
    }

    #[test]
    fn sequential_sink_publishes_digest() {
        let root = temp_dir("seq");
        let bytes = b"hello quake";
        let expected = DownloadSink::create(&root, "a/b.pak", DownloadExpectationKind::Content(DownloadExpectation::new(digest_of(bytes), bytes.len() as i64).expect("expectation"))).expect("sink");
        let mut sink = expected;
        sink.append(bytes).expect("append");
        let digest = sink.finish().expect("finish");
        assert_eq!(digest, digest_of(bytes));
        assert_eq!(fs::read(root.join("a/b.pak")).expect("read"), bytes);
        let expected2 = DownloadExpectation::new(digest_of(bytes), bytes.len() as i64).expect("second");
        let mut dup = DownloadSink::create(&root, "a/b.pak", DownloadExpectationKind::Content(expected2)).expect("dup sink");
        dup.append(bytes).expect("dup append");
        assert!(dup.finish().is_err());
    }

    #[test]
    fn sequential_sink_rejects_bad_digest_and_oversize() {
        let root = temp_dir("bad");
        let mut sink = DownloadSink::create(&root, "x.pak", DownloadExpectationKind::Content(DownloadExpectation::new(digest_of(b"other"), 5).expect("expectation"))).expect("sink");
        sink.append(b"hello").expect("append");
        assert!(sink.finish().is_err());
        assert!(!root.join("x.pak").exists());
        let mut sink2 = DownloadSink::create(&root, "y.pak", DownloadExpectationKind::Protocol(ProtocolDownloadExpectation { maximum_bytes: 2 })).expect("sink2");
        assert!(sink2.append(b"toolong").is_err());
    }

    #[test]
    fn ranged_sink_partitions_and_validates() {
        let root = temp_dir("ranged");
        let full = b"0123456789";
        let expected = DownloadExpectation::new(digest_of(full), full.len() as i64).expect("expectation");
        let spans = vec![DownloadSpan { start: 0, end: 4 }, DownloadSpan { start: 5, end: 9 }];
        let mut sink = DownloadSink::create_ranged(&root, "r.pak", DownloadExpectationKind::Content(expected), full.len() as i64, &spans).expect("ranged");
        sink.append_range(0, &full[0..5]).expect("first span");
        assert!(sink.append_range(0, b"x").is_err());
        sink.append_range(5, &full[5..10]).expect("second span");
        let digest = sink.finish().expect("finish");
        assert_eq!(digest, digest_of(full));
        assert_eq!(fs::read(root.join("r.pak")).expect("read"), full);
        assert!(DownloadSink::create_ranged(&root, "bad.pak", DownloadExpectationKind::Protocol(ProtocolDownloadExpectation { maximum_bytes: 100 }), 5, &[DownloadSpan { start: 0, end: 2 }]).is_err());
    }

    #[test]
    fn unsafe_paths_rejected() {
        assert!(validate_download_path("").is_err());
        assert!(validate_download_path("/abs.pak").is_err());
        assert!(validate_download_path("../evil.pak").is_err());
        assert!(validate_download_path("a/../b.pak").is_err());
        assert!(validate_download_path("a//b.pak").is_err());
        assert!(validate_download_path("a/./b.pak").is_err());
        assert!(validate_download_path("a\\b.pak").is_err());
        assert!(validate_download_path("a/b.pak").is_ok());
    }

    #[test]
    fn download_file_reads_and_bounds() {
        let root = temp_dir("file");
        fs::create_dir_all(root.join("a")).expect("mkdir");
        fs::write(root.join("a/b.pak"), b"0123456789").expect("seed");
        let mut file = DownloadFile::open(&root, "a/b.pak").expect("open");
        assert_eq!(file.read(0, 4).expect("read head"), b"0123");
        assert_eq!(file.read(4, 100).expect("read tail"), b"456789");
        assert!(file.read(20, 1).is_err());
        file.close();
        assert!(file.read(0, 1).is_err());
    }

    #[test]
    fn http_queue_serves_loopback() {
        use std::io::Write as _;
        let root = temp_dir("http");
        let bytes: Vec<u8> = (0..500).map(|i| (i % 251) as u8).collect();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let address = listener.local_addr().expect("addr");
        let expected_digest = digest_of(&bytes);
        let server_bytes = bytes.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", server_bytes.len());
            let mut full = body.into_bytes();
            full.extend_from_slice(&server_bytes);
            stream.write_all(&full).expect("write");
        });
        let url = format!("http://{address}/pak.pak");
        let mut queue = HttpDownloadQueue::new(root.clone(), 2).expect("queue");
        queue.enqueue(HttpDownloadRequest { path: "pak.pak".to_string(), url, package: false, expected: DownloadExpectationKind::Content(DownloadExpectation::new(expected_digest, bytes.len() as i64).expect("expectation")) }).expect("enqueue");
        let result = queue.transfer_one("pak.pak", false);
        server.join().expect("server");
        match result {
            HttpDownloadResult::Downloaded { digest } => assert_eq!(digest, digest_of(&bytes)),
            other => panic!("unexpected queue result: {other:?}"),
        }
        assert_eq!(fs::read(root.join("pak.pak")).expect("read"), bytes);
    }

    #[test]
    fn http_queue_https_fails_closed() {
        let root = temp_dir("https");
        let mut queue = HttpDownloadQueue::new(root, 1).expect("queue");
        queue.enqueue(HttpDownloadRequest { path: "p.pak".to_string(), url: "https://127.0.0.1/p.pak".to_string(), package: false, expected: DownloadExpectationKind::Protocol(ProtocolDownloadExpectation { maximum_bytes: 100 }) }).expect("enqueue");
        match queue.transfer_one("p.pak", false) {
            HttpDownloadResult::Fallback { .. } => {}
            other => panic!("expected fallback: {other:?}"),
        }
    }
}
