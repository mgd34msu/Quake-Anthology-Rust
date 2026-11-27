// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_downloads_app; in crates/quake-app/src/lib.rs
//! Application download policy, Q2 client/server downloads and Q3
//! package downloads.
//! Port of `src/app/bootstrap/network/client-download-policy.ts`
//! (`clientDownloadCategory`, `createClientDownloadPermission`,
//! `ClientDownloadProgress`), `src/app/bootstrap/network/q2-downloads.ts`
//! (`Q2ServerDropError`, `Q2ApplicationDownloads`,
//! `createQ2ApplicationDownloads`, `Q2PeerDownload`,
//! `Q2DownloadReceiver`), `src/app/bootstrap/network/q3-downloads.ts`
//! (`Q3ApplicationPackages`) and
//! `src/app/bootstrap/network/q3-client-downloads.ts`
//! (`Q3ApplicationClientDownloads`, `q3DownloadPath`).
//!
//! The wire/download kernels are `quake-network`:
//! `Q2DownloadSender`, `Q3ClientDownload`, `compare_q3_packages`,
//! `check_q3_download_name`, `is_served_download_type` and
//! `validate_download_path`. `client_download_category` reuses the
//! existing `scores::client_download_category` classification.
//!
//! Divergences: HTTP metadata/asset transfers (`HttpDownloadQueue`)
//! stay host-side; the Q2 receiver below covers the native leg plus
//! the resource walk. Mounted-content open/read/digest and temporary
//! package validation stay behind seams (`Q2ApplicationDownloads`,
//! `Q3MountedPakInput`, `Q3DownloadSink`); the Q3 package registry
//! itself (checksum refs, pure policy, open-member lookup) is real.

use std::collections::{HashMap, HashSet};

use crate::app_remote_seat_source::{remote_path_dirname, RemoteContentSelection};
use quake_network::common_kernels::is_served_download_type;
use quake_network::q3_client::{
    Q3ClientDownload, Q3ClientDownloadBindings, Q3ContentReferences, Q3MountedPak,
    ResourceProvenance,
};
use quake_network::q3_pure::{
    check_q3_download_name, compare_q3_packages, ServerPak as PureServerPak,
};
use quake_network::services_downloads::validate_download_path;

// ---------------------------------------------------------------------------
// Client download policy (`client-download-policy.ts`).
// ---------------------------------------------------------------------------

pub use crate::scores::client_download_category;

/// `ClientDownloadCategory` (frozen set; `client_download_category`
/// maps paths onto it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientDownloadCategory {
    Metadata,
    Package,
    Map,
    Model,
    Sound,
    Player,
    Picture,
}

pub fn category_of(path: &str) -> ClientDownloadCategory {
    match client_download_category(path) {
        "package" => ClientDownloadCategory::Package,
        "map" => ClientDownloadCategory::Map,
        "model" => ClientDownloadCategory::Model,
        "sound" => ClientDownloadCategory::Sound,
        "player" => ClientDownloadCategory::Player,
        "metadata" => ClientDownloadCategory::Metadata,
        _ => ClientDownloadCategory::Picture,
    }
}

/// One automatic-transfer decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientDownloadRequest {
    pub http: bool,
    pub category: ClientDownloadCategory,
}

/// `createClientDownloadPermission` decision table: the caller owns
/// cvar registration/defaults (Q3 `cl_allowDownload`, Q2
/// `allow_download` + `cl_http_downloads` + `cl_http_package_downloads`
/// + per-category switches).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientDownloadCvars {
    pub allow_download: i32,
    pub http_downloads: i32,
    pub http_package_downloads: i32,
    pub allow_maps: i32,
    pub allow_models: i32,
    pub allow_sounds: i32,
    pub allow_players: i32,
}

impl ClientDownloadCvars {
    pub fn q3(cl_allow_download: i32) -> Self {
        Self {
            allow_download: cl_allow_download,
            http_downloads: 1,
            http_package_downloads: 1,
            allow_maps: 1,
            allow_models: 1,
            allow_sounds: 1,
            allow_players: 1,
        }
    }

    pub fn q2(allow_download: i32, http_downloads: i32, http_package_downloads: i32) -> Self {
        Self {
            allow_download,
            http_downloads,
            http_package_downloads,
            allow_maps: 1,
            allow_models: 1,
            allow_sounds: 1,
            allow_players: 1,
        }
    }

    fn category_allowed(&self, category: ClientDownloadCategory) -> bool {
        match category {
            ClientDownloadCategory::Map => self.allow_maps != 0,
            ClientDownloadCategory::Model => self.allow_models != 0,
            ClientDownloadCategory::Sound => self.allow_sounds != 0,
            ClientDownloadCategory::Player => self.allow_players != 0,
            ClientDownloadCategory::Package => {
                self.allow_maps != 0
                    && self.allow_models != 0
                    && self.allow_sounds != 0
                    && self.allow_players != 0
            }
            ClientDownloadCategory::Metadata | ClientDownloadCategory::Picture => true,
        }
    }

    /// Nonpositive `allow_download` disables every automatic transfer.
    pub fn allows(&self, request: &ClientDownloadRequest) -> bool {
        if self.allow_download <= 0 {
            return false;
        }
        if request.http && self.http_downloads == 0 {
            return false;
        }
        if request.http
            && request.category == ClientDownloadCategory::Package
            && self.http_package_downloads == 0
        {
            return false;
        }
        self.category_allowed(request.category)
    }
}

/// `ClientDownloadProgress`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientDownloadProgress {
    pub path: String,
    pub http: bool,
    pub received: i64,
    pub total: Option<i64>,
    pub percent: Option<f64>,
    pub phase: &'static str,
}

