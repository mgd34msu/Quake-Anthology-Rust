// NEEDS-LIB-REGISTRATION: pub mod app_remote_seat_source; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote seat source live layer.
//! Port of `src/app/bootstrap/remote-seat-source.ts`
//! (`RemoteSeatSource`, `RemoteSeatPresentation`, `RemoteSeatNetwork`,
//! `RemoteSeatSourceOptions`/`Hooks`).
//!
//! The host owns client networks, transports, content mounts and
//! download receivers. This module owns family/address validation,
//! per-family constructor wiring facts, content-selection mapping,
//! the QW/Q3 download preparation guards (`prepareQwDownloads` /
//! `prepareQ3Downloads`, split into begin/finish steps so the host
//! runs its async content selection between them), the Q3 world
//! content swap (`loadQ3World`), pure-check messaging and the
//! close/retire state.

use crate::app_options::ApplicationOptions;
use crate::net_q2_client::Q2ApplicationGameState;
use crate::net_q3_client::{q3_info_value, Q3ClientContent};
use crate::sim_remote_families::Q1RemoteWorld;
use quake_contracts::session::SimulationOutput;
use quake_network::q3_pak_references::ServerPakSet;
use quake_network::q3_pure::{compare_q3_packages, ServerPak as PureServerPak};

/// Faithful download progress row (`ClientDownloadProgress`).
pub use crate::net_downloads_app::ClientDownloadProgress as RemoteSeatDownloadProgress;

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

    /// Parse a TS family string (`unified`/`q1`/`qw`/`q2`/`q3`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "unified" => Some(RemoteSeatFamily::Unified),
            "q1" => Some(RemoteSeatFamily::Q1),
            "qw" => Some(RemoteSeatFamily::Qw),
            "q2" => Some(RemoteSeatFamily::Q2),
            "q3" => Some(RemoteSeatFamily::Q3),
            _ => None,
        }
    }
}

/// Remote address (`ApplicationNetworkAddress` subset: kind gate).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteAddress {
    pub kind: String,
}

/// One download progress row (`ClientDownloadProgress` name/count/size
/// shorthand kept for the earlier staged API).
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
        RemoteSeatFamily::Q2 if !download_permission_present => {
            return Err("Q2 remote client has no download policy".to_string());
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

/// Missing-packages print text (`prepareQ3Downloads` in TS): `missing`
/// is the verbatim `compareQ3Packages` string, printed only when
/// non-empty.
pub fn missing_packages_message(missing: &str) -> Option<String> {
    if missing.is_empty() {
        None
    } else {
        Some(format!(
            "Missing server packages: {missing}\nDownloads are disabled. Enable cl_allowDownload to download server packages.\n"
        ))
    }
}

// ---------------------------------------------------------------------------
// Content selection (`remoteContentSelection` call sites in TS: the Q2
// `prepareServerData` leg, `prepareQwDownloads` and
// `prepareQ3Downloads`).
// ---------------------------------------------------------------------------

/// One remote content selection (`RemoteContentSelection`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteContentSelection {
    pub base: String,
    pub directory: String,
}

/// `remoteContentSelection(base, gameDirectory)`.
pub fn remote_content_selection(
    base: &str,
    game_directory: &str,
) -> Result<RemoteContentSelection, String> {
    let (base, directory) =
        quake_content::catalog_index::remote_content_selection(base, game_directory)?;
    Ok(RemoteContentSelection { base, directory })
}

/// Q2 `prepareServerData` selection: rerelease vs classic base from
/// the live protocol kind, game directory from the server data.
pub fn q2_remote_selection(
    protocol_kind: &str,
    gamedir: &str,
) -> Result<RemoteContentSelection, String> {
    remote_content_selection(q2_content_id(protocol_kind), gamedir)
}

/// QW `prepareQwDownloads` selection (`q1-quakeworld` + server-data
/// game directory).
pub fn qw_remote_selection(game_directory: &str) -> Result<RemoteContentSelection, String> {
    remote_content_selection(qw_content_id(), game_directory)
}

/// Q3 `prepareQ3Downloads` selection: constant `q3-baseq3` base,
/// directory from the `fs_game` systeminfo value (`baseq3` when
/// empty, mirroring `q3InfoValue(...) || "baseq3"` in TS).
pub fn q3_remote_selection(game_state_info: &str) -> Result<RemoteContentSelection, String> {
    let fs_game = q3_info_value(game_state_info, "fs_game");
    let directory = if fs_game.is_empty() {
        "baseq3"
    } else {
        fs_game.as_str()
    };
    remote_content_selection("q3-baseq3", directory)
}

// ---------------------------------------------------------------------------
// Constructor wiring (`RemoteSeatSourceOptions` per-family legs: the
// presentation/network unions, cvar reads and host seams). Live
// presentation and network objects stay host-owned; this module owns
// their kind tags and the wiring facts the constructor fixes.
// ---------------------------------------------------------------------------

/// Presentation union member (`RemoteSeatPresentation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteSeatPresentationKind {
    Unified,
    Q1,
    Qw,
    Q2,
    Q3,
}

