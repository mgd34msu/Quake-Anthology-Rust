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

use std::collections::{BTreeMap, HashMap, HashSet};

use quake_network::common_kernels::is_served_download_type;
use quake_network::q2_server_messages::Q2DownloadSender;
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
    fn permission(&self, http: bool, category: ClientDownloadCategory) -> bool {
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
        drop(pending);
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
}

// ---------------------------------------------------------------------------
// Q3 client downloads (`q3-client-downloads.ts`).
// ---------------------------------------------------------------------------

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

const Q3_PACKAGE_LIST_CAPACITY: usize = 65536;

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
        }
    }

    fn shim(&self) -> Q3SessionShim {
        Q3SessionShim {
            staged: self.staged.clone(),
            reliable: self.reliable.clone(),
            packets: self.packets.clone(),
            published: self.published.clone(),
            advertised: self.advertised.clone(),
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
                total: if self.size > 0 {
                    Some(self.size as i64)
                } else {
                    None
                },
                percent: if self.size > 0 {
                    Some(staged_len as f64 * 100.0 / self.size as f64)
                } else {
                    None
                },
                phase: "running",
            });
        }
        let Some(pending) = &self.paused else {
            return out;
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
        self.queue = resumed.into_iter().collect();
        Ok(self.start_next(bindings)?)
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
            self.queue.push_back(Q3PackageRequest {
                remote: remote.to_string(),
                local: local.to_string(),
                checksum: pack.checksum,
            });
            index += 2;
        }
        self.start_next(bindings)
    }

    fn start_next<B: Q3DownloadBindings>(&mut self, bindings: &B) -> Result<bool, String> {
        let request = self.queue.pop_front();
        self.current = request.clone();
        self.size = 0;
        self.staged.lock().expect("Q3 staged downloads").clear();
        *self.published.lock().expect("Q3 published") = false;
        *self.advertised.lock().expect("Q3 advertised") = 0;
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
        self.reliable.lock().expect("Q3 reliable queue").clear();
        *self.packets.lock().expect("Q3 packet queue") = 0;
    }
}

/// `Q3ApplicationClientDownloads` bindings shim over the kernel:
/// temporary bytes stage in shared memory; publication validates
/// the advertised size before flipping `published` (archive checksum
/// validation is host-side).
struct Q3SessionShim {
    staged: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    reliable: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    packets: std::sync::Arc<std::sync::Mutex<usize>>,
    published: std::sync::Arc<std::sync::Mutex<bool>>,
    advertised: std::sync::Arc<std::sync::Mutex<i64>>,
}

impl Q3ClientDownloadBindings for Q3SessionShim {
    fn assert_current(&self) -> Result<(), String> {
        Ok(())
    }

    fn open_temporary(&self, _path: &str) -> Result<Option<Box<dyn FnMut(&[u8]) + Send>>, String> {
        let staged = self.staged.clone();
        Ok(Some(Box::new(move |bytes: &[u8]| {
            staged
                .lock()
                .expect("Q3 staged downloads")
                .extend_from_slice(bytes);
        })))
    }

    fn publish_temporary(&self, _temporary: &str, _destination: &str) -> Result<(), String> {
        let staged = self.staged.lock().expect("Q3 staged downloads").len() as i64;
        let advertised = *self.advertised.lock().expect("Q3 advertised");
        if advertised > 0 && staged != advertised {
            return Err("Q3 download ended before its advertised size".to_string());
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    struct MemoryDownloads {
        files: HashMap<String, Vec<u8>>,
        allowed: bool,
    }

    impl Q2ApplicationDownloads for MemoryDownloads {
        fn http_server(&self) -> Option<String> {
            None
        }
        fn allowed(&self, name: &str) -> bool {
            self.allowed && !name.contains("..")
        }
        fn open(&self, name: &str) -> Option<Vec<u8>> {
            self.files.get(name).cloned()
        }
    }

    #[test]
    fn peer_download_windows() {
        let data: Vec<u8> = (0..70000u32).map(|i| (i % 251) as u8).collect();
        let mut downloads = MemoryDownloads {
            files: HashMap::new(),
            allowed: true,
        };
        downloads.files.insert("models/a.md2".to_string(), data);
        let mut peer = Q2PeerDownload::new();
        let first = peer.begin(&downloads, "models/a.md2", Some("0")).unwrap();
        assert_eq!(first.bytes.as_ref().map(|bytes| bytes.len()), Some(65527));
        let second = peer.next().unwrap();
        assert_eq!(second.bytes.as_ref().map(|bytes| bytes.len()), Some(4473));
        assert_eq!(second.percent, 100);
        assert!(peer.begin(&downloads, "../evil", None).is_some());
        assert_eq!(native_atoi("  -12ab"), -12);
        assert_eq!(native_atoi("xyz"), 0);
    }

    #[test]
    fn allowed_policy() {
        assert!(q2_download_allowed_standard("models/a.md2", 1, 1, 1, 1, 1));
        assert!(!q2_download_allowed_standard("models/a.md2", 0, 1, 1, 1, 1));
        assert!(!q2_download_allowed_standard("models/a.md2", 1, 1, 0, 1, 1));
        assert!(!q2_download_allowed_standard("server.cfg", 1, 1, 1, 1, 1));
        assert!(!q2_download_allowed_standard("../x/y.md2", 1, 1, 1, 1, 1));
    }

    #[test]
    fn client_policy() {
        let q2 = ClientDownloadCvars::q2(1, 1, 1);
        assert!(q2.allows(&ClientDownloadRequest {
            http: true,
            category: ClientDownloadCategory::Map
        }));
        let no_http = ClientDownloadCvars::q2(1, 0, 1);
        assert!(!no_http.allows(&ClientDownloadRequest {
            http: true,
            category: ClientDownloadCategory::Map
        }));
        assert!(no_http.allows(&ClientDownloadRequest {
            http: false,
            category: ClientDownloadCategory::Map
        }));
        let off = ClientDownloadCvars::q2(0, 1, 1);
        assert!(!off.allows(&ClientDownloadRequest {
            http: false,
            category: ClientDownloadCategory::Picture
        }));
        assert_eq!(category_of("maps/base1.bsp"), ClientDownloadCategory::Map);
        assert_eq!(category_of("data.pak"), ClientDownloadCategory::Package);
    }

    struct NullDownloadHost {
        files: HashSet<String>,
        commands: Vec<String>,
        prints: Vec<String>,
    }

    impl Q2ClientDownloadHost for NullDownloadHost {
        fn exists(&self, path: &str) -> Result<bool, String> {
            Ok(self.files.contains(path))
        }
        fn command(&self, text: &str) {
            let _ = text;
        }
        fn print(&self, text: &str) {
            let _ = text;
        }
        fn begin_request(&self, path: &str, resumed: i64) {
            let _ = (path, resumed);
        }
    }

    #[test]
    fn receiver_queues_first_missing_resource() {
        let host = NullDownloadHost {
            files: HashSet::new(),
            commands: Vec::new(),
            prints: Vec::new(),
        };
        let mut receiver = Q2DownloadReceiver::new(host);
        let mut state = crate::net_q2_client::Q2ApplicationGameState {
            server_count: 100,
            config_strings: BTreeMap::new(),
            baselines: BTreeMap::new(),
        };
        state.config_strings.insert(33, "maps/test.bsp".to_string());
        let preparation = receiver.prepare(&state).unwrap();
        assert_eq!(preparation, "waiting");
        assert_eq!(receiver.progress().len(), 1);
        assert_eq!(receiver.progress()[0].path, "maps/test.bsp");
    }
}