// ---------------------------------------------------------------------------
// Q2 downloads (`q2-downloads.ts`).
// ---------------------------------------------------------------------------

/// `Q2ServerDropError` (`Com_Error(ERR_DROP)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ServerDropError(pub String);

impl std::fmt::Display for Q2ServerDropError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Q2ServerDropError {}

/// Server-side download source (`Q2ApplicationDownloads`).
pub trait Q2ApplicationDownloads {
    fn http_server(&self) -> Option<String>;
    fn allowed(&self, name: &str) -> bool;
    fn open(&self, name: &str) -> Option<Vec<u8>>;
}

/// `createQ2ApplicationDownloads().allowed` (policy leg): rejects
/// traversal/hosters, non-served types, the global switch and whole
/// categories (complete categories so the six-byte `maps/` comparison
/// cannot bypass policy). Switches are `(category prefix, value)`.
pub fn q2_download_allowed(
    name: &str,
    allow_download: i32,
    category_switches: &[(&str, i32)],
) -> bool {
    if name.contains("..") || name.starts_with('.') || !name.contains('/') {
        return false;
    }
    if !is_served_download_type(name)
        || validate_download_path(name).is_err()
        || allow_download == 0
    {
        return false;
    }
    let lower = name.to_lowercase();
    for (prefix, value) in category_switches {
        if lower.starts_with(prefix) && *value == 0 {
            return false;
        }
    }
    true
}

/// Convenience form with the four Q2 category switches.
pub fn q2_download_allowed_standard(
    name: &str,
    allow_download: i32,
    players: i32,
    models: i32,
    sounds: i32,
    maps: i32,
) -> bool {
    q2_download_allowed(
        name,
        allow_download,
        &[
            ("players/", players),
            ("models/", models),
            ("sound/", sounds),
            ("maps/", maps),
        ],
    )
}

/// `nativeAtoi` (`core/numeric.ts`): leading signed integer, else 0.
pub fn native_atoi(text: &str) -> i64 {
    let mut number: i64 = 0;
    let mut seen = false;
    let mut negative = false;
    let mut index = 0;
    let bytes = text.as_bytes();
    while index < bytes.len() && (bytes[index] == b' ' || bytes[index] == b'\t') {
        index += 1;
    }
    if index < bytes.len() && (bytes[index] == b'-' || bytes[index] == b'+') {
        negative = bytes[index] == b'-';
        index += 1;
    }
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        seen = true;
        number = number
            .saturating_mul(10)
            .saturating_add((bytes[index] - b'0') as i64);
        index += 1;
    }
    if !seen {
        return 0;
    }
    if negative {
        -number
    } else {
        number
    }
}

/// One `Q2PeerDownload` step.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DownloadEvent {
    pub percent: i32,
    pub bytes: Option<Vec<u8>>,
}

/// `Q2PeerDownload`: one peer owns its source file; reconnect/world
/// replacement cancels pending opens (`generation`) and one request
/// per peer may be outstanding (`opening`).
/// Block window is 65527 (channel capacity) independent of
/// `Q2DownloadSender`'s 32767 limit, so peer windowing is inline.
pub struct Q2PeerDownload {
    source: Vec<u8>,
    offset: usize,
    block_bytes: usize,
    ended: bool,
    generation: u64,
    opening: bool,
}

impl Q2PeerDownload {
    pub fn new() -> Self {
        Self {
            source: Vec::new(),
            offset: 0,
            block_bytes: 65527,
            ended: false,
            generation: 0,
            opening: false,
        }
    }

    pub fn revision(&self) -> u64 {
        self.generation
    }

    /// `begin`: parse the offset, enforce policy and single-flight,
    /// then install the sender (clamped to the source length).
    pub fn begin(
        &mut self,
        downloads: &dyn Q2ApplicationDownloads,
        name: &str,
        offset_text: Option<&str>,
    ) -> Option<Q2DownloadEvent> {
        let offset = native_atoi(offset_text.unwrap_or("0"));
        if offset < 0 || !downloads.allowed(name) {
            return Some(Q2DownloadEvent {
                percent: 0,
                bytes: None,
            });
        }
        if self.opening {
            return Some(Q2DownloadEvent {
                percent: 0,
                bytes: None,
            });
        }
        self.close();
        let generation = self.generation;
        self.opening = true;
        let source = downloads.open(name);
        self.opening = false;
        if generation != self.generation {
            return None;
        }
        let Some(bytes) = source else {
            return Some(Q2DownloadEvent {
                percent: 0,
                bytes: None,
            });
        };
        let length = bytes.len();
        let offset = (offset as usize).min(length);
        self.source = bytes;
        self.offset = offset;
        self.block_bytes = 65527;
        self.ended = false;
        self.next()
    }

    /// `next`: advance the 65527-byte block window.
    pub fn next(&mut self) -> Option<Q2DownloadEvent> {
        if self.ended || self.source.is_empty() && self.offset == 0 && self.block_bytes == 0 {
            return None;
        }
        if self.offset >= self.source.len() {
            // Empty source yields one empty block at 100% then ends.
            if self.source.is_empty() && !self.ended {
                self.ended = true;
                return Some(Q2DownloadEvent {
                    percent: 100,
                    bytes: Some(Vec::new()),
                });
            }
            return None;
        }
        let end = (self.offset + self.block_bytes).min(self.source.len());
        let bytes = self.source[self.offset..end].to_vec();
        self.offset = end;
        let percent = if self.source.is_empty() {
            100
        } else {
            ((self.offset * 100) / self.source.len()) as i32
        };
        if self.offset == self.source.len() {
            self.ended = true;
        }
        Some(Q2DownloadEvent {
            percent,
            bytes: Some(bytes),
        })
    }