impl RemoteSeatPresentationKind {
    pub fn from_family(family: RemoteSeatFamily) -> Self {
        match family {
            RemoteSeatFamily::Unified => RemoteSeatPresentationKind::Unified,
            RemoteSeatFamily::Q1 => RemoteSeatPresentationKind::Q1,
            RemoteSeatFamily::Qw => RemoteSeatPresentationKind::Qw,
            RemoteSeatFamily::Q2 => RemoteSeatPresentationKind::Q2,
            RemoteSeatFamily::Q3 => RemoteSeatPresentationKind::Q3,
        }
    }

    /// TS class name.
    pub fn class_name(self) -> &'static str {
        match self {
            RemoteSeatPresentationKind::Unified => "UnifiedRemotePresentation",
            RemoteSeatPresentationKind::Q1 => "Q1RemotePresentation",
            RemoteSeatPresentationKind::Qw => "QwRemotePresentation",
            RemoteSeatPresentationKind::Q2 => "Q2RemotePresentation",
            RemoteSeatPresentationKind::Q3 => "Q3RemotePresentation",
        }
    }
}

/// Network union member (`RemoteSeatNetwork`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteSeatNetworkKind {
    Unified,
    Q1,
    Qw,
    Q2,
    Q3,
}

impl RemoteSeatNetworkKind {
    pub fn from_family(family: RemoteSeatFamily) -> Self {
        match family {
            RemoteSeatFamily::Unified => RemoteSeatNetworkKind::Unified,
            RemoteSeatFamily::Q1 => RemoteSeatNetworkKind::Q1,
            RemoteSeatFamily::Qw => RemoteSeatNetworkKind::Qw,
            RemoteSeatFamily::Q2 => RemoteSeatNetworkKind::Q2,
            RemoteSeatFamily::Q3 => RemoteSeatNetworkKind::Q3,
        }
    }

    /// TS class name.
    pub fn class_name(self) -> &'static str {
        match self {
            RemoteSeatNetworkKind::Unified => "UnifiedClientNetwork",
            RemoteSeatNetworkKind::Q1 => "Q1ClientNetwork",
            RemoteSeatNetworkKind::Qw => "QwClientNetwork",
            RemoteSeatNetworkKind::Q2 => "Q2ClientNetwork",
            RemoteSeatNetworkKind::Q3 => "Q3ClientNetwork",
        }
    }
}

/// Q1 network seat descriptor (read eagerly in the TS constructor:
/// `name`/`color` cvars, empty spawn parameters, no extension flags).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteQ1Seat {
    pub name: String,
    pub color: i64,
    pub spawn_parameters: String,
    pub extension_flags: Option<i64>,
}

/// Build the Q1 seat descriptor (`color` defaults to 0 when unset).
pub fn q1_seat(name_cvar: &str, color_cvar: Option<i64>) -> RemoteQ1Seat {
    RemoteQ1Seat {
        name: q1_seat_name(name_cvar),
        color: color_cvar.unwrap_or(0),
        spawn_parameters: String::new(),
        extension_flags: None,
    }
}

/// QW camera cvar read lazily by the presentation (`cl_hightrack`).
pub const QW_HIGHTRACK_CVAR: &str = "cl_hightrack";
/// QW camera cvar read lazily by the presentation (`cl_chasecam`).
pub const QW_CHASECAM_CVAR: &str = "cl_chasecam";
/// QW skin cvar read lazily by the presentation/receiver (`noskins`).
pub const QW_NOSKINS_CVAR: &str = "noskins";
/// QW skin cvar read lazily by the presentation (`baseskin`).
pub const QW_BASESKIN_CVAR: &str = "baseskin";
/// Q3 timescale cvar read lazily by the presentation (`timescale`).
pub const Q3_TIMESCALE_CVAR: &str = "timescale";
/// Q3 time-nudge cvar read lazily by the presentation (`cl_timeNudge`).
pub const Q3_TIME_NUDGE_CVAR: &str = "cl_timeNudge";

/// Per-family constructor wiring facts. Lazy cvar closures in TS
/// (`cameraOptions`, `skinOptions`, `timescale`, `timeNudge`,
/// `userinfo`) are recorded by cvar name above; only the Q1 seat and
/// the unified user-content root are resolved eagerly.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteSeatWiring {
    pub presentation: RemoteSeatPresentationKind,
    pub network: RemoteSeatNetworkKind,
    /// Unified `ModUserFiles` root (`options().userContentRoot`
    /// falling back to the default user content root).
    pub user_content_root: Option<String>,
    /// QW network runs over `transport.udpSocket()`.
    pub transport_udp_socket: bool,
    /// Q1-world refresh flag (`loadQ1World(world, true)` for QW,
    /// `false` for Q1; absent for the other families).
    pub load_q1_refresh: Option<bool>,
    /// Userinfo source tag: `info-string` (UserInfo cvars),
    /// `propagated-client-userinfo` (QW) or `seat` (Q1).
    pub userinfo: &'static str,
    /// Q3 presentation binds collision-map settings.
    pub bind_collision_settings: bool,
    /// Q2 presentation receives the host cinematic owner.
    pub cinematic: bool,
    /// Eager Q1 seat descriptor.
    pub q1_seat: Option<RemoteQ1Seat>,
}

