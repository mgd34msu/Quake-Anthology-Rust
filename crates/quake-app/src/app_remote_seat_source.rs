// NEEDS-LIB-REGISTRATION: pub mod app_remote_seat_source; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote seat source live layer.
//! Port of `src/app/bootstrap/remote-seat-source.ts`
//! (`RemoteSeatSource`, `RemoteSeatPresentation`, `RemoteSeatNetwork`,
//! `RemoteSeatSourceOptions`/`Hooks`).
//!
//! The host owns client networks, transports, content mounts and
//! download receivers. This module owns family/address validation,
//! content-selection mapping, download generation guards, Q1 seat
//! defaults, pure-check messaging and the close/retire state.

/// Remote seat family (`family` in TS options).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteSeatFamily {
    Unified,
    Q1,
    Qw,
    Q2,
    Q3,
}

impl RemoteSeatFamily {
    pub fn name(self) -> &'static str {
        match self {
            RemoteSeatFamily::Unified => "unified",
            RemoteSeatFamily::Q1 => "q1",
            RemoteSeatFamily::Qw => "qw",
            RemoteSeatFamily::Q2 => "q2",
            RemoteSeatFamily::Q3 => "q3",
        }
    }
}

/// Remote address (`ApplicationNetworkAddress` subset: kind gate).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteAddress {
    pub kind: String,
}

/// One download progress row (`ClientDownloadProgress`).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteDownloadProgress {
    pub name: String,
    pub count: i64,
    pub size: i64,
}

/// Family/address/download-policy gate (constructor throws in TS).
pub fn validate_remote_seat(
    family: RemoteSeatFamily,
    address_kind: &str,
    download_permission_present: bool,
) -> Result<(), String> {
    match family {
        RemoteSeatFamily::Qw => {
            if address_kind == "ipx" {
                return Err("QuakeWorld requires UDP".to_string());
            }
        }
        RemoteSeatFamily::Q3 => {
            if address_kind != "ipv4" && address_kind != "ipx" {
                return Err("Native Q3 remote requires IPv4".to_string());
            }
        }
        RemoteSeatFamily::Q2 => {
            if !download_permission_present {
                return Err("Q2 remote client has no download policy".to_string());
            }
        }
        _ => {}
    }
    Ok(())
}

/// Q2 content id (`q2-rerelease-baseq2` vs `q2-classic-baseq2`).
pub fn q2_content_id(protocol_kind: &str) -> &'static str {
    match protocol_kind {
        "q2-rerelease" | "q2-kex" | "q2-kex-demo" => "q2-rerelease-baseq2",
        _ => "q2-classic-baseq2",
    }
}

/// QW content id (`q1-quakeworld`).
pub fn qw_content_id() -> &'static str {
    "q1-quakeworld"
}

/// Q3 content id from `fs_game` (`baseq3` default).
pub fn q3_content_id(fs_game: Option<&str>) -> String {
    format!("q3-{}", fs_game.unwrap_or("baseq3"))
}

/// Q1 seat name (`name` cvar or `Player`).
pub fn q1_seat_name(name_cvar: &str) -> String {
    if name_cvar.is_empty() {
        "Player".to_string()
    } else {
        name_cvar.to_string()
    }
}

/// Missing-packages notice (empty when nothing is missing).
pub fn missing_packages_notice(missing: &[String]) -> Option<String> {
    if missing.is_empty() {
        None
    } else {
        Some(format!(
            "Missing server packages: {}\nDownloads are disabled. Enable cl_allowDownload to download server packages.\n",
            missing.join(", ")
        ))
    }
}

/// `RemoteSeatSource` lifecycle state (`closed`/`closing`/`allSkins`).
#[derive(Clone, Debug)]
pub struct RemoteSeatSource {
    family: RemoteSeatFamily,
    qport: i64,
    address: RemoteAddress,
    download_permission_present: bool,
    download_generation: u64,
    closed: bool,
    closing: bool,
    qw_downloads: bool,
    q3_downloads: bool,
    q3_connection_generation: Option<u64>,
    q3_content_present: bool,
    pure_command: Option<String>,
    all_skins: String,
    downloads: Vec<RemoteDownloadProgress>,
    retry_requested: bool,
}