    pub fn close(&mut self) {
        self.generation += 1;
        self.source = Vec::new();
        self.offset = 0;
        self.ended = false;
    }
}

impl Default for Q2PeerDownload {
    fn default() -> Self {
        Self::new()
    }
}

/// Client download seams (`Q2DownloadReceiver` constructor).
pub trait Q2ClientDownloadHost {
    fn exists(&self, path: &str) -> Result<bool, String>;
    fn command(&self, text: &str);
    fn print(&self, text: &str);
    fn permission(&self, _http: bool, _category: ClientDownloadCategory) -> bool {
        true
    }
    fn begin_request(&self, path: &str, resumed: i64);
}

/// Client block (`Q2DownloadBlock`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DownloadBlock {
    pub percent: i32,
    pub bytes: Option<Vec<u8>>,
}

/// `Q2DownloadReceiver`: native-leg state machine (HTTP host-side).
pub struct Q2DownloadReceiver<H: Q2ClientDownloadHost> {
    host: H,
    cancelled: bool,
    retired_block: bool,
    retry_requested: bool,
    generation: u64,
    pending: Option<Q2PendingDownload>,
    refused: HashSet<String>,
    state: Option<crate::net_q2_client::Q2ApplicationGameState>,
    resources: Option<std::vec::IntoIter<String>>,
    retry_path: Option<String>,
    received: HashMap<String, Vec<u8>>,
}

struct Q2PendingDownload {
    path: String,
    bytes: Vec<u8>,
    percent: i32,
}