/// Resolve the constructor wiring for one family.
pub fn remote_seat_wiring(
    family: RemoteSeatFamily,
    user_content_root: Option<&str>,
    default_user_content_root: &str,
    q1_name_cvar: &str,
    q1_color_cvar: Option<i64>,
) -> RemoteSeatWiring {
    let presentation = RemoteSeatPresentationKind::from_family(family);
    let network = RemoteSeatNetworkKind::from_family(family);
    let mut wiring = RemoteSeatWiring {
        presentation,
        network,
        user_content_root: None,
        transport_udp_socket: false,
        load_q1_refresh: None,
        userinfo: "info-string",
        bind_collision_settings: false,
        cinematic: false,
        q1_seat: None,
    };
    match family {
        RemoteSeatFamily::Unified => {
            wiring.user_content_root = Some(
                user_content_root
                    .unwrap_or(default_user_content_root)
                    .to_string(),
            );
        }
        RemoteSeatFamily::Qw => {
            wiring.transport_udp_socket = true;
            wiring.load_q1_refresh = Some(true);
            wiring.userinfo = "propagated-client-userinfo";
        }
        RemoteSeatFamily::Q1 => {
            wiring.load_q1_refresh = Some(false);
            wiring.userinfo = "seat";
            wiring.q1_seat = Some(q1_seat(q1_name_cvar, q1_color_cvar));
        }
        RemoteSeatFamily::Q3 => {
            wiring.bind_collision_settings = true;
        }
        RemoteSeatFamily::Q2 => {
            wiring.cinematic = true;
        }
    }
    wiring
}

/// Unified component-command gate (`Component has no unified
/// channel` when the live network is not the unified client).
pub fn unified_component_channel(is_unified_network: bool) -> Result<(), String> {
    if is_unified_network {
        Ok(())
    } else {
        Err("Component has no unified channel".to_string())
    }
}

/// Unified player-command leg: sent only over the unified client
/// (silently dropped otherwise, as in TS).
pub fn unified_player_command(is_unified_network: bool) -> bool {
    is_unified_network
}

/// Q3 time nudge (`cl_timeNudge` integer value, 0 when unset).
pub fn q3_time_nudge(cvar_value: Option<i64>) -> i64 {
    cvar_value.unwrap_or(0)
}

// ---------------------------------------------------------------------------
// `RemoteSeatSourceHooks` (`RemoteSeatSourceHooks` in TS: the host
// seams the source forwards to — options, content mounts, content
// selection/refresh, per-family world loads, Q3 initialize/shutdown,
// the cinematic owner, publish/disconnect/print sinks and the demo
// recording flag). Live content, mounts and cinematics stay
// host-owned; the token structs below carry their identity and
// write roots, and the seam trait dispatches every hook. Async TS
// legs are synchronous Rust methods taking the same `assertCurrent`
// guard the source passes across its async selection boundary.
// ---------------------------------------------------------------------------

/// Selected content mounts (`RemoteContentMounts` subset: identity
/// token standing in for the object identity TS compares, plus its
/// write roots).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSeatContentMounts {
    pub token: u64,
    pub write_root: String,
    pub base_write_root: String,
}

/// Loaded application content (`LoadedApplicationContent` subset:
/// identity token plus its mounts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSeatLoadedContent {
    pub token: u64,
    pub mounts: RemoteSeatContentMounts,
}

/// Host cinematic owner (`cinematic` in TS hooks: async `start`,
/// sync `stop`).
pub trait RemoteSeatCinematicHooks {
    fn start(&mut self, name: &str, ended: &dyn Fn()) -> Result<(), String>;
    fn stop(&mut self);
}