impl RemoteSeatSource {
    pub fn new(
        family: RemoteSeatFamily,
        qport: i64,
        address: RemoteAddress,
        download_permission_present: bool,
    ) -> Result<Self, String> {
        validate_remote_seat(family, &address.kind, download_permission_present)?;
        Ok(Self {
            family,
            qport,
            address,
            download_permission_present,
            download_generation: 0,
            closed: false,
            closing: false,
            qw_downloads: false,
            q3_downloads: false,
            q3_connection_generation: None,
            q3_content_present: false,
            pure_command: None,
            all_skins: String::new(),
            downloads: Vec::new(),
            retry_requested: false,
        })
    }

    pub fn family(&self) -> RemoteSeatFamily {
        self.family
    }

    pub fn qport(&self) -> i64 {
        self.qport
    }

    pub fn address(&self) -> &RemoteAddress {
        &self.address
    }

    pub fn download_permission_present(&self) -> bool {
        self.download_permission_present
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// `assertOpen` (`Remote seat source is retired`).
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Remote seat source is retired".to_string())
        } else {
            Ok(())
        }
    }

    pub fn set_all_skins(&mut self, value: String) {
        self.all_skins = value;
    }

    pub fn all_skins(&self) -> &str {
        &self.all_skins
    }

    /// `pureCommand(serverId)`: `null` without Q3 content.
    pub fn pure_command(&self) -> Option<&str> {
        self.pure_command.as_deref()
    }

    pub fn set_pure_command(&mut self, command: Option<String>) {
        self.pure_command = command;
    }

    pub fn download_progress(&self) -> &[RemoteDownloadProgress] {
        &self.downloads
    }

    pub fn set_download_progress(&mut self, progress: Vec<RemoteDownloadProgress>) {
        self.downloads = progress;
    }

    /// `cancelDownloads` (Q2 remote + QW/Q3 receivers).
    pub fn cancel_downloads(&mut self) {
        self.downloads.clear();
    }

    /// `retryDownloads` (records the retry signal for the host).
    pub fn retry_downloads(&mut self) {
        self.retry_requested = true;
    }

    pub fn retry_requested(&self) -> bool {
        self.retry_requested
    }

    /// `requireQwDownloads` (`QW download before serverdata`).
    pub fn require_qw_downloads(&self) -> Result<(), String> {
        if self.qw_downloads {
            Ok(())
        } else {
            Err("QW download before serverdata".to_string())
        }
    }

    /// `requireQ3Downloads` (`Q3 download has no content owner`).
    pub fn require_q3_downloads(&self) -> Result<(), String> {
        if self.q3_downloads {
            Ok(())
        } else {
            Err("Q3 download has no content owner".to_string())
        }
    }

    pub fn mark_qw_downloads(&mut self, present: bool) {
        self.qw_downloads = present;
    }

    pub fn mark_q3_downloads(&mut self, present: bool) {
        self.q3_downloads = present;
    }

    pub fn mark_q3_content(&mut self, present: bool) {
        self.q3_content_present = present;
    }

    /// Capture the download generation (prepare/close invalidation).
    pub fn download_generation(&self) -> u64 {
        self.download_generation
    }

    pub fn is_current(&self, generation: u64) -> bool {
        !self.closed && generation == self.download_generation
    }

    /// `assertCurrent` for QW directory selection.
    pub fn assert_current(&self, generation: u64) -> Result<(), String> {
        if self.is_current(generation) {
            Ok(())
        } else {
            Err("QW directory selection was cancelled".to_string())
        }
    }

    pub fn set_q3_connection_generation(&mut self, generation: Option<u64>) {
        self.q3_connection_generation = generation;
    }

    /// Q3 package-download connection guard.
    pub fn q3_assert_current(&self, generation: u64) -> Result<(), String> {
        self.assert_open()?;
        if self.family != RemoteSeatFamily::Q3 || self.q3_connection_generation != Some(generation) {
            return Err("Q3 package download belongs to a retired connection".to_string());
        }
        Ok(())
    }

    /// `closeQwDownloads` bumps the generation and drops the receiver.
    pub fn close_qw_downloads(&mut self) {
        self.download_generation += 1;
        self.qw_downloads = false;
    }

    pub fn close_q3_downloads(&mut self) {
        self.q3_downloads = false;
    }

    /// `close` (idempotent; `closed` + receiver/content teardown flag).
    pub fn close(&mut self) {
        if self.closing {
            return;
        }
        self.closed = true;
        self.closing = true;
        self.close_qw_downloads();
        self.close_q3_downloads();
        self.q3_content_present = false;
        self.pure_command = None;
    }
}