impl<H: Q2ClientDownloadHost> Q2DownloadReceiver<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            cancelled: false,
            retired_block: false,
            retry_requested: false,
            generation: 0,
            pending: None,
            refused: HashSet::new(),
            state: None,
            resources: None,
            retry_path: None,
            received: HashMap::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.generation
    }

    pub fn progress(&self) -> Vec<ClientDownloadProgress> {
        let mut out = Vec::new();
        if let Some(pending) = &self.pending {
            out.push(ClientDownloadProgress {
                path: pending.path.clone(),
                http: false,
                received: pending.bytes.len() as i64,
                total: None,
                percent: Some(pending.percent as f64),
                phase: "running",
            });
        }
        out
    }

    pub fn cancel(&mut self) {
        if self.cancelled {
            return;
        }
        let waiting = self.pending.is_some();
        self.close();
        self.cancelled = true;
        self.retired_block = waiting;
    }

    pub fn retry(&mut self) {
        if self.retired_block {
            self.retry_requested = true;
            return;
        }
        self.close();
        self.cancelled = false;
    }

    /// `prepare`: walk config-listed resources and queue the first
    /// missing native download (`waiting`), else `ready`.
    pub fn prepare(
        &mut self,
        state: &crate::net_q2_client::Q2ApplicationGameState,
    ) -> Result<String, String> {
        if self.cancelled {
            return Ok("canceled".to_string());
        }
        if self.state.as_ref() != Some(state) {
            self.close();
            self.state = Some(state.clone());
        }
        if self.pending.is_some() {
            return Ok("waiting".to_string());
        }
        if self.resources.is_none() {
            let resources = q2_precache_resources(state);
            self.resources = Some(resources.into_iter());
        }
        let generation = self.generation;
        loop {
            let next = if let Some(path) = self.retry_path.take() {
                Some(path)
            } else {
                self.resources.as_mut().and_then(|iter| iter.next())
            };
            let Some(path) = next else {
                return Ok("ready".to_string());
            };
            if generation != self.generation {
                return Ok("canceled".to_string());
            }
            let installed = self.host.exists(&path).unwrap_or(false);
            if installed || self.refused.contains(&path) {
                continue;
            }
            if q2_client_resource_valid(&path).is_err() {
                let trimmed = path.chars().take(128).collect::<String>();
                self.host
                    .print(&format!("Refusing Q2 download of {trimmed}\n"));
                self.refused.insert(path);
                continue;
            }
            if !self.host.permission(false, category_of(&path)) {
                continue;
            }
            self.pending = Some(Q2PendingDownload {
                path: path.clone(),
                bytes: self.received.get(&path).cloned().unwrap_or_default(),
                percent: 0,
            });
            let resumed = self
                .pending
                .as_ref()
                .map(|p| p.bytes.len() as i64)
                .unwrap_or(0);
            self.host.begin_request(&path, resumed);
            return Ok("waiting".to_string());
        }
    }

    /// `receive`: append the block, request `nextdl`, complete at
    /// percent 100 (or a zero-length file at zero).
    pub fn receive(&mut self, block: &Q2DownloadBlock) -> Result<&'static str, String> {
        if self.retired_block {
            self.retired_block = false;
            if self.retry_requested {
                self.retry_requested = false;
                self.cancelled = false;
            }
            return Ok("complete");
        }
        let Some(pending) = self.pending.as_ref() else {
            return Ok("unsolicited");
        };
        let path = pending.path.clone();
        let current_percent = pending.percent;
        if !self.host.permission(false, category_of(&path)) {
            self.pending = None;
            return Ok("complete");
        }
        match &block.bytes {
            None => {
                self.host
                    .print(&format!("Server download unavailable: {path}\n"));
                self.refused.insert(path);
                self.pending = None;
                Ok("complete")
            }
            Some(bytes) => {
                let percent = block.percent;
                if percent < current_percent || percent > 100 {
                    return Err("Invalid Q2 download progress".to_string());
                }
                let pending = self.pending.as_mut().expect("pending checked");
                pending.bytes.extend_from_slice(bytes);
                pending.percent = percent;
                if percent == 100 || (bytes.is_empty() && pending.bytes.is_empty()) {
                    let staged = pending.bytes.clone();
                    self.received.insert(path, staged);
                    self.pending = None;
                    Ok("complete")
                } else {
                    if bytes.is_empty() {
                        return Err("Q2 download made no progress".to_string());
                    }
                    self.host.command("nextdl");
                    Ok("waiting")
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.retired_block = false;
        self.retry_requested = false;
        self.generation += 1;
        self.pending = None;
        self.resources = None;
        self.state = None;
        self.refused.clear();
        self.retry_path = None;
    }
}

/// `resources` walk over configstrings (map, models, sounds, images,
/// player skins, sky). Model skin/frame dependencies and BSP texture
/// entries require format parsers owned by `quake-formats` and are
/// omitted here; every config-listed resource is yielded.
pub fn q2_precache_resources(state: &crate::net_q2_client::Q2ApplicationGameState) -> Vec<String> {
    let layout = crate::net_q2_client::q2_application_layout(
        quake_network::q2_channel::Q2ChannelProtocolKind::Classic,
    );
    let mut resources = Vec::new();
    let config = |index: i32| {
        state
            .config_strings
            .get(&index)
            .cloned()
            .unwrap_or_default()
    };
    let count = |first: i32, max: i32| {
        let mut values = Vec::new();
        for index in 1..max {
            let value = config(first + index);
            if !value.is_empty() {
                values.push(value);
            }
        }
        values
    };
    let map = config(layout.models + 1);
    if !map.is_empty() {
        resources.push(map.clone());
    }
    for model in count(layout.models, layout.max_models) {
        if model != map && !model.starts_with('*') && !model.starts_with('#') {
            resources.push(model);
        }
    }
    for sound in count(layout.sounds, layout.max_sounds) {
        if !sound.starts_with('*') {
            resources.push(if let Some(hash) = sound.strip_prefix('#') {
                hash.to_string()
            } else {
                format!("sound/{sound}")
            });
        }
    }
    for image in count(layout.images, layout.max_images) {
        resources.push(if let Some(stripped) = image.strip_prefix('/') {
            stripped.to_string()
        } else {
            format!("pics/{image}.pcx")
        });
    }
    for slot in 0..256 {
        let value = config(layout.player_skins + slot);
        if value.is_empty() {
            continue;
        }
        let skin = value.split_once('\\').map(|(_, after)| after).unwrap_or("");
        let Some((model, name)) = skin.split_once('/') else {
            continue;
        };
        for suffix in ["tris.md2", "weapon.md2", "weapon.pcx"] {
            resources.push(format!("players/{model}/{suffix}"));
        }
        resources.push(format!("players/{model}/{name}.pcx"));
        resources.push(format!("players/{model}/{name}_i.pcx"));
    }
    for suffix in ["rt", "bk", "lf", "ft", "up", "dn"] {
        let sky = config(2);
        if !sky.is_empty() {
            resources.push(format!("env/{sky}{suffix}.tga"));
            resources.push(format!("env/{sky}{suffix}.pcx"));
        }
    }
    resources
}

/// `validate` (client-side asset whitelist).
pub fn q2_client_resource_valid(path: &str) -> Result<(), String> {
    validate_download_path(path)?;
    let lower = path.to_lowercase();
    let table: &[&str] = &[
        ".bsp", ".dm2", ".ent", ".md2", ".sp2", ".pcx", ".wav", ".tga", ".wal",
    ];
    if !table.iter().any(|suffix| lower.ends_with(suffix)) {
        return Err(format!("Q2 server requested a non-asset download: {path}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Q3 packages (`q3-downloads.ts`).
// ---------------------------------------------------------------------------

/// One mounted pak input (`Q3ApplicationPackages::open` leg).
pub struct Q3MountedPakInput {
    pub pak: Q3MountedPak,
    /// Lowercased member paths (`archive.entries` non-directory leg).
    pub members: Vec<String>,
}

/// `Q3ApplicationPackages`: native checksums/download paths refer
/// only to the selected mounts.
pub struct Q3ApplicationPackages {
    packs: Vec<Q3MountedPak>,
    references: Q3ContentReferences,
    members: HashMap<String, HashSet<String>>,
    /// `verified` (`Map<MountId, {size, mtimeNs, ctimeNs}>`): archives
    /// whose whole-file digest was verified for this exact stat.
    verified: HashMap<String, (i64, i64, i64)>,
}

impl Q3ApplicationPackages {
    pub fn open(inputs: Vec<Q3MountedPakInput>, checksum_feed: i64) -> Result<Self, String> {
        let packs: Vec<Q3MountedPak> = inputs.iter().map(|input| input.pak.clone()).collect();
        let references = Q3ContentReferences::new(packs.clone(), checksum_feed)?;
        let members = inputs
            .into_iter()
            .map(|input| {
                let set: HashSet<String> = input
                    .members
                    .into_iter()
                    .map(|path| path.to_lowercase())
                    .collect();
                (input.pak.mount_id.clone(), set)
            })
            .collect();
        Ok(Self {
            packs,
            references,
            members,
            verified: HashMap::new(),
        })
    }

    pub fn packs(&self) -> &[Q3MountedPak] {
        &self.packs
    }

    pub fn references(&self) -> &Q3ContentReferences {
        &self.references
    }

    pub fn collect(&mut self, opened: &[(ResourceProvenance, String)]) -> Result<(), String> {
        for (provenance, path) in opened {
            self.references.opened(provenance, path)?;
        }
        Ok(())
    }

    pub fn pure_checksum(&self, path: &str) -> Option<u32> {
        let lower = path.to_lowercase();
        self.packs
            .iter()
            .find(|pack| {
                self.members
                    .get(&pack.mount_id)
                    .is_some_and(|set| set.contains(&lower))
            })
            .map(|pack| pack.pack.pure_checksum)
    }

    pub fn pure_mount_policy(&self, server_checksums: &[i64]) -> Result<Vec<String>, String> {
        self.references.pure_mount_policy(server_checksums)
    }

    pub fn referenced_pure_command(&self, server_id: i32) -> String {
        self.references.referenced_pure_command(server_id)
    }

    /// `openDownload` name leg: the pack is identified by
    /// `{game}/{basename}.pk3` (case-insensitive).
    pub fn download_pack(&self, name: &str) -> Result<Option<&Q3MountedPak>, String> {
        check_q3_download_name(name)?;
        let lower = name.to_lowercase();
        Ok(self.packs.iter().find(|pack| {
            format!("{}/{}.pk3", pack.pack.game, pack.pack.basename).to_lowercase() == lower
        }))
    }

    /// `openDownload` verified-read leg: the mounted archive bytes are
    /// digest-verified against the mount identity and served as a
    /// chunked reader. `openSync`/`fstatSync`/`readSync` stay behind
    /// `source`; the size gate, `verified` cache skip and digest
    /// comparison run here exactly as in TS. Returns `None` when the
    /// name has no mounted pack or the archive size is not servable
    /// (the TS `null` cases); an unreadable or changed archive is an
    /// `Err` (the TS throw cases).
    pub fn open_download(
        &mut self,
        name: &str,
        source: &dyn Q3DownloadArchiveSource,
    ) -> Result<Option<Q3DownloadReadFile>, String> {
        let (mount_id, archive_digest, archive_path) = {
            let found = self.download_pack(name)?;
            match found {
                Some(pack) => (
                    pack.mount_id.clone(),
                    pack.archive_digest.clone(),
                    pack.pack.archive_path.clone(),
                ),
                None => return Ok(None),
            }
        };
        let Some(stat) = source.stat_archive(&archive_path)? else {
            return Err("Q3 download archive is missing".to_string());
        };
        if !stat.is_file || stat.size <= 0 || stat.size > 0x7fff_ffff {
            return Ok(None);
        }
        let Some(mut bytes) = source.read_archive(&archive_path)? else {
            return Err("Q3 download archive is missing".to_string());
        };
        if (bytes.len() as i64) < stat.size {
            return Err("Truncated mounted download".to_string());
        }
        bytes.truncate(stat.size as usize);
        let Some(after) = source.stat_archive(&archive_path)? else {
            return Err("Download archive changed after opening".to_string());
        };
        if after.size != stat.size
            || after.mtime_ns != stat.mtime_ns
            || after.ctime_ns != stat.ctime_ns
        {
            return Err("Download archive changed after opening".to_string());
        }
        let stamp = (stat.size, stat.mtime_ns, stat.ctime_ns);
        if self.verified.get(&mount_id) != Some(&stamp) {
            let hex = quake_foundation::sha256_hex(&bytes);
            if quake_contracts::content::create_content_digest(&hex) != archive_digest {
                return Err("Download archive changed after mount".to_string());
            }
            self.verified.insert(mount_id, stamp);
        }
        Ok(Some(Q3DownloadReadFile {
            size: stat.size,
            bytes,
            position: 0,
            closed: false,
        }))
    }
}

/// One mounted archive stat (`fstatSync(..., {bigint: true})` leg of
/// `openDownload`). The live host maps `size`/`mtimeNs`/`ctimeNs`
/// best-effort: `std` exposes no `ctime`, so the host mirrors the
/// modification time there (as `quake-content`'s `FileSource`
/// fingerprint does).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ArchiveStat {
    pub size: i64,
    pub mtime_ns: i64,
    pub ctime_ns: i64,
    pub is_file: bool,
}

/// Host seam for the mounted archive bytes behind `openDownload`
/// (`openSync`/`fstatSync`/`readSync` stay host-side, like the Q2
/// `open` seam; `None` means the archive is absent, which the
/// verified read reports as a throw-equivalent `Err` after the pack
/// lookup, never as the TS `null` return).
pub trait Q3DownloadArchiveSource {
    fn stat_archive(&self, archive_path: &str) -> Result<Option<Q3ArchiveStat>, String>;
    fn read_archive(&self, archive_path: &str) -> Result<Option<Vec<u8>>, String>;
}

/// `Q3DownloadReadFile`: a verified mounted archive served in chunks
/// (`size`, sequential `read`, idempotent `close`). The bytes are
/// pinned at open, so per-read change guards are vacuous; the digest
/// check at open pins them to the mount identity.
pub struct Q3DownloadReadFile {
    size: i64,
    bytes: Vec<u8>,
    position: usize,
    closed: bool,
}

impl Q3DownloadReadFile {
    pub fn size(&self) -> i64 {
        self.size
    }

    /// `read`: copy up to `target` bytes at the cursor and return the
    /// count (0 at end of file).
    pub fn read(&mut self, target: &mut [u8]) -> Result<usize, String> {
        if self.closed {
            return Err("Q3 download is closed".to_string());
        }
        let remaining = (self.size as usize).saturating_sub(self.position);
        let count = target.len().min(remaining);
        target[..count].copy_from_slice(&self.bytes[self.position..self.position + count]);
        self.position += count;
        Ok(count)
    }

    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Q3 client downloads (`q3-client-downloads.ts`).
// ---------------------------------------------------------------------------

/// `DownloadMounts` (`Pick<RemoteContentMounts, "selection" |
/// "writeRoot" | "baseWriteRoot">`): the selected Q3 mounts the
/// download path mapping runs over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3DownloadMounts {
    pub selection: RemoteContentSelection,
    pub write_root: String,
    pub base_write_root: String,
}

/// Lexical `resolve` normalization for the download root comparison
/// (`dirname(resolve(...))` in TS). Absolute roots are normalized
/// segment-wise; relative roots normalize without the shared cwd
/// prefix, which cancels in the equality check. The live host
/// supplies absolute roots (`gameDownloadDirectory`).
fn q3_normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if stack.last().is_some_and(|top| *top != "..") {
                    stack.pop();
                } else if !absolute {
                    stack.push("..");
                }
            }
            other => stack.push(other),
        }
    }
    if absolute {
        let mut out = String::from("/");
        out.push_str(&stack.join("/"));
        out
    } else if stack.is_empty() {
        ".".to_string()
    } else {
        stack.join("/")
    }
}