/// Host seams the remote seat source forwards to
/// (`RemoteSeatSourceHooks` in TS).
pub trait RemoteSeatSourceHooks {
    /// `options()`: current `ApplicationOptions`.
    fn options(&self) -> ApplicationOptions;
    /// `mounts()`: current content mounts.
    fn mounts(&self) -> RemoteSeatContentMounts;
    /// `content()`: current loaded content.
    fn content(&self) -> RemoteSeatLoadedContent;
    /// `currentContent()`: current mounts, or `None` when absent.
    fn current_content(&self) -> Option<RemoteSeatContentMounts>;
    /// `selectContent(selection, assertCurrent)`: install the
    /// selected remote content, checking `assertCurrent` around
    /// the selection boundary.
    fn select_content(
        &mut self,
        selection: &RemoteContentSelection,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<RemoteSeatContentMounts, String>;
    /// `refreshContent(assertCurrent)`: refresh the current remote
    /// content, checking `assertCurrent` around the refresh.
    fn refresh_content(
        &mut self,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<RemoteSeatContentMounts, String>;
    /// `loadQ1World(world, refreshContent)` (QW passes `true`, Q1
    /// `false`).
    fn load_q1_world(
        &mut self,
        world: &Q1RemoteWorld,
        refresh_content: bool,
    ) -> Result<RemoteSeatLoadedContent, String>;
    /// `loadQ2World(state)`.
    fn load_q2_world(
        &mut self,
        state: &Q2ApplicationGameState,
    ) -> Result<RemoteSeatLoadedContent, String>;
    /// `loadQ3World(world, connection, preparedContent)`.
    fn load_q3_world(
        &mut self,
        world: &Q1RemoteWorld,
        connection: &RemoteQ3ConnectionInfo,
        prepared_content: &RemoteSeatLoadedContent,
    ) -> Result<RemoteSeatLoadedContent, String>;
    /// `initializeQ3(connection)`.
    fn initialize_q3(&mut self, connection: &RemoteQ3ConnectionInfo) -> Result<(), String>;
    /// `shutdownQ3()`.
    fn shutdown_q3(&mut self) -> Result<(), String>;
    /// `cinematic` owner (Q2 presentation seam).
    fn cinematic(&mut self) -> &mut dyn RemoteSeatCinematicHooks;
    /// `publish(output)`.
    fn publish(&mut self, output: &SimulationOutput);
    /// `disconnected(reason)`.
    fn disconnected(&mut self, reason: &str);
    /// `print(text)`.
    fn print(&mut self, text: &str);
    /// `recording()` (QW `demoRecording` leg).
    fn recording(&self) -> bool;
}

/// QW `mapChecksum` leg (`quakeWorldMapChecksum2` over the current
/// content's `mounts.read(world.map)` bytes).
pub fn qw_map_checksum(map_bytes: &[u8]) -> Result<i32, String> {
    quake_network::checksum::quake_world_map_checksum2(map_bytes)
}

/// QW `demoRecording` leg (`() => hooks.recording()`; the
/// `demoPlayback` leg stays the unconditional `false` in
/// `qw_demo_playback`).
pub fn qw_demo_recording(recording: bool) -> bool {
    recording
}

// ---------------------------------------------------------------------------
// Download preparation inputs and outcomes (`prepareQwDownloads` /
// `prepareQ3Downloads` host seams). Content mounts, package sets and
// the receivers themselves stay host-owned; the structs below carry
// the facts the source's own guards consume.
// ---------------------------------------------------------------------------

/// `dirname` (node:path subset used for the Q3 download root).
pub fn remote_path_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.starts_with('/') {
            "/".to_string()
        } else {
            ".".to_string()
        };
    }
    match trimmed.rfind('/') {
        None => ".".to_string(),
        Some(0) => "/".to_string(),
        Some(index) => {
            let parent = trimmed[..index].trim_end_matches('/');
            if parent.is_empty() {
                "/".to_string()
            } else {
                parent.to_string()
            }
        }
    }
}

/// `join` (node:path subset: root + relative path).
pub fn remote_join_path(root: &str, path: &str) -> String {
    std::path::Path::new(root)
        .join(path)
        .to_string_lossy()
        .into_owned()
}

/// Selected write roots the QW receiver is built over
/// (`RemoteContentMounts.writeRoot`/`baseWriteRoot`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteQwPreparedContent {
    pub write_root: String,
    pub base_write_root: String,
}

/// QW receiver roots (`gameRoot` = game write root, `skinRoot` =
/// shared base write root; skin names keep their `skins/` prefix).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteQwDownloadReceiverConfig {
    pub game_root: String,
    pub skin_root: String,
}

impl RemoteQwDownloadReceiverConfig {
    /// Root for one download category (`skin` uses the skin root,
    /// every other category the game root).
    pub fn root_for(&self, category: &str) -> &str {
        if category == "skin" {
            &self.skin_root
        } else {
            &self.game_root
        }
    }

    /// On-disk probe path (`join(root, path)` in the `exists` leg).
    pub fn path_for(&self, category: &str, path: &str) -> String {
        remote_join_path(self.root_for(category), path)
    }
}

/// Demo-playback leg of the QW receiver: always false in TS.
pub fn qw_demo_playback() -> bool {
    false
}

/// One download-permission request (`ClientDownloadPermission`
/// argument: transport + category).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteDownloadPermissionRequest {
    pub transport: String,
    pub category: String,
}

impl RemoteDownloadPermissionRequest {
    /// The Q3 package gate request (`{transport: "native",
    /// category: "package"}`).
    pub fn native_package() -> Self {
        RemoteDownloadPermissionRequest {
            transport: "native".to_string(),
            category: "package".to_string(),
        }
    }
}

/// Live Q3 connection facts (`Q3ClientConnection` subset: identity
/// token standing in for the object identity TS compares, the
/// connection generation, systeminfo (`gameState.get(1)`) and the
/// checksum feed).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteQ3ConnectionInfo {
    pub id: u64,
    pub generation: u64,
    pub game_state_1: String,
    pub checksum_feed: i64,
}

/// Selected Q3 seed content (`RemoteContentMounts` subset: identity
/// token standing in for the object identity TS compares against
/// `hooks.currentContent()`, plus its write roots).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteQ3SeedContent {
    pub token: u64,
    pub write_root: String,
    pub base_write_root: String,
}

