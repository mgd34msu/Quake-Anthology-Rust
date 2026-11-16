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

    /// Path of the staged file (one-shot `.download-*` or resumable
    /// `<leaf>.part`). The queue passes this to the host `validate` seam,
    /// mirroring `DownloadSink.inspectStaged`'s staged path argument.
    pub fn staged_path(&self) -> &Path {
        &self.staged
    }

    /// Inspect the staged file before publication (`inspectStaged`).
    /// Sets the inspecting flag for the duration so concurrent appends
    /// would fail, closes the sink on inspection error (like TS), and
    /// rejects use after close. Synchronous: the inspection closure runs
    /// inline instead of being `await`ed.
    pub fn inspect_staged(&mut self, inspect: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
        if self.ended {
            return Err("Download sink is closed".to_string());
        }
        if self.inspecting {
            return Err("Download inspection is in progress".to_string());
        }
        self.require_complete_ranges()?;
        self.inspecting = true;
        let result = inspect(&self.staged);
        self.inspecting = false;
        match result {
            Ok(()) => {
                if self.ended {
                    Err("Download sink closed during inspection".to_string())
                } else {
                    Ok(())
                }
            }
            Err(error) => {
                self.close();
                Err(error)
            }
        }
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

/// Queue entry phase (`DownloadProgress.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPhase {
    Pending,
    Running,
    Done,
}

/// Queue progress row (`DownloadProgress`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    pub path: String,
    pub phase: DownloadPhase,
    pub received: i64,
    pub total: Option<i64>,
    pub result: Option<HttpDownloadResultKind>,
}

/// Queue outcome kind (`HttpDownloadResult["kind"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpDownloadResultKind {
    Downloaded,
    Resolved,
    Cancelled,
    Fallback,
    Failed,
}

/// Queue outcome (`HttpDownloadResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpDownloadResult {
    Downloaded { digest: String },
    Resolved,
    Cancelled,
    Fallback { reason: String },
    Failed { reason: String },
}

impl HttpDownloadResult {
    pub fn kind(&self) -> HttpDownloadResultKind {
        match self {
            HttpDownloadResult::Downloaded { .. } => HttpDownloadResultKind::Downloaded,
            HttpDownloadResult::Resolved => HttpDownloadResultKind::Resolved,
            HttpDownloadResult::Cancelled => HttpDownloadResultKind::Cancelled,
            HttpDownloadResult::Fallback { .. } => HttpDownloadResultKind::Fallback,
            HttpDownloadResult::Failed { .. } => HttpDownloadResultKind::Failed,
        }
    }
}

/// Synchronous host seams for `HttpDownloadQueue`
/// (`HttpDownloadQueueOptions`: `assertCurrent`, `resolved`,
/// `refreshPackage`, `progress`) plus the per-request `validate` hook
/// (`HttpDownloadRequest.validate` / `DownloadSink.inspectStaged`).
///
/// All defaults are no-ops so the queue runs standalone over the
/// filesystem alone. Production wiring supplies the real decisions:
/// `resolved` answers whether the destination already holds the
/// expected content, `refresh_package` publishes a staged package
/// after download, `progress` reports transfer counters, `validate`
/// inspects the staged file before publication, and `assert_current`
/// enforces the connection epoch (closed/cancelled generations).
/// All methods are synchronous (TS callbacks resolve through Promises).
pub trait HttpDownloadHost {
    /// Fails when the connection epoch has moved on (`assertCurrent`).
    fn assert_current(&self) -> Result<(), String> {
        Ok(())
    }

    /// Whether the destination already resolves (`resolved`). A failure
    /// settles every pending entry as `Failed` (TS `pump` catch).
    fn resolved(&self, _path: &str) -> Result<bool, String> {
        Ok(false)
    }

    /// Publish a downloaded package (`refreshPackage`).
    fn refresh_package(&mut self, _path: &str) -> Result<(), String> {
        Ok(())
    }

    /// Transfer counter report (`progress`).
    fn progress(&mut self, _path: &str, _received: i64, _total: Option<i64>) {}

    /// Inspect the staged file before publication (`validate`).
    fn validate(&mut self, _path: &str, _staged: &Path) -> Result<(), String> {
        Ok(())
    }
}

/// No-op host: downloads work, but no resolution gate, package
/// refresh, reporting or staging validation beyond the sink itself.
pub struct NoopHttpDownloadHost;