/// `basename` (`node:path` subset used for the physical directory
/// names in `q3DownloadPath`).
fn q3_path_basename(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.rfind('/') {
        None => trimmed.to_string(),
        Some(index) => trimmed[index + 1..].to_string(),
    }
}

/// `q3DownloadPath`: translate selected/base wire directories to
/// their mounted filesystem spelling.
pub fn q3_download_path(path: &str, owner: &Q3DownloadMounts) -> Result<String, String> {
    check_q3_download_name(path)?;
    if owner.selection.base != "q3-baseq3"
        || remote_path_dirname(&q3_normalize_path(&owner.write_root))
            != remote_path_dirname(&q3_normalize_path(&owner.base_write_root))
    {
        return Err("Q3 download roots must belong to the selected Q3 family".to_string());
    }
    let Some(separator) = path.find('/') else {
        return Ok(path.to_string());
    };
    let directory = path[..separator].to_lowercase();
    let physical = if directory == owner.selection.directory {
        Some(q3_path_basename(&owner.write_root))
    } else if directory == "baseq3" {
        Some(q3_path_basename(&owner.base_write_root))
    } else {
        None
    };
    let Some(physical) = physical else {
        return Ok(path.to_string());
    };
    let mapped = format!("{}{}", physical, &path[separator..]);
    check_q3_download_name(&mapped)?;
    Ok(mapped)
}