/// Host inputs for the post-selection half of `prepareQ3Downloads`.
pub struct RemoteQ3PrepareHost<'a> {
    /// `hooks.currentContent()` identity at finish time.
    pub current_seed_token: Option<u64>,
    /// Loaded pack checksums (`packages.packs[].pack.checksum`).
    pub loaded_checksums: &'a [u32],
    /// `downloadPermission?.({transport:"native",category:"package"})`
    /// (`None` when no permission owner is installed).
    pub permission_native_package: Option<bool>,
    /// `existsSync(join(root, path))` under the download root.
    pub exists_under_root: &'a dyn Fn(&str) -> bool,
    /// `q3DownloadPath(path, seed)` physical-name mapping.
    pub download_path: &'a dyn Fn(&str) -> String,
    /// `downloads.begin(referenced, loadedChecksums, exists)`; the
    /// third argument is the download root for its exists probes.
    pub begin: &'a dyn Fn(&[PureServerPak], &[u32], &str) -> bool,
}

/// Outcome of `prepareQ3Downloads` (`pending` is the TS return
/// value; `print` carries the missing-packages notice for the host
/// console; `downloads_id` identifies the installed receiver for
/// the replaced/cancelled guards).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteQ3PrepareOutcome {
    pub pending: bool,
    pub downloads_id: u64,
    pub root: String,
    pub print: Option<String>,
    pub referenced: Vec<PureServerPak>,
}

/// Q3 download progress print gate (`Downloading <name>: <count>/
/// <size> bytes` only at the first and last block).
pub fn q3_download_progress_message(name: &str, count: i64, size: i64) -> Option<String> {
    if count == 0 || count == size {
        Some(format!("Downloading {name}: {count}/{size} bytes\n"))
    } else {
        None
    }
}

/// Which download owners a cancel/retry fans out to (TS calls the
/// Q2 presentation, the QW receiver and the Q3 receiver in order,
/// each when present).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteDownloadFanout {
    pub q2: bool,
    pub qw: bool,
    pub q3: bool,
}

/// Captured Q3 world-load guard state (`loadQ3World`: the selected
/// seed token, the captured connection generation and the server
/// map path the content open is pointed at).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteQ3WorldLoad {
    pub seed_token: u64,
    pub generation: u64,
    pub map_path: String,
}

/// Close a prepared Q3 content whose world load failed (the
/// `catch { await prepared.close(); throw }` leg in TS).
pub fn abort_load_q3_world(prepared: &mut Q3ClientContent) {
    prepared.close();
}

// ---------------------------------------------------------------------------
// `RemoteSeatSource` live state. The presentation, network,
// transports and receivers stay host-owned; this holds the retire
// flags, the download generation, the installed receiver/config
// tokens and the Q3 client content slot (`q3Content`).
// ---------------------------------------------------------------------------

/// `RemoteSeatSource` lifecycle state (`closed`/`closing`/`allSkins`).
pub struct RemoteSeatSource {
    family: RemoteSeatFamily,
    qport: i64,
    address: RemoteAddress,
    transport: Option<u64>,
    download_permission_present: bool,
    download_generation: u64,
    closed: bool,
    closing: bool,
    network_closed: bool,
    qw_downloads: bool,
    qw_receiver: Option<RemoteQwDownloadReceiverConfig>,
    q3_downloads: bool,
    q3_downloads_id: Option<u64>,
    next_q3_downloads_id: u64,
    q3_download_root: Option<String>,
    q3_connection_id: Option<u64>,
    q3_connection_generation: Option<u64>,
    q3_content_present: bool,
    q3_content: Option<Q3ClientContent>,
    pure_command: Option<String>,
    all_skins: String,
    downloads: Vec<RemoteDownloadProgress>,
    q2_progress: Vec<RemoteSeatDownloadProgress>,
    qw_progress: Option<Vec<RemoteSeatDownloadProgress>>,
    q3_progress: Option<Vec<RemoteSeatDownloadProgress>>,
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
            transport: None,
            download_permission_present,
            download_generation: 0,
            closed: false,
            closing: false,
            network_closed: false,
            qw_downloads: false,
            qw_receiver: None,
            q3_downloads: false,
            q3_downloads_id: None,
            next_q3_downloads_id: 0,
            q3_download_root: None,
            q3_connection_id: None,
            q3_connection_generation: None,
            q3_content_present: false,
            q3_content: None,
            pure_command: None,
            all_skins: String::new(),
            downloads: Vec::new(),
            q2_progress: Vec::new(),
            qw_progress: None,
            q3_progress: None,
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

    /// Host transport token (`get transport()` in TS; the transport
    /// object itself stays host-owned).
    pub fn transport(&self) -> Option<u64> {
        self.transport
    }

    pub fn set_transport(&mut self, transport: Option<u64>) {
        self.transport = transport;
    }

    /// Presentation union member for this source (`remote` in TS).
    pub fn presentation_kind(&self) -> RemoteSeatPresentationKind {
        RemoteSeatPresentationKind::from_family(self.family)
    }