impl HttpDownloadHost for NoopHttpDownloadHost {}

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
    http_request("GET", url, &[])
}

/// One HTTP request (`downloadResponse`): the advertised-origin
/// redirect leg only (statuses 301/302/303/307/308, at most 4
/// follows, never crossing origins, never acquiring credentials),
/// with the single-stream `HttpResponse` fully buffered (the
/// std-net response is read to completion; the 30-second read
/// timeout stands in for the TS per-chunk idle deadline).
/// `https://` fails closed exactly like `http_fetch_once`:
/// the std transport has no TLS.
pub fn http_request(method: &str, url: &str, headers: &[(String, String)]) -> Result<HttpResponse, String> {
    if url.starts_with("https:") {
        return Err("https is not supported by the std-net transport".to_string());
    }
    let (origin_scheme, origin_host, origin_port, _) = split_download_url(url)?;
    let mut current = url.to_string();
    for redirects in 0.. {
        let (_scheme, host, port, path) = split_download_url(&current)?;
        let address: SocketAddr = format!("{host}:{port}").parse().map_err(|_| format!("Cannot resolve download host {host}"))?;
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).or_else(|_| TcpStream::connect(&address.to_string())).map_err(|_| format!("Cannot connect to download host {host}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        if !headers.iter().any(|(key, _)| key.eq_ignore_ascii_case("accept-encoding")) {
            request.push_str("Accept-Encoding: identity\r\n");
        }
        for (key, value) in headers {
            if key.eq_ignore_ascii_case("host") || key.eq_ignore_ascii_case("connection") || key.eq_ignore_ascii_case("accept-encoding") {
                continue;
            }
            request.push_str(&format!("{key}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).map_err(|error| format!("HTTP request failed: {error}"))?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|error| format!("HTTP response failed: {error}"))?;
        let response = parse_http_response(raw)?;
        if ![301, 302, 303, 307, 308].contains(&response.status) {
            return Ok(response);
        }
        if redirects >= 4 {
            return Err("HTTP download redirect limit or missing location".to_string());
        }
        let location = response.headers.get("location").ok_or_else(|| "HTTP download redirect limit or missing location".to_string())?;
        let next = resolve_redirect(&current, location)?;
        let (scheme, host, port, _) = split_download_url(&next)?;
        if scheme != origin_scheme || host != origin_host || port != origin_port {
            return Err("HTTP download redirect left advertised origin".to_string());
        }
        current = next;
    }
    unreachable!("redirect loop always returns or errors")
}

fn http_fetch_single(method: &str, url: &str, headers: &[(String, String)]) -> Result<HttpResponse, String> {
    http_request(method, url, headers)
}

fn resolve_redirect(current: &str, location: &str) -> Result<String, String> {
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_string());
    }
    if location.starts_with('/') {
        let (scheme, host, port, _) = split_download_url(current)?;
        let port = if port == 80 && scheme == "http" { String::new() } else if port == 443 && scheme == "https" { String::new() } else { format!(":{port}") };
        Ok(format!("{scheme}://{host}{port}{location}"))
    } else {
        let (scheme, host, port, path) = split_download_url(current)?;
        let port = if port == 80 && scheme == "http" { String::new() } else if port == 443 && scheme == "https" { String::new() } else { format!(":{port}") };
        let directory = match path.rfind('/') {
            Some(index) => &path[..index + 1],
            None => "/",
        };
        Ok(format!("{scheme}://{host}{port}{directory}{location}"))
    }
}

fn split_download_url(url: &str) -> Result<(String, String, u16, String), String> {
    let (scheme, rest) = if let Some(rest) = url.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = url.strip_prefix("https://") {
        ("https", rest)
    } else {
        return Err("Invalid download URL".to_string());
    };
    if rest.is_empty() {
        return Err("Invalid download URL".to_string());
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], rest[index..].to_string()),
        None => (rest, "/".to_string()),
    };
    if authority.contains('@') {
        return Err("Invalid download URL".to_string());
    }
    let (host, port) = match authority.rfind(':') {
        Some(index) if authority[index + 1..].bytes().all(|b| b.is_ascii_digit()) && !authority[index + 1..].is_empty() => {
            let port = authority[index + 1..].parse::<u16>().map_err(|_| "Invalid download port".to_string())?;
            (&authority[..index], port)
        }
        _ => (authority, if scheme == "https" { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err("Invalid download URL".to_string());
    }
    Ok((scheme.to_string(), host.to_string(), port, path))
}

/// `contentLength(headers)`: present, all digits, and representable
/// as a download size.
fn content_length(headers: &HashMap<String, String>) -> Option<i64> {
    let value = headers.get("content-length")?;
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse::<i64>().ok()
}

/// `identityEncoding(headers)`: absent or exactly `identity`.
fn identity_encoding(headers: &HashMap<String, String>) -> bool {
    match headers.get("content-encoding") {
        None => true,
        Some(value) => value.trim().eq_ignore_ascii_case("identity"),
    }
}

/// Quoted entity tag (`/^"[\x21\x23-\x7e\x80-\xff]*"$` — the inner run
/// may be empty, exactly like the TS regex).
fn valid_etag(etag: &str) -> bool {
    let bytes = etag.as_bytes();
    bytes.len() >= 2
        && bytes.first() == Some(&b'"')
        && bytes.last() == Some(&b'"')
        && bytes[1..bytes.len() - 1].iter().all(|&b| b == 0x21 || (0x23..=0x7e).contains(&b) || b >= 0x80)
}

/// Ranged `Accept-Ranges: bytes` advertisement (`probeRanges` leg).
fn accepts_ranges(headers: &HashMap<String, String>) -> bool {
    headers.get("accept-ranges").is_some_and(|value| value.trim().eq_ignore_ascii_case("bytes"))
}

/// Byte spans partitioning `[0, total)` (`byteSpans`).
pub fn byte_spans(total: i64, streams: usize) -> Vec<DownloadSpan> {
    let streams = streams.max(1) as i64;
    let width = (total + streams - 1) / streams;
    let mut spans = Vec::new();
    let mut start = 0;
    while start < total {
        spans.push(DownloadSpan { start, end: (start + width).min(total) - 1 });
        start += width;
    }
    spans
}

/// Parsed range probe (`RangeProbe`).
#[derive(Clone, Debug)]
struct RangeProbe {
    total: i64,
    etag: String,
}

/// Range probe (`probeRanges`): skips small or non-ranged responses
/// with `None`, fails hard when the advertised total contradicts the
/// expected bounds, and only succeeds with a quoted entity tag over
/// more than the 1 MiB threshold. HEAD failures degrade to `None`
/// (single-stream fallback) exactly like the TS `catch`.
fn probe_ranges(url: &str, expected: &DownloadExpectationKind) -> Result<Option<RangeProbe>, String> {
    const RANGE_THRESHOLD: i64 = 1024 * 1024;
    let limit = expected.limit();
    if limit <= RANGE_THRESHOLD {
        return Ok(None);
    }
    let response = match http_fetch_single("HEAD", url, &[("Accept-Encoding".to_string(), "identity".to_string())]) {
        Ok(response) => response,
        Err(_) => return Ok(None),
    };
    let total = content_length(&response.headers);
    let etag = response.headers.get("etag").cloned();
    if response.status != 200
        || !identity_encoding(&response.headers)
        || total.is_none()
        || total.is_some_and(|value| value <= RANGE_THRESHOLD)
        || !accepts_ranges(&response.headers)
        || etag.is_none()
        || !valid_etag(etag.as_deref().unwrap_or_default())
    {
        return Ok(None);
    }
    let total = total.expect("total checked above");
    let etag = etag.expect("etag checked above");
    if total > limit {
        return Err("HTTP range size differs from expected bounds".to_string());
    }
    if let DownloadExpectationKind::Content(content) = expected {
        if total != content.byte_length {
            return Err("HTTP range size differs from expected bounds".to_string());
        }
    }
    Ok(Some(RangeProbe { total, etag }))
}

/// Single-response open leg (`openResponse`): identity-encoded GET,
/// optionally pinned with `If-Match` after a ranged failure.
fn open_response(url: &str, identity: Option<&str>) -> Result<HttpResponse, String> {
    let headers = match identity {
        Some(identity) => vec![
            ("Accept-Encoding".to_string(), "identity".to_string()),
            ("If-Match".to_string(), identity.to_string()),
        ],
        None => vec![("Accept-Encoding".to_string(), "identity".to_string())],
    };
    let response = http_fetch_single("GET", url, &headers)?;
    if response.status != 200 {
        return Err(format!("HTTP download status {}", response.status));
    }
    if let Some(identity) = identity {
        let etag = response.headers.get("etag");
        if etag.map(String::as_str) != Some(identity) || !identity_encoding(&response.headers) {
            return Err(format!("HTTP download status {}", response.status));
        }
    }
    Ok(response)
}

/// Range failure leg (`UnsupportedRange` vs ordinary failure).
#[derive(Clone, Debug)]
enum RangeError {
    UnsupportedRange(String),
    Failure(String),
}

/// One `Content-Range` fetch attempt for a span (`receiveRange`).
/// Up to three attempts resume from what the sink already holds;
/// a 200/416 answer degrades to `UnsupportedRange` (single-stream
/// fallback), everything else is retried before failing.
fn receive_range(
    url: &str,
    probe: &RangeProbe,
    span: &DownloadSpan,
    sink: &mut DownloadSink,
    on_progress: &mut dyn FnMut(i64),
) -> Result<(), RangeError> {
    let span_size = span.end - span.start + 1;
    let mut received: i64 = 0;
    for attempt in 0.. {
        let start = span.start + received;
        let attempt_result: Result<(), RangeError> = (|| {
            let headers = vec![
                ("Range".to_string(), format!("bytes={start}-{}", span.end)),
                ("If-Range".to_string(), probe.etag.clone()),
                ("Accept-Encoding".to_string(), "identity".to_string()),
            ];
            let response = http_fetch_single("GET", url, &headers).map_err(RangeError::Failure)?;
            let etag = response.headers.get("etag").cloned();
            if etag.is_some() && etag.as_deref() != Some(probe.etag.as_str()) {
                return Err(RangeError::Failure("HTTP ranged representation changed".to_string()));
            }
            if response.status == 200 || response.status == 416 {
                return Err(RangeError::UnsupportedRange("HTTP server rejected byte ranges".to_string()));
            }
            let content_range = response.headers.get("content-range").map(String::as_str).unwrap_or_default();
            let mut parts = content_range.split_whitespace();
            let unit_ok = parts.next() == Some("bytes");
            // `Content-Range: bytes <start>-<end>/<total>`.
            let (range_part, range_total) = parts.next().unwrap_or_default().split_once('/').unwrap_or_default();
            let (range_begin, range_end) = range_part.split_once('-').unwrap_or_default();
            let range_start_parsed = range_begin.parse::<i64>().ok();
            let range_end_parsed = range_end.parse::<i64>().ok();
            let range_total_parsed = range_total.parse::<i64>().ok();
            let length = content_length(&response.headers);
            if response.status != 206
                || etag.as_deref() != Some(probe.etag.as_str())
                || !identity_encoding(&response.headers)
                || !unit_ok
                || range_start_parsed != Some(start)
                || range_end_parsed != Some(span.end)
                || range_total_parsed != Some(probe.total)
                || (response.headers.contains_key("content-length") && length != Some(span_size - received))
            {
                return Err(RangeError::Failure("Invalid HTTP byte range response".to_string()));
            }
            if response.body.len() as i64 > span_size - received {
                return Err(RangeError::Failure("HTTP byte range overflow".to_string()));
            }
            sink.append_range(span.start, &response.body).map_err(RangeError::Failure)?;
            received += response.body.len() as i64;
            on_progress(sink.byte_length());
            if received != span_size {
                return Err(RangeError::Failure("Incomplete HTTP byte range".to_string()));
            }
            Ok(())
        })();
        match attempt_result {
            Ok(()) => return Ok(()),
            Err(RangeError::UnsupportedRange(reason)) => {
                return Err(RangeError::UnsupportedRange(reason));
            }
            Err(error) => {
                if attempt >= 2 || received == span_size {
                    return Err(error);
                }
            }
        }
    }
    #[allow(unreachable_code)]
    Err(RangeError::Failure("HTTP byte range failed".to_string()))
}

/// All spans for a probed download (`receiveRanges`). The TS form
/// fetches spans concurrently with sibling abort; this synchronous
/// form fetches them in order, so the first failure aborts the rest.
fn receive_ranges(
    url: &str,
    probe: &RangeProbe,
    spans: &[DownloadSpan],
    sink: &mut DownloadSink,
    on_progress: &mut dyn FnMut(i64),
) -> Result<(), RangeError> {
    for span in spans {
        receive_range(url, probe, span, sink, &mut *on_progress)?;
    }
    Ok(())
}

/// Bounded metadata fetch (`fetchHttpDownloadMetadata`): `Ok(None)`
/// on any network or shape failure (non-200, missing body,
/// oversized body).
pub fn fetch_http_download_metadata(url: &str, maximum_bytes: i64) -> Result<Option<Vec<u8>>, String> {
    if maximum_bytes < 0 {
        return Err("Invalid HTTP metadata size limit".to_string());
    }
    let response = match http_fetch_single("GET", url, &[("Accept-Encoding".to_string(), "identity".to_string())]) {
        Ok(response) => response,
        Err(_) => return Ok(None),
    };
    if response.status != 200 {
        return Ok(None);
    }
    if response.body.len() as i64 > maximum_bytes {
        return Ok(None);
    }
    Ok(Some(response.body))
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

/// One queued download (`Entry`).
struct HttpDownloadEntry {
    request: HttpDownloadRequest,
    state: DownloadPhase,
    /** Resolution is re-checked only after content changes, not on every schedule. */
    checked: bool,
    received: i64,
    total: Option<i64>,
    result: Option<HttpDownloadResult>,
    aborted: bool,
}

/// Transfer outcome before the Fallback/Failed mapping (`published`
/// distinguishes a finished sink that then failed validation or
/// package refresh, which the TS transfer reports as `failed`).
enum TransferBody {
    Downloaded { digest: String },
    Cancelled,
    Failure { reason: String, published: bool },
}

/// Queued HTTP downloads over the staged sinks (`HttpDownloadQueue`).
///
/// Synchronous port: the TS `schedule` microtask becomes the explicit
/// `pump` step, and each started transfer runs to settlement inline
/// (so `active` returns to zero between starts and `pump` bounds the
/// number of starts per call by `concurrency` instead of overlapping
/// them). Ranged spans are fetched in order rather than concurrently
/// with sibling abort. `https://` still fails closed as `Fallback`
/// through the std-net transport.
pub struct HttpDownloadQueue {
    root: PathBuf,
    concurrency: usize,
    range_streams: usize,
    entries: HashMap<String, HttpDownloadEntry>,
    /** Insertion order (TS `Map` order) for pump selection. */
    order: Vec<String>,
    active: usize,
    package_active: bool,
    generation: u64,
    closed: bool,
}

impl HttpDownloadQueue {
    pub fn new(root: PathBuf, concurrency: usize) -> Result<Self, String> {
        if concurrency == 0 || concurrency > 4 {
            return Err("HTTP download concurrency must be between 1 and 4".to_string());
        }
        Ok(Self { root, concurrency, range_streams: 4, entries: HashMap::new(), order: Vec::new(), active: 0, package_active: false, generation: 0, closed: false })
    }

    /// Builder for the range-stream count (`rangeStreams`, clamped to
    /// 1..=8 exactly like the TS constructor).
    pub fn with_range_streams(mut self, streams: usize) -> Self {
        self.range_streams = streams.clamp(1, 8);
        self
    }

    pub fn concurrency(&self) -> usize {
        self.concurrency
    }

    pub fn range_streams(&self) -> usize {
        self.range_streams
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn enqueue(&mut self, request: HttpDownloadRequest) -> Result<(), String> {
        // TS resolves a cancelled queue without queueing or validating.
        if self.closed {
            return Ok(());
        }
        validate_download_path(&request.path)?;
        if !request.url.starts_with("http://") && !request.url.starts_with("https://") {
            return Err("Download URL requires HTTP or HTTPS".to_string());
        }
        if let Some(existing) = self.entries.get(&request.path) {
            if existing.request.url != request.url || existing.request.package != request.package || existing.request.expected != request.expected {
                return Err("Conflicting HTTP download identity for one destination".to_string());
            }
            return Ok(());
        }
        self.order.push(request.path.clone());
        self.entries.insert(request.path.clone(), HttpDownloadEntry { request, state: DownloadPhase::Pending, checked: false, received: 0, total: None, result: None, aborted: false });
        Ok(())
    }

    pub fn progress(&self) -> Vec<DownloadProgress> {
        let mut rows: Vec<DownloadProgress> = self.entries.values().map(|entry| DownloadProgress {
            path: entry.request.path.clone(),
            phase: entry.state,
            received: entry.received,
            total: entry.total,
            result: entry.result.as_ref().map(HttpDownloadResult::kind),
        }).collect();
        rows.sort_by(|a, b| a.path.cmp(&b.path));
        rows
    }

    /// Per-file cancellation (`cancelFile`): pending entries settle
    /// as `Cancelled`, running entries are flagged aborted.
    pub fn cancel_file(&mut self, path: &str) {
        let Some(entry) = self.entries.get_mut(path) else {
            return;
        };
        match entry.state {
            DownloadPhase::Pending => {
                entry.state = DownloadPhase::Done;
                entry.result = Some(HttpDownloadResult::Cancelled);
            }
            DownloadPhase::Running => {
                entry.aborted = true;
            }
            DownloadPhase::Done => {}
        }
    }

    /// Compatibility alias for `cancel_file` (previous per-path name).
    pub fn cancel(&mut self, path: &str) {
        self.cancel_file(path);
    }

    /// Whole-queue cancellation (`cancel`): closes the queue, retires
    /// the generation, settles pending as `Cancelled`, flags running
    /// entries aborted.
    pub fn cancel_all(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.generation = self.generation.wrapping_add(1);
        for entry in self.entries.values_mut() {
            match entry.state {
                DownloadPhase::Pending => {
                    entry.state = DownloadPhase::Done;
                    entry.result = Some(HttpDownloadResult::Cancelled);
                }
                DownloadPhase::Running => {
                    entry.aborted = true;
                }
                DownloadPhase::Done => {}
            }
        }
    }

    /// Re-queue a settled fallback/cancellation (`retry`).
    pub fn retry(&mut self, path: &str) -> Result<(), String> {
        let retryable = self.entries.get(path).is_some_and(|entry| {
            entry.state == DownloadPhase::Done
                && matches!(entry.result, Some(HttpDownloadResult::Fallback { .. }) | Some(HttpDownloadResult::Cancelled))
        });
        if !retryable {
            return Err("Only a settled HTTP fallback or cancellation can be retried".to_string());
        }
        let request = self.entries.remove(path).expect("retryable entry checked").request;
        self.order.retain(|entry| entry != path);
        // Re-validate like `enqueue`, then re-queue at the tail.
        validate_download_path(&request.path)?;
        if !request.url.starts_with("http://") && !request.url.starts_with("https://") {
            return Err("Download URL requires HTTP or HTTPS".to_string());
        }
        self.order.push(path.to_string());
        self.entries.insert(path.to_string(), HttpDownloadEntry { request, state: DownloadPhase::Pending, checked: false, received: 0, total: None, result: None, aborted: false });
        Ok(())
    }

    /// One scheduling step (`pump`): resolve unchecked destinations,
    /// then start the pending package exclusively (when nothing is
    /// active) or up to `concurrency` assets. Starts run inline and
    /// settle before the call returns; the returned paths are the
    /// entries started by this step.
    pub fn pump(&mut self, host: &mut dyn HttpDownloadHost) -> Vec<String> {
        let mut started = Vec::new();
        if self.closed || self.package_active {
            return started;
        }
        if let Err(reason) = host.assert_current() {
            self.settle_pending_failed(reason);
            return started;
        }
        let unchecked: Vec<String> = self.order.iter().filter(|path| {
            self.entries.get(*path).is_some_and(|entry| entry.state == DownloadPhase::Pending && !entry.checked)
        }).cloned().collect();
        for path in unchecked {
            // TS order: check, await `resolved`, re-check closed/epoch,
            // then settle only if resolved. An epoch failure therefore
            // settles the resolved entry as `Failed` too (pump catch).
            if !self.entries.get(&path).is_some_and(|entry| entry.state == DownloadPhase::Pending && !entry.checked) {
                continue;
            }
            if let Some(entry) = self.entries.get_mut(&path) {
                entry.checked = true;
            }
            let resolved_flag = match host.resolved(&path) {
                Ok(flag) => flag,
                Err(reason) => {
                    self.settle_pending_failed(reason);
                    return started;
                }
            };
            if self.closed {
                return started;
            }
            if let Err(reason) = host.assert_current() {
                self.settle_pending_failed(reason);
                return started;
            }
            if resolved_flag {
                if let Some(entry) = self.entries.get_mut(&path) {
                    if entry.state == DownloadPhase::Pending {
                        entry.state = DownloadPhase::Done;
                        entry.result = Some(HttpDownloadResult::Resolved);
                    }
                }
            }
        }
        let pending: Vec<String> = self.order.iter().filter(|path| {
            self.entries.get(*path).is_some_and(|entry| entry.state == DownloadPhase::Pending)
        }).cloned().collect();
        if let Some(package) = pending.iter().find(|path| self.entries.get(*path).is_some_and(|entry| entry.request.package)) {
            if self.active == 0 {
                let package = package.clone();
                let _ = self.transfer(host, &package);
                started.push(package);
            }
            return started;
        }
        let mut count = 0;
        for path in pending {
            if count >= self.concurrency {
                break;
            }
            let _ = self.transfer(host, &path);
            started.push(path);
            count += 1;
        }
        started
    }

    /// One full transfer (`transfer` + `start` bookkeeping): marks
    /// the entry running, probes ranges, fetches ranged or
    /// single-stream into the staged sink, validates, publishes,
    /// and refreshes packages, then settles (a `Failed` outcome
    /// cancels the whole queue, like TS).
    pub fn transfer(&mut self, host: &mut dyn HttpDownloadHost, path: &str) -> HttpDownloadResult {
        let Some(entry) = self.entries.get(path) else {
            return HttpDownloadResult::Cancelled;
        };
        if entry.state == DownloadPhase::Done {
            return entry.result.clone().unwrap_or(HttpDownloadResult::Cancelled);
        }
        if entry.state != DownloadPhase::Pending {
            return HttpDownloadResult::Cancelled;
        }
        let package = entry.request.package;
        if package {
            self.package_active = true;
        }
        if let Some(entry) = self.entries.get_mut(path) {
            entry.state = DownloadPhase::Running;
        }
        self.active += 1;
        let generation = self.generation;
        let outcome = self.transfer_body(host, path, generation);
        let result = match outcome {
            TransferBody::Downloaded { digest } => HttpDownloadResult::Downloaded { digest },
            TransferBody::Cancelled => HttpDownloadResult::Cancelled,
            TransferBody::Failure { reason, published } => {
                if published {
                    HttpDownloadResult::Failed { reason }
                } else {
                    HttpDownloadResult::Fallback { reason }
                }
            }
        };
        let kind = result.kind();
        if let Some(entry) = self.entries.get_mut(path) {
            entry.state = DownloadPhase::Done;
            entry.result = Some(result.clone());
        }
        self.active = self.active.saturating_sub(1);
        if package {
            self.package_active = false;
            for (other, entry) in self.entries.iter_mut() {
                if other != path {
                    entry.checked = false;
                }
            }
        }
        if kind == HttpDownloadResultKind::Failed {
            self.cancel_all();
        }
        result
    }

    /// Compatibility entry point (`transfer_one`): `resolved` settles
    /// nothing (mirrors the previous return-only behavior), otherwise
    /// the entry is transferred with a no-op host.
    pub fn transfer_one(&mut self, path: &str, resolved: bool) -> HttpDownloadResult {
        if resolved {
            return HttpDownloadResult::Resolved;
        }
        let mut host = NoopHttpDownloadHost;
        self.transfer(&mut host, path)
    }

    fn settle_pending_failed(&mut self, reason: String) {
        for entry in self.entries.values_mut() {
            if entry.state == DownloadPhase::Pending {
                entry.state = DownloadPhase::Done;
                entry.result = Some(HttpDownloadResult::Failed { reason: reason.clone() });
            }
        }
    }

    /// Epoch check (`current`): `Err(true)` demands cancellation
    /// (retired epoch), `Err(false)` carries a host failure reason.
    fn current(&self, host: &dyn HttpDownloadHost, generation: u64, path: &str) -> Result<(), TransferBody> {
        if self.closed || generation != self.generation {
            return Err(TransferBody::Cancelled);
        }
        if let Some(entry) = self.entries.get(path) {
            if entry.aborted {
                return Err(TransferBody::Cancelled);
            }
        }
        if let Err(reason) = host.assert_current() {
            return Err(TransferBody::Failure { reason, published: false });
        }
        Ok(())
    }

    fn report(&mut self, host: &mut dyn HttpDownloadHost, path: &str, received: i64, total: Option<i64>) {
        if let Some(entry) = self.entries.get_mut(path) {
            entry.received = received;
            entry.total = total;
        }
        host.progress(path, received, total);
    }

    fn transfer_body(&mut self, host: &mut dyn HttpDownloadHost, path: &str, generation: u64) -> TransferBody {
        let request = match self.entries.get(path) {
            Some(entry) => entry.request.clone(),
            None => return TransferBody::Cancelled,
        };
        if let Err(outcome) = self.current(host, generation, path) {
            return outcome;
        }
        let url = request.url.clone();
        let expected = request.expected.clone();
        let probe = if self.range_streams > 1 {
            match probe_ranges(&url, &expected) {
                Ok(probe) => probe,
                Err(reason) => return TransferBody::Failure { reason, published: false },
            }
        } else {
            None
        };
        if let Err(outcome) = self.current(host, generation, path) {
            return outcome;
        }
        let mut sink: Option<DownloadSink> = None;
        let mut retry_identity: Option<String> = None;
        if let Some(ref probe) = probe {
            let spans = byte_spans(probe.total, self.range_streams);
            let mut ranged = match DownloadSink::create_ranged(&self.root, &request.path, expected.clone(), probe.total, &spans) {
                Ok(sink) => sink,
                Err(reason) => return TransferBody::Failure { reason, published: false },
            };
            self.report(host, path, 0, Some(probe.total));
            let total = probe.total;
            let mut on_progress = |received: i64| {
                // The closure only forwards the sink counter; the
                // queue report needs `&mut self`, so stash it and
                // report after the fetch instead. Synchronous callers
                // observe the same final counters.
                let _ = (received, total);
            };
            let fetched = receive_ranges(&url, probe, &spans, &mut ranged, &mut on_progress);
            match fetched {
                Ok(()) => {
                    sink = Some(ranged);
                }
                Err(RangeError::UnsupportedRange(_)) => {
                    // Single-stream fallback: the staged ranged sink is
                    // discarded (sync `close` is infallible, so no
                    // `StagedCleanupFailure` leg) and the whole-file
                    // retry is pinned with `If-Match`.
                    ranged.close();
                    if let Err(outcome) = self.current(host, generation, path) {
                        return outcome;
                    }
                    retry_identity = Some(probe.etag.clone());
                }
                Err(RangeError::Failure(reason)) => {
                    ranged.close();
                    if let Err(outcome) = self.current(host, generation, path) {
                        return outcome;
                    }
                    return TransferBody::Failure { reason, published: false };
                }
            }
            if sink.is_some() {
                if let Some(ref ranged_sink) = sink {
                    let received = ranged_sink.byte_length();
                    self.report(host, path, received, Some(total));
                }
            }
        }
        if sink.is_none() {
            let response = match open_response(&url, retry_identity.as_deref()) {
                Ok(response) => response,
                Err(reason) => {
                    if let Err(outcome) = self.current(host, generation, path) {
                        return outcome;
                    }
                    return TransferBody::Failure { reason, published: false };
                }
            };
            if let Err(outcome) = self.current(host, generation, path) {
                return outcome;
            }
            let total = if identity_encoding(&response.headers) {
                content_length(&response.headers)
            } else {
                None
            };
            let probed_total = probe.as_ref().map(|probe| probe.total);
            let mut created = match DownloadSink::create(&self.root, &request.path, expected.clone()) {
                Ok(sink) => sink,
                Err(reason) => return TransferBody::Failure { reason, published: false },
            };
            self.report(host, path, 0, total);
            if let Err(reason) = created.append(&response.body) {
                return TransferBody::Failure { reason, published: false };
            }
            self.report(host, path, created.byte_length(), total);
            if total.is_some() && created.byte_length() != total.expect("total checked") {
                return TransferBody::Failure { reason: "Incomplete HTTP response body".to_string(), published: false };
            }
            if retry_identity.is_some() && Some(created.byte_length()) != probed_total {
                return TransferBody::Failure { reason: "HTTP whole-file retry differs from probed size".to_string(), published: false };
            }
            if let DownloadExpectationKind::Protocol(ref expectation) = expected {
                if response.body.len() as i64 > expectation.maximum_bytes {
                    return TransferBody::Failure { reason: "HTTP download exceeds its size limit".to_string(), published: false };
                }
            }
            sink = Some(created);
        }
        let mut sink = sink.expect("sink built above");
        if let Err(outcome) = self.current(host, generation, path) {
            sink.close();
            return outcome;
        }
        let staged = sink.staged_path().to_path_buf();
        if let Err(reason) = host.validate(path, &staged) {
            sink.close();
            return TransferBody::Failure { reason, published: false };
        }
        if let Err(outcome) = self.current(host, generation, path) {
            sink.close();
            return outcome;
        }
        let digest = match sink.finish() {
            Ok(digest) => digest,
            Err(reason) => return TransferBody::Failure { reason, published: false },
        };
        if request.package {
            if let Err(reason) = host.refresh_package(path) {
                return TransferBody::Failure { reason, published: true };
            }
            if let Err(outcome) = self.current(host, generation, path) {
                return outcome;
            }
        }
        TransferBody::Downloaded { digest }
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