/// `PackageRequest`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PackageRequest {
    pub remote: String,
    pub local: String,
    pub checksum: u32,
}

/// Bindings seam (`Q3ApplicationDownloadBindings`).
pub trait Q3DownloadBindings {
    fn assert_current(&self) -> Result<(), String>;
    fn reliable(&self, text: &str);
    fn send_packet(&self);
    fn progress(&self, name: &str, count: i32, size: i32);
    fn reload_packages(&self) -> Result<(), String>;
    fn permission_package(&self) -> bool {
        true
    }
}

/// `compareQ3Packages` default capacity (`pure.ts`): the `begin`
/// list is truncated to this many characters before the pair split.
const Q3_PACKAGE_LIST_CAPACITY: usize = 1024;

/// `EventRing` capacity of the TS package queue (`4096`): `admit`
/// throws beyond this many live records instead of growing.
const Q3_PACKAGE_QUEUE_CAPACITY: usize = 4096;

/// `Q3ApplicationClientDownloads`: package queue over
/// `Q3ClientDownload` with staged temporary publication. Kernel
/// reliable commands (`download`/`nextdl`/`stopdl`) accumulate in
/// `reliable` for the network leg; archive checksum validation of
/// the staged bytes stays host-side.
pub struct Q3ApplicationClientDownloads {
    source: Q3ClientDownload,
    queue: std::collections::VecDeque<Q3PackageRequest>,
    current: Option<Q3PackageRequest>,
    size: i32,
    generation: u64,
    receiving: bool,
    paused: Option<Vec<Q3PackageRequest>>,
    staged: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    reliable: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    packets: std::sync::Arc<std::sync::Mutex<usize>>,
    published: std::sync::Arc<std::sync::Mutex<bool>>,
    advertised: std::sync::Arc<std::sync::Mutex<i64>>,
    sink_active: std::sync::Arc<std::sync::Mutex<bool>>,
    /// `(temporary, destination)` of the live request: the TS
    /// `current` the temporary/publication guards compare against.
    current_paths: std::sync::Arc<std::sync::Mutex<Option<(String, String)>>>,
}

impl Default for Q3ApplicationClientDownloads {
    fn default() -> Self {
        Self::new()
    }
}