    /// Network union member for this source (`network` in TS).
    pub fn network_kind(&self) -> RemoteSeatNetworkKind {
        RemoteSeatNetworkKind::from_family(self.family)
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

    /// Whether the network close leg of `close()` has been entered.
    pub fn network_closed(&self) -> bool {
        self.network_closed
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
}

impl RemoteSeatSource {
    /// `pureCommand(serverId)`: `null` without Q3 content.
    pub fn pure_command(&self) -> Option<&str> {
        self.pure_command.as_deref()
    }

    pub fn set_pure_command(&mut self, command: Option<String>) {
        self.pure_command = command;
    }

    /// Live `pureCommand(serverId)`: delegates to the installed Q3
    /// client content (`q3Content?.referencedPureCommand(serverId)
    /// ?? null`); `None` when no content is installed.
    pub fn pure_command_for(
        &self,
        server_id: i32,
        cgame_loaded: bool,
        ui_loaded: bool,
    ) -> Option<Result<String, String>> {
        self.q3_content
            .as_ref()
            .map(|content| content.referenced_pure_command(server_id, cgame_loaded, ui_loaded))
    }

    /// Installed Q3 client content (`q3Content` in TS).
    pub fn q3_content(&self) -> Option<&Q3ClientContent> {
        self.q3_content.as_ref()
    }

    pub fn download_progress(&self) -> &[RemoteDownloadProgress] {
        &self.downloads
    }

    pub fn set_download_progress(&mut self, progress: Vec<RemoteDownloadProgress>) {
        self.downloads = progress;
    }

    /// Live `downloadProgress` getter: the Q2 presentation's rows
    /// for a Q2 source, otherwise the QW receiver's rows when a QW
    /// receiver is installed, else the Q3 receiver's, else empty.
    pub fn client_download_progress(&self) -> &[RemoteSeatDownloadProgress] {
        if self.family == RemoteSeatFamily::Q2 {
            return &self.q2_progress;
        }
        if let Some(progress) = &self.qw_progress {
            return progress;
        }
        if let Some(progress) = &self.q3_progress {
            return progress;
        }
        &[]
    }

    pub fn set_q2_download_progress(&mut self, progress: Vec<RemoteSeatDownloadProgress>) {
        self.q2_progress = progress;
    }

    pub fn set_qw_download_progress(&mut self, progress: Option<Vec<RemoteSeatDownloadProgress>>) {
        self.qw_progress = progress;
    }

    pub fn set_q3_download_progress(&mut self, progress: Option<Vec<RemoteSeatDownloadProgress>>) {
        self.q3_progress = progress;
    }

    /// `cancelDownloads` (Q2 remote + QW/Q3 receivers).
    pub fn cancel_downloads(&mut self) {
        let _ = self.cancel_downloads_live();
    }

    /// Live `cancelDownloads`: reports which owners were signalled
    /// (the receivers themselves stay host-owned).
    pub fn cancel_downloads_live(&mut self) -> RemoteDownloadFanout {
        let fanout = RemoteDownloadFanout {
            q2: self.family == RemoteSeatFamily::Q2,
            qw: self.qw_downloads,
            q3: self.q3_downloads,
        };
        self.downloads.clear();
        fanout
    }

    /// `retryDownloads` (records the retry signal for the host).
    pub fn retry_downloads(&mut self) {
        let _ = self.retry_downloads_live();
    }

    /// Live `retryDownloads`: Q2 presentation first, then the QW
    /// receiver (awaited in TS), then the Q3 receiver.
    pub fn retry_downloads_live(&mut self) -> RemoteDownloadFanout {
        self.retry_requested = true;
        RemoteDownloadFanout {
            q2: self.family == RemoteSeatFamily::Q2,
            qw: self.qw_downloads,
            q3: self.q3_downloads,
        }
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

    /// Installed QW receiver roots (set by
    /// `finish_prepare_qw_downloads`).
    pub fn qw_receiver(&self) -> Option<&RemoteQwDownloadReceiverConfig> {
        self.qw_receiver.as_ref()
    }

    /// Installed Q3 receiver token (set by
    /// `finish_prepare_q3_downloads`).
    pub fn q3_downloads_id(&self) -> Option<u64> {
        self.q3_downloads_id
    }

    /// Q3 download root (`dirname(seed.writeRoot)`).
    pub fn q3_download_root(&self) -> Option<&str> {
        self.q3_download_root.as_deref()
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

    /// Record the live Q3 connection (`network.native` identity and
    /// its generation) the package-download guards compare against.
    pub fn set_q3_connection(&mut self, id: Option<u64>, generation: Option<u64>) {
        self.q3_connection_id = id;
        self.q3_connection_generation = generation;
    }

    pub fn q3_connection_id(&self) -> Option<u64> {
        self.q3_connection_id
    }

    /// Q3 package-download connection guard.
    pub fn q3_assert_current(&self, generation: u64) -> Result<(), String> {
        self.assert_open()?;
        if self.family != RemoteSeatFamily::Q3 || self.q3_connection_generation != Some(generation)
        {
            return Err("Q3 package download belongs to a retired connection".to_string());
        }
        Ok(())
    }

    /// Live Q3 `assertCurrent`: also requires the connection object
    /// identity TS compares (`network.native !== connection`).
    pub fn q3_assert_connection_current(
        &self,
        connection: &RemoteQ3ConnectionInfo,
    ) -> Result<(), String> {
        self.assert_open()?;
        if self.family != RemoteSeatFamily::Q3
            || self.q3_connection_id != Some(connection.id)
            || self.q3_connection_generation != Some(connection.generation)
        {
            return Err("Q3 package download belongs to a retired connection".to_string());
        }
        Ok(())
    }

    /// Installed-receiver guard from the download bindings
    /// (`Q3 package download was replaced`).
    pub fn q3_assert_downloads_current(
        &self,
        connection: &RemoteQ3ConnectionInfo,
        downloads_id: u64,
    ) -> Result<(), String> {
        self.q3_assert_connection_current(connection)?;
        if self.q3_downloads_id != Some(downloads_id) {
            return Err("Q3 package download was replaced".to_string());
        }
        Ok(())
    }

    /// Refresh guard from `reloadPackages` (`Q3 package refresh was
    /// cancelled` when the receiver was replaced).
    pub fn q3_assert_refresh_current(
        &self,
        connection: &RemoteQ3ConnectionInfo,
        downloads_id: u64,
    ) -> Result<(), String> {
        self.q3_assert_connection_current(connection)?;
        if self.q3_downloads_id != Some(downloads_id) {
            return Err("Q3 package refresh was cancelled".to_string());
        }
        Ok(())
    }

    /// Post-`mkdir` setup guard (`Q3 download setup was cancelled`
    /// when the receiver was replaced while the root was created).
    pub fn confirm_q3_download_setup(
        &self,
        connection: &RemoteQ3ConnectionInfo,
        downloads_id: u64,
    ) -> Result<(), String> {
        self.q3_assert_connection_current(connection)?;
        if self.q3_downloads_id != Some(downloads_id) {
            return Err("Q3 download setup was cancelled".to_string());
        }
        Ok(())
    }

    /// `closeQwDownloads` bumps the generation and drops the receiver.
    pub fn close_qw_downloads(&mut self) {
        self.download_generation += 1;
        self.qw_downloads = false;
        self.qw_receiver = None;
        self.qw_progress = None;
    }

    pub fn close_q3_downloads(&mut self) {
        self.q3_downloads = false;
        self.q3_downloads_id = None;
        self.q3_download_root = None;
        self.q3_progress = None;
    }
}

impl RemoteSeatSource {
    /// First half of `prepareQwDownloads`: retire the previous
    /// receiver (bumping the generation), capture the new
    /// generation and compute the content selection. The host then
    /// runs its async `selectContent` (calling `assert_current`
    /// with the returned generation) and finishes below.
    pub fn begin_prepare_qw_downloads(
        &mut self,
        game_directory: &str,
    ) -> Result<(RemoteContentSelection, u64), String> {
        self.close_qw_downloads();
        let generation = self.download_generation;
        let selection = qw_remote_selection(game_directory)?;
        Ok((selection, generation))
    }

    /// Second half of `prepareQwDownloads`: re-assert currency and
    /// install the receiver over the selected write roots
    /// (`gameRoot` = `writeRoot`, `skinRoot` = `baseWriteRoot`).
    pub fn finish_prepare_qw_downloads(
        &mut self,
        generation: u64,
        prepared: RemoteQwPreparedContent,
    ) -> Result<RemoteQwDownloadReceiverConfig, String> {
        self.assert_current(generation)?;
        let config = RemoteQwDownloadReceiverConfig {
            game_root: prepared.write_root,
            skin_root: prepared.base_write_root,
        };
        self.qw_receiver = Some(config.clone());
        self.qw_downloads = true;
        Ok(config)
    }

    /// Receiver `exists` leg: false once retired; otherwise the
    /// on-disk probe under the category root, falling back to the
    /// mount resolution. A mount error is swallowed (as false)
    /// only when the source retired while it was in flight.
    pub fn qw_download_exists(
        &self,
        generation: u64,
        path: &str,
        category: &str,
        fs_exists: &dyn Fn(&str) -> bool,
        mounts_resolve: &dyn Fn(&str) -> Result<bool, String>,
    ) -> Result<bool, String> {
        if !self.is_current(generation) {
            return Ok(false);
        }
        let config = self
            .qw_receiver
            .as_ref()
            .ok_or_else(|| "QW download before serverdata".to_string())?;
        let probe = config.path_for(category, path);
        let resolved = if fs_exists(&probe) {
            Ok(true)
        } else {
            mounts_resolve(path)
        };
        match resolved {
            Ok(present) => Ok(present),
            Err(error) => {
                if self.is_current(generation) {
                    Err(error)
                } else {
                    Ok(false)
                }
            }
        }
    }

    /// Receiver `sendCommand` gate: only a still-current receiver
    /// may put commands on the network.
    pub fn qw_send_command_gate(&self, generation: u64) -> Result<(), String> {
        self.assert_current(generation)
    }
}

impl RemoteSeatSource {
    /// First half of `prepareQ3Downloads`: assert the connection is
    /// still the live one, retire the previous receiver, then
    /// compute the content selection from the systeminfo
    /// `fs_game`. The host runs its async `selectContent` and
    /// package open between this and the finish step.
    pub fn begin_prepare_q3_downloads(
        &mut self,
        connection: &RemoteQ3ConnectionInfo,
    ) -> Result<RemoteContentSelection, String> {
        self.q3_assert_connection_current(connection)?;
        self.close_q3_downloads();
        q3_remote_selection(&connection.game_state_1)
    }

    /// Second half of `prepareQ3Downloads`: re-assert currency,
    /// reject a replaced content selection, snapshot the
    /// referenced paks, install the receiver token, then either
    /// report missing packages without download permission
    /// (returning `pending: false`) or begin the package queue.
    /// When `pending` is true the host creates `root` recursively
    /// and calls `confirm_q3_download_setup`.
    pub fn finish_prepare_q3_downloads(
        &mut self,
        connection: &RemoteQ3ConnectionInfo,
        seed: &RemoteQ3SeedContent,
        host: &RemoteQ3PrepareHost<'_>,
    ) -> Result<RemoteQ3PrepareOutcome, String> {
        let root = remote_path_dirname(&seed.write_root);
        self.q3_assert_connection_current(connection)?;
        if host.current_seed_token != Some(seed.token) {
            return Err("Q3 package content selection was replaced".to_string());
        }
        let info = connection.game_state_1.as_str();
        let mut referenced_set = ServerPakSet::new();
        referenced_set.set_checksums(&q3_info_value(info, "sv_referencedPaks"));
        referenced_set.set_names(&q3_info_value(info, "sv_referencedPakNames"), None);
        let referenced: Vec<PureServerPak> = referenced_set
            .snapshot()
            .into_iter()
            .map(|pak| PureServerPak {
                name: pak.name,
                checksum: pak.checksum,
            })
            .collect();
        self.next_q3_downloads_id += 1;
        let downloads_id = self.next_q3_downloads_id;
        self.q3_downloads_id = Some(downloads_id);
        self.q3_downloads = true;
        self.q3_download_root = Some(root.clone());
        if host.permission_native_package != Some(true) {
            let missing = compare_q3_packages(
                &referenced,
                host.loaded_checksums,
                &|path: &str| (host.exists_under_root)(&(host.download_path)(path)),
                false,
                1024,
            )?;
            return Ok(RemoteQ3PrepareOutcome {
                pending: false,
                downloads_id,
                root,
                print: missing_packages_message(&missing),
                referenced,
            });
        }
        let pending = (host.begin)(&referenced, host.loaded_checksums, &root);
        Ok(RemoteQ3PrepareOutcome {
            pending,
            downloads_id,
            root,
            print: None,
            referenced,
        })
    }

    /// `loadQ3World` guard leg: the selected seed must exist and
    /// still be current, under the captured connection generation.
    pub fn q3_world_assert_current(
        &self,
        captured_generation: u64,
        current_generation: u64,
        seed_token: u64,
        current_seed_token: Option<u64>,
    ) -> Result<(), String> {
        self.assert_open()?;
        if captured_generation != current_generation || current_seed_token != Some(seed_token) {
            return Err("Remote Q3 content loading was cancelled".to_string());
        }
        Ok(())
    }

    /// First half of `loadQ3World`: require the selected content
    /// owner, assert currency and resolve the server map path the
    /// prepared content opens with. The host opens the prepared
    /// Q3 content and loads the world between this and the finish
    /// step (closing the prepared content via
    /// `abort_load_q3_world` on failure, as in TS).
    pub fn begin_load_q3_world(
        &self,
        world_map: &str,
        captured_generation: u64,
        current_generation: u64,
        seed_token: Option<u64>,
        current_seed_token: Option<u64>,
    ) -> Result<RemoteQ3WorldLoad, String> {
        let seed_token = seed_token
            .ok_or_else(|| "Q3 world loading requires its selected content owner".to_string())?;
        self.q3_world_assert_current(
            captured_generation,
            current_generation,
            seed_token,
            current_seed_token,
        )?;
        Ok(RemoteQ3WorldLoad {
            seed_token,
            generation: captured_generation,
            map_path: crate::scores::server_map_path(world_map),
        })
    }

    /// Second half of `loadQ3World`: re-assert currency, install
    /// the prepared content and close the previously installed
    /// one. On a stale load the prepared content is closed, not
    /// installed (the TS `catch` leg).
    pub fn finish_load_q3_world(
        &mut self,
        load: &RemoteQ3WorldLoad,
        current_generation: u64,
        current_seed_token: Option<u64>,
        prepared: Q3ClientContent,
    ) -> Result<(), String> {
        let mut prepared = prepared;
        if let Err(error) = self.q3_world_assert_current(
            load.generation,
            current_generation,
            load.seed_token,
            current_seed_token,
        ) {
            prepared.close();
            return Err(error);
        }
        let previous = self.q3_content.take();
        self.q3_content = Some(prepared);
        self.q3_content_present = true;
        if let Some(mut previous) = previous {
            previous.close();
        }
        Ok(())
    }

    /// `close` (idempotent; `closed` + receiver/content teardown flag).
    pub fn close(&mut self) {
        let _ = self.close_live();
    }

    /// Live `close`: retire, drop both download receivers, record
    /// the network close, then close the Q3 content in the
    /// `finally` leg. Returns true when a close was already in
    /// flight (TS returns the same `closing` promise).
    pub fn close_live(&mut self) -> bool {
        if self.closing {
            return true;
        }
        self.closed = true;
        self.closing = true;
        self.close_qw_downloads();
        self.close_q3_downloads();
        self.network_closed = true;
        if let Some(mut content) = self.q3_content.take() {
            content.close();
        }
        self.q3_content_present = false;
        self.pure_command = None;
        false
    }
}