impl Q3ApplicationClientDownloads {
    pub fn new() -> Self {
        Self {
            source: Q3ClientDownload::new(),
            queue: std::collections::VecDeque::new(),
            current: None,
            size: 0,
            generation: 0,
            receiving: false,
            paused: None,
            staged: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            reliable: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            packets: std::sync::Arc::new(std::sync::Mutex::new(0)),
            published: std::sync::Arc::new(std::sync::Mutex::new(false)),
            advertised: std::sync::Arc::new(std::sync::Mutex::new(0)),
            sink_active: std::sync::Arc::new(std::sync::Mutex::new(false)),
            current_paths: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    fn shim(&self) -> Q3SessionShim {
        Q3SessionShim {
            staged: self.staged.clone(),
            reliable: self.reliable.clone(),
            packets: self.packets.clone(),
            published: self.published.clone(),
            advertised: self.advertised.clone(),
            sink_active: self.sink_active.clone(),
            current_paths: self.current_paths.clone(),
        }
    }

    pub fn progress(&self) -> Vec<ClientDownloadProgress> {
        let mut out = Vec::new();
        let staged_len = self.staged.lock().expect("Q3 staged downloads").len() as i64;
        if let Some(current) = &self.current {
            out.push(ClientDownloadProgress {
                path: current.local.clone(),
                http: false,
                received: staged_len,
                total: Some(self.size as i64),
                percent: if self.size > 0 {
                    Some(staged_len as f64 * 100.0 / self.size as f64)
                } else {
                    None
                },
                phase: "running",
            });
        }
        let pending: Vec<_> = if let Some(paused) = &self.paused {
            paused.iter().collect()
        } else {
            self.queue.iter().collect()
        };
        for request in pending {
            out.push(ClientDownloadProgress {
                path: request.local.clone(),
                http: false,
                received: 0,
                total: None,
                percent: None,
                phase: "pending",
            });
        }
        out
    }

    /// Staged package bytes (published once the size validates).
    pub fn staged_bytes(&self) -> Vec<u8> {
        self.staged.lock().expect("Q3 staged downloads").clone()
    }

    /// Drain kernel reliable commands (`download`/`nextdl`/`stopdl`).
    pub fn take_reliable(&self) -> Vec<String> {
        std::mem::take(&mut *self.reliable.lock().expect("Q3 reliable queue"))
    }

    /// Drain queued send-packet requests.
    pub fn take_send_packets(&self) -> usize {
        std::mem::take(&mut *self.packets.lock().expect("Q3 packet queue"))
    }

    pub fn cancel<B: Q3DownloadBindings>(&mut self, bindings: &B) -> Result<(), String> {
        if self.paused.is_some() {
            return Ok(());
        }
        bindings.assert_current()?;
        let mut remaining = Vec::new();
        if let Some(current) = &self.current {
            remaining.push(current.clone());
        }
        remaining.extend(self.queue.iter().cloned());
        self.close();
        self.paused = Some(remaining);
        bindings.reliable("stopdl");
        bindings.send_packet();
        Ok(())
    }

    pub fn retry<B: Q3DownloadBindings>(&mut self, bindings: &B) -> Result<bool, String> {
        bindings.assert_current()?;
        if self.paused.is_none() || !bindings.permission_package() {
            return Ok(false);
        }
        let resumed = self.paused.take().expect("paused checked");
        if resumed.len() > Q3_PACKAGE_QUEUE_CAPACITY {
            return Err(format!(
                "Event ring capacity exhausted ({Q3_PACKAGE_QUEUE_CAPACITY} undrained records, batch of {}); drain before admitting more",
                resumed.len()
            ));
        }
        self.queue = resumed.into_iter().collect();
        self.start_next(bindings)
    }

    /// `begin`: build the download list from the server references.
    pub fn begin<B: Q3DownloadBindings>(
        &mut self,
        referenced: &[PureServerPak],
        loaded_checksums: &[u32],
        exists: &dyn Fn(&str) -> bool,
        bindings: &B,
    ) -> Result<bool, String> {
        bindings.assert_current()?;
        if self.receiving {
            return Err("Cannot replace Q3 downloads during block processing".to_string());
        }
        if !bindings.permission_package() {
            self.close();
            return Ok(false);
        }
        self.close();
        let list = compare_q3_packages(
            referenced,
            loaded_checksums,
            exists,
            true,
            Q3_PACKAGE_LIST_CAPACITY,
        )?;
        let loaded: HashSet<u32> = loaded_checksums.iter().copied().collect();
        let fields: Vec<&str> = list.split('@').collect();
        if fields.first() != Some(&"") || fields.len() % 2 != 1 {
            return Err("Incomplete Q3 package download list".to_string());
        }
        let mut index = 1;
        while index < fields.len() {
            let remote = fields[index];
            let local = fields[index + 1];
            check_q3_download_name(remote)?;
            check_q3_download_name(local)?;
            if remote.len() >= 64 {
                return Err("Q3 download name exceeds source server MAX_QPATH".to_string());
            }
            let matching: Vec<&PureServerPak> = referenced
                .iter()
                .filter(|value| {
                    value
                        .name
                        .as_deref()
                        .map(|name| format!("{name}.pk3") == remote)
                        .unwrap_or(false)
                        && !loaded.contains(&value.checksum)
                })
                .collect();
            let Some(pack) = matching.first() else {
                return Err("Q3 download pair has no server reference".to_string());
            };
            if matching.iter().any(|value| value.checksum != pack.checksum) {
                return Err(
                    "Q3 server references conflicting checksums for one download name".to_string(),
                );
            }
            if self.queue.len() >= Q3_PACKAGE_QUEUE_CAPACITY {
                return Err(format!(
                    "Event ring capacity exhausted ({Q3_PACKAGE_QUEUE_CAPACITY} undrained records); drain before admitting more"
                ));
            }
            self.queue.push_back(Q3PackageRequest {
                remote: remote.to_string(),
                local: local.to_string(),
                checksum: pack.checksum,
            });
            index += 2;
        }
        self.start_next(bindings)
    }

    fn start_next<B: Q3DownloadBindings>(&mut self, _bindings: &B) -> Result<bool, String> {
        let request = self.queue.pop_front();
        self.current = request.clone();
        self.size = 0;
        self.staged.lock().expect("Q3 staged downloads").clear();
        *self.published.lock().expect("Q3 published") = false;
        *self.advertised.lock().expect("Q3 advertised") = 0;
        *self.sink_active.lock().expect("Q3 sink active") = false;
        *self.current_paths.lock().expect("Q3 current paths") = request
            .as_ref()
            .map(|request| (format!("{}.tmp", request.local), request.local.clone()));
        let Some(request) = request else {
            return Ok(false);
        };
        let shim = self.shim();
        self.source.begin(&request.remote, &request.local, &shim)?;
        Ok(true)
    }

    pub fn publish_size<B: Q3DownloadBindings>(
        &mut self,
        size: i32,
        bindings: &B,
    ) -> Result<i32, String> {
        bindings.assert_current()?;
        // `this.sink !== null && size !== this.size` -> "Q3 download
        // size changed during transfer".
        let sink_active = *self.sink_active.lock().expect("Q3 sink active");
        if sink_active && size != self.size {
            return Err("Q3 download size changed during transfer".to_string());
        }
        self.size = size;
        *self.advertised.lock().expect("Q3 advertised") = size as i64;
        let shim = self.shim();
        Ok(self.source.publish_size(size, &shim))
    }

    /// `receive`: drive one download block through the kernel.
    pub fn receive<B: Q3DownloadBindings>(
        &mut self,
        block: i32,
        data: &[u8],
        is_error: Option<&str>,
        bindings: &B,
    ) -> Result<(), String> {
        if self.receiving {
            return Err("Q3 download block processing is already active".to_string());
        }
        if !bindings.permission_package() {
            self.cancel(bindings)?;
            return Ok(());
        }
        self.receiving = true;
        let generation = self.generation;
        let shim = self.shim();
        let result = self.source.receive(block, data, is_error, &shim);
        self.receiving = false;
        if let Err(error) = result {
            if self.paused.is_some() && generation != self.generation {
                return Ok(());
            }
            self.close();
            return Err(error);
        }
        // `DownloadSink::append` throws `Download exceeds expected
        // size` on the block that overflows `maximumBytes` (the
        // advertised size); the shim closure is infallible, so the
        // bound is enforced here on the same block.
        let sink_active = *self.sink_active.lock().expect("Q3 sink active");
        let staged_bytes = self.staged.lock().expect("Q3 staged downloads").len() as i64;
        if sink_active && staged_bytes > self.size as i64 {
            if self.paused.is_some() && generation != self.generation {
                return Ok(());
            }
            self.close();
            return Err("Download exceeds expected size".to_string());
        }
        if *self.published.lock().expect("Q3 published") {
            *self.published.lock().expect("Q3 published") = false;
            self.current = None;
            if self.start_next(bindings)? {
                return Ok(());
            }
            let generation = self.generation;
            bindings.reload_packages()?;
            bindings.assert_current()?;
            if generation != self.generation {
                return Err("Q3 downloads retired during filesystem refresh".to_string());
            }
            bindings.reliable("donedl");
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.paused = None;
        self.generation += 1;
        self.source.close();
        self.current = None;
        self.queue.clear();
        self.size = 0;
        self.staged.lock().expect("Q3 staged downloads").clear();
        *self.published.lock().expect("Q3 published") = false;
        *self.advertised.lock().expect("Q3 advertised") = 0;
        *self.sink_active.lock().expect("Q3 sink active") = false;
        *self.current_paths.lock().expect("Q3 current paths") = None;
        self.reliable.lock().expect("Q3 reliable queue").clear();
        *self.packets.lock().expect("Q3 packet queue") = 0;
    }
}

/// `Q3ApplicationClientDownloads` bindings shim over the kernel:
/// temporary bytes stage in shared memory; open/publication validate
/// against the live request and the advertised size before flipping
/// `published` (archive checksum validation is host-side over
/// `staged_bytes`).
struct Q3SessionShim {
    staged: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    reliable: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    packets: std::sync::Arc<std::sync::Mutex<usize>>,
    published: std::sync::Arc<std::sync::Mutex<bool>>,
    advertised: std::sync::Arc<std::sync::Mutex<i64>>,
    sink_active: std::sync::Arc<std::sync::Mutex<bool>>,
    current_paths: std::sync::Arc<std::sync::Mutex<Option<(String, String)>>>,
}

impl Q3ClientDownloadBindings for Q3SessionShim {
    fn assert_current(&self) -> Result<(), String> {
        Ok(())
    }

    fn open_temporary(&self, path: &str) -> Result<Option<Box<dyn FnMut(&[u8]) + Send>>, String> {
        let expected = self.current_paths.lock().expect("Q3 current paths").clone();
        let Some((temporary, _)) = expected else {
            return Err("Unexpected Q3 download temporary request".to_string());
        };
        let advertised = *self.advertised.lock().expect("Q3 advertised");
        if path != temporary || advertised <= 0 {
            return Err("Unexpected Q3 download temporary request".to_string());
        }
        *self.sink_active.lock().expect("Q3 sink active") = true;
        let staged = self.staged.clone();
        Ok(Some(Box::new(move |bytes: &[u8]| {
            staged
                .lock()
                .expect("Q3 staged downloads")
                .extend_from_slice(bytes);
        })))
    }

    fn publish_temporary(&self, temporary: &str, destination: &str) -> Result<(), String> {
        let expected = self.current_paths.lock().expect("Q3 current paths").clone();
        let Some((expected_tmp, expected_dest)) = expected else {
            return Err("Q3 download publication does not match the current package".to_string());
        };
        let sink_active = *self.sink_active.lock().expect("Q3 sink active");
        if temporary != expected_tmp || destination != expected_dest || !sink_active {
            return Err("Q3 download publication does not match the current package".to_string());
        }
        let staged = self.staged.lock().expect("Q3 staged downloads").len() as i64;
        let advertised = *self.advertised.lock().expect("Q3 advertised");
        if staged != advertised {
            return Err("Q3 download ended before its advertised size".to_string());
        }
        *self.sink_active.lock().expect("Q3 sink active") = false;
        *self.current_paths.lock().expect("Q3 current paths") = None;
        *self.published.lock().expect("Q3 published") = true;
        Ok(())
    }

    fn reliable(&self, text: &str) {
        self.reliable
            .lock()
            .expect("Q3 reliable queue")
            .push(text.to_string());
    }

    fn send_packet(&self) {
        *self.packets.lock().expect("Q3 packet queue") += 1;
    }

    fn progress(&self, _name: &str, _count: i32, _size: i32) {}
}
