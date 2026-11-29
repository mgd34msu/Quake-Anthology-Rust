// SPDX-License-Identifier: GPL-2.0-or-later
//! Complete TypeScript-parity menu hierarchy for Quake Anthology:
//! - Startup Main, Play a game, Campaigns (with Classic/Rerelease toggle & mode variants),
//!   Q3 Arena Selection, Difficulty (+ Team Arena sides)
//! - Custom Game 2-column Mix-and-Match Builder with opposite-column dropdowns, staged pickers,
//!   collapsible game groups, and live spinning 3D Character Turntable preview
//! - Custom Roster, Host a game, live UDP Find Servers (+ Filters & Details), Mods, Local Lobbies
//! - Options Hub, Display, Sound, Controls (Mouse/Movement/Gamepad/Joystick/MIDI/Player assignment),
//!   Bindings (+ conflict & reset dialogs), Gyro controls, Accessibility, All options, Graphics,
//!   Audio (Output/Music), Network, Language, LLM options, Reset confirmation
//! - Library (Add-ons, Demos, Movies, Configurations, Server profiles, Achievements & progress)
//! - Load Game (startup) and In-Game Paused / You Died / Save Game / Load Game / Overwrite / Match / Arena Progress.

use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use quake_contracts::content::GameFamily;

use crate::menu_art_assets::ProportionalFont;
use crate::overlay_ui::{OverlayAssets, OverlayBuilder};
use crate::ui::controller::{
    format_slider_number, TextAlign, UiChoice, UiControl, UiControlEvent, UiControlKind,
    UiController, UiKey, UiListRow, UiMenu, UiScrollRegion,
};
use crate::ui::settings::{sdl_scancode_to_key_name, AllSettings};
use crate::ui::theme::{
    accessible_colors, menu_panel_color, menu_panel_rect, menu_row, menu_row_opts, wrap_words,
    ColorMode, TypefaceMode, UiAppearance, UiRect, UiSkinColors, UiTransform,
    BUILDER_DIVIDER_COLOR, BUILDER_PANEL_BG_COLOR, BUILDER_PANEL_BORDER_COLOR,
    BUILDER_SCROLL_THUMB, BUILDER_SCROLL_TRACK, MENU_RULE_COLOR, MENU_TEXT_BODY, MENU_TEXT_FIELD,
    MENU_TEXT_LABEL, MENU_TEXT_MAIN_TITLE, MENU_TEXT_SECTION, MENU_TEXT_SMALL, MENU_TEXT_TITLE,
};
use crate::ui::turntable::{CharacterPreviewRequest, TurntablePreviewKind};

// Canonical TS Menu IDs
pub const MENU_MAIN: &str = "menu:startup:main";
pub const MENU_NATIVE_FAMILY: &str = "menu:startup:native-family";
pub const MENU_NATIVE_CAMPAIGN: &str = "menu:startup:native-campaign";
pub const MENU_HORDE: &str = "menu:startup:horde";
pub const MENU_MULTIPLAYER: &str = "menu:startup:multiplayer";
pub const MENU_NATIVE_DIFFICULTY: &str = "menu:startup:native-difficulty";
pub const MENU_ARENA_SELECTION: &str = "menu:library:arena-selection";
pub const MENU_SESSION: &str = "menu:startup:session";
pub const MENU_SELECT: &str = "menu:startup:select";
pub const MENU_ROSTER: &str = "menu:startup:roster";
pub const MENU_HOSTING: &str = "menu:startup:hosting";
pub const MENU_SERVERS: &str = "menu:startup:servers";
pub const MENU_SERVER_FILTERS: &str = "menu:startup:server-filters";
pub const MENU_SERVER_DETAILS: &str = "menu:startup:server-details";
pub const MENU_OPTIONS: &str = "menu:startup:options";
pub const MENU_SOUND: &str = "menu:startup:sound";
pub const MENU_LIBRARY: &str = "menu:startup:library";
pub const MENU_LOAD: &str = "menu:startup:load";
pub const MENU_MODS: &str = "menu:mods:root";
pub const MENU_LOCAL_LOBBY: &str = "menu:local:lobby";

pub const MENU_SETTINGS_ROOT: &str = "menu:settings:root";
pub const MENU_SETTINGS_DISPLAY: &str = "menu:settings:display:0";
pub const MENU_SETTINGS_VIDEO: &str = "menu:settings:video:0";
pub const MENU_SETTINGS_AUDIO: &str = "menu:settings:audio:0";
pub const MENU_SETTINGS_AUDIO_OUTPUT: &str = "menu:settings:audio:output";
pub const MENU_SETTINGS_AUDIO_MUSIC: &str = "menu:settings:audio:music";
pub const MENU_SETTINGS_INPUT: &str = "menu:settings:input:0";
pub const MENU_SETTINGS_INPUT_MOUSE: &str = "menu:settings:input:mouse";
pub const MENU_SETTINGS_INPUT_MOVEMENT: &str = "menu:settings:input:movement";
pub const MENU_SETTINGS_INPUT_GAMEPAD: &str = "menu:settings:input:gamepad";
pub const MENU_SETTINGS_INPUT_JOYSTICK: &str = "menu:settings:input:joystick";
pub const MENU_SETTINGS_INPUT_MIDI: &str = "menu:settings:input:midi";
pub const MENU_SETTINGS_INPUT_ASSIGNMENT: &str = "menu:settings:input:player-assignment";
pub const MENU_SETTINGS_NETWORK: &str = "menu:settings:network:0";
pub const MENU_SETTINGS_ACCESSIBILITY: &str = "menu:settings:accessibility:0";
pub const MENU_SETTINGS_LANGUAGE: &str = "menu:settings:language:0";
pub const MENU_SETTINGS_GYRO: &str = "menu:settings:gyro";
pub const MENU_SETTINGS_LLM: &str = "menu:settings:llm";
pub const MENU_SETTINGS_LLM_MODELS: &str = "menu:settings:llm-models";
pub const MENU_SETTINGS_RESET: &str = "menu:settings:reset-confirm";

pub const MENU_BINDINGS: &str = "menu:bindings:0";
pub const MENU_BINDINGS_CONFLICT: &str = "menu:bindings:conflict";
pub const MENU_BINDINGS_RESET: &str = "menu:bindings:reset";

pub const MENU_PAUSE: &str = "menu:application:game";
pub const MENU_DEATH: &str = "menu:application:death";
pub const MENU_MATCH: &str = "menu:application:match";
pub const MENU_ARENA_PROGRESS: &str = "menu:application:arena-progress";
pub const MENU_SAVES_SAVE: &str = "menu:saves:save";
pub const MENU_SAVES_LOAD: &str = "menu:saves:load";
pub const MENU_SAVES_NAME: &str = "menu:saves:name";
pub const MENU_SAVES_OVERWRITE: &str = "menu:saves:overwrite";

pub const MENU_LIB_ADDONS: &str = "menu:library:addons";
pub const MENU_LIB_DEMOS: &str = "menu:library:demos";
pub const MENU_LIB_MOVIES: &str = "menu:library:movies";
pub const MENU_LIB_CONFIGS: &str = "menu:library:configurations";
pub const MENU_LIB_PROFILES: &str = "menu:library:server-profiles";
pub const MENU_LIB_PROGRESS: &str = "menu:library:player-progress";

/// Catalog product entry populated at startup from `SyncInstalledCatalog` + `EXPECTED_PRODUCTS`.
#[derive(Clone, Debug)]
pub struct CatalogProductInfo {
    pub id: String,
    pub title: String,
    pub family: GameFamily,
    pub edition: String, // "classic" | "rerelease"
    pub installed: bool,
    pub default_map: String,
    pub maps: Vec<String>,
    pub map_labels: HashMap<String, String>,
    pub models: Vec<String>,
    pub skins_by_model: HashMap<String, Vec<String>>,
}

/// Live host runtime context passed into menu building/rendering each frame.
#[derive(Clone, Debug)]
pub struct MenuHostContext {
    pub in_game: bool,
    pub active_product: String,
    pub active_map: String,
    pub active_family: GameFamily,
    pub renderer_backend: String, // "gl" | "cpu"
    pub window_width: usize,
    pub window_height: usize,
    pub fullscreen: bool,
    pub display_modes: Vec<(u32, u32)>,
    pub audio_devices: Vec<String>,
    pub user_root: Option<String>,
    pub is_hosting: bool,
}

/// Side-effect returned by `AnthologyMenus` to `graphical.rs`.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum MenuEffect {
    ResumeGame,
    OpenConsole,
    EndGame,
    RestartLevel,
    QuitApp,
    LaunchGame {
        product: String,
        weapons_product: Option<String>,
        map_product: Option<String>,
        enemy_product: Option<String>,
        monster_overrides: HashMap<String, String>,
        character_product: Option<String>,
        character_model: Option<String>,
        movement_spec: Option<String>,
        map: String,
        mode: String,
        rules: String,
        skill: i32,
        grapple: bool,
        seats: usize,
        title: String,
        hosting_kind: String, // "offline" | "native-server" | "unified-server"
        hosting_port: i64,
    },
    SaveGame {
        slot_name: String,
        overwrite_id: Option<String>,
    },
    LoadSave {
        slot_id: String,
    },
    ConnectServer {
        protocol: String,
        remote: String,
    },
    ApplyDisplayGamma(f64),
    ApplyFullscreen(bool),
    ApplyWindowSize(usize, usize),
    ApplyVsync(bool),
    ApplyRenderer(String),
    ApplyAudioEffectsVolume(f64),
    ApplyAudioMusicVolume(f64),
    MusicTogglePause,
    MusicNextTrack,
    ApplyAudioOutput {
        device: String,
        sample_rate: i64,
        sample_bits: u8,
        channels: u8,
    },
    ApplyPlayerSettings,
    PersistSettings,
    RunConsoleCommand(String),
    LlmSignIn,
    LlmCancelSignIn,
    LlmSignOut,
    LlmSelectProvider(String),
    LlmSaveSettings,
    LlmRefreshModels,
}

#[derive(Clone, Debug)]
pub struct NativePreset {
    pub id: String,
    pub product_id: String,
    pub label: String,
    pub family: GameFamily,
    pub edition: String, // "classic" | "rerelease"
    pub mode: String,    // "singleplayer" | "deathmatch" | "coop"
    pub rules: String,
    pub default_skill: String,
    pub unavailable: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CustomSelection {
    pub product: String,
    pub map_product: String,
    pub map: String,
    pub movement: String,
    pub character: String,
    pub model: String,
    pub skin: String,
    pub top_color: u8,
    pub bottom_color: u8,
    pub weapons: String,
    pub enemies: String,
    pub grapple: String,
    pub grapple_style: String,
    pub grenades: String,
    pub mode: String,
    pub rules: String,
    pub skill: String,
    pub seats: String,
    pub environment: String,
    pub doppler: String,
}

#[derive(Clone, Debug)]
struct SelectionChoice {
    id: String,
    label: String,
    group: Option<String>,
    edition: Option<String>,
    unavailable: Option<String>,
}

#[derive(Clone, Debug)]
struct SelectionRow {
    id: String,
    label: String,
    value: String,
    choices: Vec<SelectionChoice>,
}

#[derive(Clone, Debug)]
struct BuilderDropdownState {
    field: String,
    stage: String,
    edition: Option<String>, // Some("classic"|"rerelease") when field has editions
    collapsed: Vec<String>,
    scroll: usize,
}

#[derive(Clone, Debug)]
struct SaveRow {
    id: String,
    label: String,
    map: String,
    game: String,
    saved_ms: u64,
    has_thumbnail: bool,
    thumbnail_dims: Option<(u32, u32)>,
    unavailable: Option<String>,
}

#[derive(Clone, Debug)]
struct ServerEntry {
    addr: String,
    name: String,
    map: String,
    players: u32,
    max_players: u32,
    ping_ms: Option<u32>,
    favorite: bool,
    rules: Vec<(String, String)>,
}

struct ServerBrowserState {
    socket: Option<UdpSocket>,
    protocol: String, // "q1" | "qw" | "q2" | "q3"
    addresses: HashMap<String, String>,
    master_addresses: HashMap<String, String>,
    entries_by_proto: HashMap<String, Vec<ServerEntry>>,
    pending_pings: HashMap<SocketAddr, Instant>,
    filter: String,
    favorites_only: bool,
    sort_order: String,
    hide_empty: bool,
    hide_full: bool,
    selected: Option<String>,
    page: usize,
    details_page: usize,
    status: String,
}

impl ServerBrowserState {
    fn new() -> Self {
        let mut addresses = HashMap::new();
        addresses.insert("q1".into(), "localhost:26000".into());
        addresses.insert("qw".into(), "localhost:27500".into());
        addresses.insert("q2".into(), "localhost:27910".into());
        addresses.insert("q3".into(), "localhost:27960".into());
        Self {
            socket: None,
            protocol: "q1".into(),
            addresses,
            master_addresses: HashMap::new(),
            entries_by_proto: HashMap::new(),
            pending_pings: HashMap::new(),
            filter: String::new(),
            favorites_only: false,
            sort_order: "ping-low".into(),
            hide_empty: false,
            hide_full: false,
            selected: None,
            page: 0,
            details_page: 0,
            status: String::new(),
        }
    }

    fn ensure_socket(&mut self) -> Option<&UdpSocket> {
        if self.socket.is_none() {
            if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
                let _ = sock.set_nonblocking(true);
                let _ = sock.set_broadcast(true);
                self.socket = Some(sock);
            }
        }
        self.socket.as_ref()
    }

    fn current_address(&self) -> String {
        let def_port = match self.protocol.as_str() {
            "qw" => 27500,
            "q2" => 27910,
            "q3" => 27960,
            _ => 26000,
        };
        self.addresses
            .get(&self.protocol)
            .cloned()
            .unwrap_or_else(|| format!("localhost:{def_port}"))
    }

    fn set_address(&mut self, val: String) {
        self.addresses.insert(self.protocol.clone(), val);
    }

    fn current_master(&self) -> String {
        self.master_addresses
            .get(&self.protocol)
            .cloned()
            .unwrap_or_default()
    }

    fn set_master(&mut self, val: String) {
        self.master_addresses.insert(self.protocol.clone(), val);
    }

    fn probe_packet_for_protocol(protocol: &str) -> Vec<u8> {
        match protocol {
            // Authentic NetQuake CCREQ_SERVER_INFO (Big-Endian NETFLAG_CTL header, cmd 0x02, "QUAKE\0", proto 3).
            "q1" => {
                let mut pkt = Vec::with_capacity(12);
                let len: u32 = 0x8000_0000 | 12;
                pkt.extend_from_slice(&len.to_be_bytes());
                pkt.push(0x02); // CCREQ_SERVER_INFO
                pkt.extend_from_slice(b"QUAKE\0");
                pkt.push(3); // NET_PROTOCOL_VERSION
                pkt
            }
            // QuakeWorld & Quake II OOB status query.
            "qw" | "q2" => b"\xff\xff\xff\xffstatus\n".to_vec(),
            // Quake III OOB getstatus query (returns statusResponse + \key\val\ + player lines).
            "q3" => b"\xff\xff\xff\xffgetstatus\n".to_vec(),
            _ => b"\xff\xff\xff\xffstatus\n".to_vec(),
        }
    }

    fn query_current(&mut self) {
        let raw = self.current_address();
        let def_port = match self.protocol.as_str() {
            "qw" => 27500,
            "q2" => 27910,
            "q3" => 27960,
            _ => 26000,
        };
        let target = if raw.contains(':') {
            raw.clone()
        } else {
            format!("{raw}:{def_port}")
        };
        let resolved: Option<SocketAddr> = std::net::ToSocketAddrs::to_socket_addrs(&target)
            .ok()
            .and_then(|mut it| it.next());
        let Some(addr) = resolved else {
            self.status = format!("Could not resolve {target}");
            return;
        };
        let addr_str = addr.to_string();
        let entries = self
            .entries_by_proto
            .entry(self.protocol.clone())
            .or_default();
        if !entries.iter().any(|e| e.addr == addr_str) {
            entries.push(ServerEntry {
                addr: addr_str.clone(),
                name: addr_str.clone(),
                map: String::new(),
                players: 0,
                max_players: 0,
                ping_ms: None,
                favorite: false,
                rules: Vec::new(),
            });
        }
        self.selected = Some(addr_str);
        self.ensure_socket();
        let pkt = Self::probe_packet_for_protocol(&self.protocol);
        if let Some(sock) = self.socket.as_ref() {
            let _ = sock.send_to(&pkt, addr);
            if self.protocol == "q3" {
                let _ = sock.send_to(b"\xff\xff\xff\xffgetinfo anthology\n", addr);
            }
            self.pending_pings.insert(addr, Instant::now());
            self.status = format!("Queried {addr}");
        } else {
            self.status = "Could not open UDP query socket.".to_string();
        }
    }

    fn scan_lan(&mut self) {
        let port = match self.protocol.as_str() {
            "qw" => 27500u16,
            "q2" => 27910,
            "q3" => 27960,
            _ => 26000,
        };
        self.ensure_socket();
        if let Some(sock) = self.socket.as_ref() {
            let pkt = Self::probe_packet_for_protocol(&self.protocol);
            for p in port..port + 4 {
                if let Ok(addr) = format!("255.255.255.255:{p}").parse::<SocketAddr>() {
                    let _ = sock.send_to(&pkt, addr);
                    if self.protocol == "q3" {
                        let _ = sock.send_to(b"\xff\xff\xff\xffgetinfo anthology\n", addr);
                    }
                    self.pending_pings.insert(addr, Instant::now());
                }
                if let Ok(addr) = format!("127.0.0.1:{p}").parse::<SocketAddr>() {
                    let _ = sock.send_to(&pkt, addr);
                    if self.protocol == "q3" {
                        let _ = sock.send_to(b"\xff\xff\xff\xffgetinfo anthology\n", addr);
                    }
                    self.pending_pings.insert(addr, Instant::now());
                }
            }
            self.status = format!("Scanning {} LAN servers...", self.protocol.to_uppercase());
        }
    }

    fn toggle_favorite(&mut self) {
        let Some(sel) = self.selected.clone() else {
            self.query_current();
            return;
        };
        if let Some(entries) = self.entries_by_proto.get_mut(&self.protocol) {
            if let Some(e) = entries.iter_mut().find(|e| e.addr == sel) {
                e.favorite = !e.favorite;
                self.status = if e.favorite {
                    format!("Added {} to favorites.", e.addr)
                } else {
                    format!("Removed {} from favorites.", e.addr)
                };
            }
        }
    }

    fn poll(&mut self) {
        let Some(sock) = self.socket.as_ref() else {
            return;
        };
        let mut buf = [0u8; 4096];
        while let Ok((n, peer)) = sock.recv_from(&mut buf) {
            let ping = self
                .pending_pings
                .remove(&peer)
                .map(|t| t.elapsed().as_millis() as u32)
                .unwrap_or(1);
            let mut name = peer.to_string();
            let mut map = String::new();
            let mut players = 0u32;
            let mut max_players = 16u32;
            let mut rules = Vec::new();
            // Check authentic NetQuake CCREP_SERVER_INFO (BE header 0x8000|len + opcode 0x83).
            if n >= 6 && (buf[0] & 0x80) != 0 && buf[4] == 0x83 {
                let mut pos = 5usize;
                let read_cstr = |data: &[u8], idx: &mut usize| -> String {
                    let start = *idx;
                    while *idx < data.len() && data[*idx] != 0 {
                        *idx += 1;
                    }
                    let s = String::from_utf8_lossy(&data[start..*idx]).into_owned();
                    if *idx < data.len() {
                        *idx += 1;
                    }
                    s
                };
                let srv_addr = read_cstr(&buf[..n], &mut pos);
                let hostname = read_cstr(&buf[..n], &mut pos);
                let map_name = read_cstr(&buf[..n], &mut pos);
                if !hostname.is_empty() {
                    name = hostname;
                }
                map = map_name;
                if pos + 3 <= n {
                    players = u32::from(buf[pos]);
                    max_players = u32::from(buf[pos + 1]);
                    let proto = buf[pos + 2];
                    rules.push(("address".into(), srv_addr));
                    rules.push(("protocol".into(), proto.to_string()));
                }
            } else {
                let text = String::from_utf8_lossy(&buf[..n]);
                let mut lines = text.lines();
                let _header = lines.next();
                let mut parsed_info = false;
                for line in lines {
                    if !parsed_info && line.contains('\\') {
                        parsed_info = true;
                        let parts: Vec<&str> = line.split('\\').collect();
                        let mut i = 1;
                        while i + 1 < parts.len() {
                            let k = parts[i].trim();
                            let v = parts[i + 1].trim();
                            if k.eq_ignore_ascii_case("hostname")
                                || k.eq_ignore_ascii_case("sv_hostname")
                            {
                                name = v.to_string();
                            } else if k.eq_ignore_ascii_case("mapname")
                                || k.eq_ignore_ascii_case("map")
                            {
                                map = v.to_string();
                            } else if k.eq_ignore_ascii_case("maxclients")
                                || k.eq_ignore_ascii_case("sv_maxclients")
                            {
                                max_players = v.parse().unwrap_or(16);
                            } else if k.eq_ignore_ascii_case("clients") {
                                players = v.parse().unwrap_or(0);
                            }
                            rules.push((k.to_string(), v.to_string()));
                            i += 2;
                        }
                    } else if parsed_info && !line.trim().is_empty() {
                        // QW/Q2/Q3 statusResponse includes one player line per connected client.
                        players = players.saturating_add(1);
                    }
                }
            }
            let addr_str = peer.to_string();
            let entries = self
                .entries_by_proto
                .entry(self.protocol.clone())
                .or_default();
            if let Some(existing) = entries.iter_mut().find(|e| e.addr == addr_str) {
                existing.name = name;
                existing.map = map;
                existing.players = players;
                existing.max_players = max_players;
                existing.ping_ms = Some(ping);
                existing.rules = rules;
            } else {
                entries.push(ServerEntry {
                    addr: addr_str.clone(),
                    name,
                    map,
                    players,
                    max_players,
                    ping_ms: Some(ping),
                    favorite: false,
                    rules,
                });
            }
            self.status = format!("Updated {peer} ({ping}ms)");
        }
    }

    fn filtered_rows(&self) -> Vec<ServerEntry> {
        let mut rows: Vec<ServerEntry> = self
            .entries_by_proto
            .get(&self.protocol)
            .cloned()
            .unwrap_or_default();
        let q = self.filter.trim().to_ascii_lowercase();
        rows.retain(|e| {
            if self.favorites_only && !e.favorite {
                return false;
            }
            if self.hide_empty && e.players == 0 {
                return false;
            }
            if self.hide_full && e.max_players > 0 && e.players >= e.max_players {
                return false;
            }
            if !q.is_empty() {
                let hay = format!("{} {} {}", e.name, e.map, e.addr).to_ascii_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        });
        match self.sort_order.as_str() {
            "ping-high" => rows.sort_by_key(|e| std::cmp::Reverse(e.ping_ms.unwrap_or(9999))),
            "name-az" => rows.sort_by(|a, b| a.name.cmp(&b.name)),
            "name-za" => rows.sort_by(|a, b| b.name.cmp(&a.name)),
            "map-az" => rows.sort_by(|a, b| a.map.cmp(&b.map)),
            "map-za" => rows.sort_by(|a, b| b.map.cmp(&a.map)),
            "players-most" => rows.sort_by_key(|e| std::cmp::Reverse(e.players)),
            "players-fewest" => rows.sort_by_key(|e| e.players),
            _ => rows.sort_by_key(|e| e.ping_ms.unwrap_or(9999)),
        }
        rows
    }
}

#[derive(Clone, Debug)]
struct LocalLobbyEntry {
    id: String,
    name: String,
    capacity: usize,
    ready: bool,
    seats: usize,
}

#[derive(Clone, Debug)]
struct LibraryItem {
    id: String,
    label: String,
    detail: String,
    unavailable: Option<String>,
}

#[derive(Clone, Debug)]
struct ModEntry {
    id: String,
    title: String,
    source: String,
    enabled: bool,
    unavailable: Option<String>,
}

#[derive(Clone, Debug)]
struct PendingBindingConflict {
    action_id: String,
    action_label: String,
    previous_action_label: String,
    old_key: Option<String>,
    new_key: String,
}

const Q1_COLOR_NAMES: &[&str] = &[
    "White",
    "Brown",
    "Light blue",
    "Green",
    "Red",
    "Tan",
    "Gold",
    "Peach",
    "Purple",
    "Magenta",
    "Tan-grey",
    "Teal",
    "Yellow",
    "Blue",
];

const SERVER_SORT_ORDERS: &[(&str, &str)] = &[
    ("ping-low", "Ping: lowest first"),
    ("ping-high", "Ping: highest first"),
    ("name-az", "Name: A to Z"),
    ("name-za", "Name: Z to A"),
    ("map-az", "Map: A to Z"),
    ("map-za", "Map: Z to A"),
    ("players-most", "Players: most first"),
    ("players-fewest", "Players: fewest first"),
];

/// Live music playback & catalog snapshot synced into the Music settings menu.
#[derive(Clone, Debug, Default)]
pub struct MusicMenuView {
    pub now_playing: String,
    pub music_paused: bool,
    pub soundtrack_banks: Vec<crate::audio_host::SoundtrackBank>,
    pub available_tracks: Vec<crate::audio_host::MusicTrackOption>,
    pub cache_key: String,
}

pub struct AnthologyMenus {
    pub controller: UiController,
    pub settings: AllSettings,
    pub products: Vec<CatalogProductInfo>,
    pub presets: Vec<NativePreset>,

    // Native play flow
    pub native_family: GameFamily,
    pub native_edition: String,
    pub native_show_addons: bool,
    pub campaign_page: usize,
    pub horde_family: GameFamily,
    pub horde_page: usize,
    pub mp_family: GameFamily,
    pub mp_page: usize,
    pub native_preset_id: Option<String>,
    pub native_launch_mode: String,
    pub preferred_launch_mode: Option<String>,
    pub native_skill: String,
    pub native_arena: Option<String>,
    pub arena_page: usize,
    pub team_arena_player: String,
    pub team_arena_opponent: String,

    // Custom Game Builder
    pub custom: CustomSelection,
    dropdown: Option<BuilderDropdownState>,
    builder_preview_focus_armed: bool,
    monster_source: String,
    monster_overrides: HashMap<String, String>,
    select_field: String,

    // Hosting draft
    pub host_kind: String, // "offline" | "native-server" | "unified-server"
    pub host_port: String,
    pub host_q1_protocol: String, // "15" | "666" | "999"

    // Server browser
    browser: ServerBrowserState,

    // Saves
    saves: Vec<SaveRow>,
    save_page: usize,
    save_draft_name: String,
    save_overwrite_id: Option<String>,
    save_message: String,

    // Bindings
    bindings_query: String,
    bindings_selected: Option<String>,
    bindings_capture_target: Option<(String, Option<String>)>, // (action_id, replacing_old_key)
    bindings_conflict: Option<PendingBindingConflict>,

    // Library pages
    library_query: HashMap<String, String>,
    library_selected: HashMap<String, String>,
    library_create_name: HashMap<String, String>,
    library_status: HashMap<String, String>,
    library_entries: HashMap<String, Vec<LibraryItem>>,
    /// Live LLM sign-in & discovered model state synced from `LiveLlmHost`.
    pub llm_view: crate::llm_host::LlmMenuView,
    /// Live Music playback & discovered soundtrack/track state synced from `LiveAudioHost`.
    pub music_view: MusicMenuView,

    // Mods
    mods_query: String,
    mods_selected: Option<String>,
    mods: Vec<ModEntry>,
    mods_status: String,

    // Local lobby
    lobby_name: String,
    lobby_capacity: usize,
    active_lobby: Option<LocalLobbyEntry>,
    lobby_status: String,

    // Status message
    pub status: String,
    pub busy: bool,
    last_turntable_req: Option<CharacterPreviewRequest>,
}

fn default_character_model_and_skin(p: &CatalogProductInfo) -> (String, String) {
    let preferred_model = match p.family {
        GameFamily::Q3 => "sarge",
        GameFamily::Q2 => "male",
        GameFamily::Q1 => "player",
    };
    let model = p
        .models
        .iter()
        .find(|m| m.eq_ignore_ascii_case(preferred_model))
        .cloned()
        .or_else(|| p.models.first().cloned())
        .unwrap_or_else(|| preferred_model.to_string());
    let skin = p
        .skins_by_model
        .get(&model)
        .and_then(|skins| {
            let preferred_skin = match p.family {
                GameFamily::Q3 => "default",
                GameFamily::Q2 => "grunt",
                GameFamily::Q1 => "",
            };
            skins
                .iter()
                .find(|s| s.eq_ignore_ascii_case(preferred_skin))
                .cloned()
                .or_else(|| skins.first().cloned())
        })
        .unwrap_or_default();
    (model, skin)
}

impl AnthologyMenus {
    pub fn new(
        products: Vec<CatalogProductInfo>,
        settings: AllSettings,
        active_product: &str,
    ) -> Self {
        let presets = build_native_presets(&products);
        let default_prod = products
            .iter()
            .find(|p| p.id == active_product && p.installed)
            .or_else(|| {
                products
                    .iter()
                    .find(|p| p.id == "q1-classic-id1" && p.installed)
            })
            .or_else(|| products.iter().find(|p| p.installed))
            .or_else(|| products.first());
        let prod_id = default_prod
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "q1-classic-id1".to_string());
        let def_map = default_prod
            .map(|p| p.default_map.clone())
            .unwrap_or_else(|| "maps/start.bsp".to_string());
        let (def_model, def_skin) = default_prod
            .map(default_character_model_and_skin)
            .unwrap_or_else(|| ("player".to_string(), String::new()));

        let mut controller = UiController::new();
        controller.open_menu(MENU_MAIN);

        let mut this = Self {
            controller,
            settings,
            products,
            presets,
            native_family: GameFamily::Q1,
            native_edition: "classic".to_string(),
            native_show_addons: false,
            campaign_page: 0,
            horde_family: GameFamily::Q1,
            horde_page: 0,
            mp_family: GameFamily::Q1,
            mp_page: 0,
            native_preset_id: None,
            native_launch_mode: "campaign".to_string(),
            preferred_launch_mode: None,
            native_skill: "1".to_string(),
            native_arena: None,
            arena_page: 0,
            team_arena_player: "Stroggs".to_string(),
            team_arena_opponent: "Pagans".to_string(),
            custom: CustomSelection {
                product: prod_id.clone(),
                map_product: prod_id.clone(),
                map: def_map,
                movement: prod_id.clone(),
                character: prod_id.clone(),
                model: def_model,
                skin: def_skin,
                top_color: 0,
                bottom_color: 0,
                weapons: "native".to_string(),
                enemies: "native".to_string(),
                grapple: "disabled".to_string(),
                grapple_style: "q2-ctf".to_string(),
                grenades: "disabled".to_string(),
                mode: "singleplayer".to_string(),
                rules: "standard".to_string(),
                skill: "1".to_string(),
                seats: "1".to_string(),
                environment: "audio-content".to_string(),
                doppler: "source".to_string(),
            },
            dropdown: None,
            builder_preview_focus_armed: false,
            monster_source: "native".to_string(),
            monster_overrides: HashMap::new(),
            select_field: "environment".to_string(),
            host_kind: "offline".to_string(),
            host_port: "26000".to_string(),
            host_q1_protocol: "15".to_string(),
            browser: ServerBrowserState::new(),
            saves: Vec::new(),
            save_page: 0,
            save_draft_name: "Save 001".to_string(),
            save_overwrite_id: None,
            save_message: String::new(),
            bindings_query: String::new(),
            bindings_selected: None,
            bindings_capture_target: None,
            bindings_conflict: None,
            library_query: HashMap::new(),
            library_selected: HashMap::new(),
            library_create_name: HashMap::new(),
            library_status: HashMap::new(),
            library_entries: HashMap::new(),
            llm_view: crate::llm_host::LlmMenuView::default(),
            music_view: MusicMenuView::default(),
            mods_query: String::new(),
            mods_selected: None,
            mods: Vec::new(),
            mods_status: String::new(),
            lobby_name: "Local lobby".to_string(),
            lobby_capacity: 4,
            active_lobby: None,
            lobby_status: String::new(),
            status: String::new(),
            busy: false,
            last_turntable_req: None,
        };
        this.refresh_mods();
        this
    }

    #[cfg(test)]
    pub fn active_menu_id(&self) -> Option<&str> {
        self.controller.active_menu()
    }

    pub fn open_startup_main(&mut self) {
        self.dropdown = None;
        self.controller.close_all();
        self.controller.open_menu(MENU_MAIN);
    }

    pub fn open_pause_menu(&mut self) {
        self.dropdown = None;
        self.controller.close_all();
        self.controller.open_menu(MENU_PAUSE);
    }

    pub fn open_death_menu(&mut self) {
        self.dropdown = None;
        self.controller.close_all();
        self.controller.open_menu(MENU_DEATH);
    }

    pub fn take_pending_sounds(&mut self) -> Vec<&'static str> {
        self.controller.take_pending_sounds()
    }

    /// Programmatically open any menu (and optional Custom Game dropdown field) for screenshot verification.
    pub fn open_for_capture(
        &mut self,
        menu_spec: &str,
        dropdown_field: Option<&str>,
        ctx: &MenuHostContext,
    ) {
        self.dropdown = None;
        self.controller.close_all();
        self.controller.open_menu(MENU_MAIN);
        match menu_spec {
            "" | "main" | MENU_MAIN => {}
            "play" | "native-family" | MENU_NATIVE_FAMILY => {
                self.controller.open_menu(MENU_NATIVE_FAMILY);
            }
            "campaigns" | "campaigns-q1" | MENU_NATIVE_CAMPAIGN => {
                self.native_family = GameFamily::Q1;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_NATIVE_CAMPAIGN);
            }
            "campaigns-q2" => {
                self.native_family = GameFamily::Q2;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_NATIVE_CAMPAIGN);
            }
            "campaigns-q3" => {
                self.native_family = GameFamily::Q3;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_NATIVE_CAMPAIGN);
            }
            "horde" | "horde-q1" | MENU_HORDE => {
                self.horde_family = GameFamily::Q1;
                self.horde_page = 0;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_HORDE);
            }
            "horde-q2" => {
                self.horde_family = GameFamily::Q2;
                self.horde_page = 0;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_HORDE);
            }
            "horde-q3" => {
                self.horde_family = GameFamily::Q3;
                self.horde_page = 0;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_HORDE);
            }
            "multiplayer" | "multiplayer-q1" | MENU_MULTIPLAYER => {
                self.mp_family = GameFamily::Q1;
                self.mp_page = 0;
                self.controller.open_menu(MENU_MULTIPLAYER);
            }
            "multiplayer-q2" => {
                self.mp_family = GameFamily::Q2;
                self.mp_page = 0;
                self.controller.open_menu(MENU_MULTIPLAYER);
            }
            "multiplayer-q3" => {
                self.mp_family = GameFamily::Q3;
                self.mp_page = 0;
                self.controller.open_menu(MENU_MULTIPLAYER);
            }
            "difficulty" | MENU_NATIVE_DIFFICULTY => {
                self.native_show_addons = false;
                self.native_family = GameFamily::Q1;
                if let Some((pid, prod_id, sk)) = self
                    .native_pack_presets()
                    .first()
                    .map(|p| (p.id.clone(), p.product_id.clone(), p.default_skill.clone()))
                {
                    self.native_preset_id = Some(pid);
                    self.native_skill = sk;
                    self.native_launch_mode = "campaign".to_string();
                    self.native_arena = self.default_map_for_launch(&prod_id, "campaign");
                }
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_NATIVE_CAMPAIGN);
                self.controller.open_menu(MENU_NATIVE_DIFFICULTY);
            }
            "custom" | "session" | MENU_SESSION => {
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_SESSION);
                if let Some(field) = dropdown_field {
                    self.open_builder_dropdown(field);
                }
            }
            "hosting" | MENU_HOSTING => {
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_SESSION);
                self.controller.open_menu(MENU_HOSTING);
            }
            "servers" | MENU_SERVERS => {
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                self.controller.open_menu(MENU_SESSION);
                self.controller.open_menu(MENU_SERVERS);
            }
            "server-filters" | MENU_SERVER_FILTERS => {
                self.controller.open_menu(MENU_SERVERS);
                self.controller.open_menu(MENU_SERVER_FILTERS);
            }
            "options" | MENU_OPTIONS => {
                self.controller.open_menu(MENU_OPTIONS);
            }
            "display" | MENU_SETTINGS_DISPLAY => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_DISPLAY);
            }
            "sound" | MENU_SOUND => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SOUND);
            }
            "controls" | MENU_SETTINGS_INPUT => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_INPUT);
            }
            "mouse" | MENU_SETTINGS_INPUT_MOUSE => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_INPUT);
                self.controller.open_menu(MENU_SETTINGS_INPUT_MOUSE);
            }
            "gamepad" | MENU_SETTINGS_INPUT_GAMEPAD => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_INPUT);
                self.controller.open_menu(MENU_SETTINGS_INPUT_GAMEPAD);
            }
            "accessibility" | MENU_SETTINGS_ACCESSIBILITY => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_ACCESSIBILITY);
            }
            "all-options" | MENU_SETTINGS_ROOT => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_ROOT);
            }
            "all-options-audio" | MENU_SETTINGS_AUDIO => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_ROOT);
                self.controller.open_menu(MENU_SETTINGS_AUDIO);
            }
            "library" | MENU_LIBRARY => {
                self.controller.open_menu(MENU_LIBRARY);
            }
            "library-addons" | MENU_LIB_ADDONS => {
                self.refresh_library(MENU_LIB_ADDONS, ctx.user_root.as_deref());
                self.controller.open_menu(MENU_LIBRARY);
                self.controller.open_menu(MENU_LIB_ADDONS);
            }
            "load" | MENU_LOAD => {
                self.refresh_saves(ctx.user_root.as_deref());
                self.controller.open_menu(MENU_LOAD);
            }
            "mods" | MENU_MODS => {
                self.refresh_mods();
                self.controller.open_menu(MENU_MODS);
            }
            "bindings" | MENU_BINDINGS => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_INPUT);
                self.controller.open_menu(MENU_BINDINGS);
            }
            "gyro" | MENU_SETTINGS_GYRO => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_INPUT);
                self.controller.open_menu(MENU_SETTINGS_GYRO);
            }
            "local-lobby" | MENU_LOCAL_LOBBY => {
                self.controller.open_menu(MENU_SESSION);
                self.controller.open_menu(MENU_LOCAL_LOBBY);
            }
            "llm" | MENU_SETTINGS_LLM => {
                self.controller.open_menu(MENU_OPTIONS);
                self.controller.open_menu(MENU_SETTINGS_LLM);
            }
            "paused" | MENU_PAUSE => {
                self.controller.close_all();
                self.controller.open_menu(MENU_PAUSE);
            }
            "save-game" | MENU_SAVES_SAVE => {
                self.refresh_saves(ctx.user_root.as_deref());
                self.controller.close_all();
                self.controller.open_menu(MENU_PAUSE);
                self.controller.open_menu(MENU_SAVES_SAVE);
            }
            other => {
                self.controller.open_menu(other);
            }
        }
    }

    pub fn poll_background(&mut self) {
        self.browser.poll();
    }

    /// True if the active control expects text input (so SDL text events should be enabled).
    pub fn wants_text_input(&self, ctx: &MenuHostContext) -> bool {
        let Some(id) = self.controller.active_menu() else {
            return false;
        };
        let menu = self.build_menu(id, ctx);
        self.controller.focused_is_text_entry(&menu)
    }

    /// Returns the 3D turntable preview request when the Custom Game Character, Weapons,
    /// or Monsters picker dropdown is open.
    pub fn desired_turntable_preview(&self) -> Option<CharacterPreviewRequest> {
        if self.controller.active_menu() != Some(MENU_SESSION) {
            return None;
        }
        let dd = self.dropdown.as_ref()?;
        if !is_turntable_preview_stage(&dd.stage) {
            return None;
        }
        let rows = self.custom_rows();
        let row = rows.iter().find(|r| r.id == dd.stage)?;
        let entries = dropdown_entries(row, dd.edition.as_deref(), &dd.collapsed);
        let staged = dd.stage != dd.field;
        let visible_count = if dd.edition.is_none() { 8 } else { 7 } - usize::from(staged);
        let items_top = if dd.edition.is_none() { 138.0 } else { 164.0 };
        let scroll = dd.scroll.min(entries.len().saturating_sub(visible_count));
        let panel_x = 64.0f32;
        let focused = self.controller.focused_control();
        let cursor = self.controller.cursor_ui;

        let mut hovered_choice: Option<String> = None;
        let mut focused_choice: Option<String> = None;
        for (idx, entry) in entries.iter().skip(scroll).take(visible_count).enumerate() {
            if let DropdownEntry::Choice(choice) = entry {
                if choice.unavailable.is_some() {
                    continue;
                }
                let rect = UiRect::new(
                    panel_x,
                    items_top + (idx + usize::from(staged)) as f32 * 27.0,
                    248.0,
                    26.0,
                );
                let ctrl_id = format!("ui:startup:choice:{}", choice.id);
                if rect.contains(cursor.0, cursor.1) {
                    hovered_choice = Some(choice.id.clone());
                }
                if focused == Some(ctrl_id.as_str())
                    && (self.builder_preview_focus_armed || idx > 0 || choice.id == row.value)
                {
                    focused_choice = Some(choice.id.clone());
                }
            }
        }
        let candidate = hovered_choice.or(focused_choice);
        if dd.stage == "weapons" {
            let selected = candidate.as_deref().unwrap_or(self.custom.weapons.as_str());
            let prod_id = if selected == "native" || selected.is_empty() {
                self.custom.product.as_str()
            } else {
                selected
            };
            let family = self
                .find_product(prod_id)
                .map(|p| p.family)
                .unwrap_or(GameFamily::Q1);
            let default_weapon = match family {
                GameFamily::Q1 => "v_rock2",
                GameFamily::Q2 => "v_rocket",
                GameFamily::Q3 => "rocketl",
            };
            return Some(CharacterPreviewRequest::weapon(
                prod_id,
                family,
                default_weapon,
                None,
            ));
        }
        if dd.stage == "enemies" {
            let selected = candidate.as_deref().unwrap_or(self.custom.enemies.as_str());
            let prod_id = if selected == "native" || selected == "custom" || selected.is_empty() {
                self.custom.product.as_str()
            } else {
                selected
            };
            let family = self
                .find_product(prod_id)
                .map(|p| p.family)
                .unwrap_or(GameFamily::Q1);
            let default_monster = match family {
                GameFamily::Q1 => "shambler",
                GameFamily::Q2 => "tank",
                GameFamily::Q3 => "visor",
            };
            return Some(CharacterPreviewRequest::monster(
                prod_id,
                family,
                default_monster,
                None,
            ));
        }
        Some(self.character_preview_for(
            if dd.stage == "character" {
                candidate.as_deref()
            } else {
                None
            },
            if dd.stage == "model" {
                candidate.as_deref()
            } else {
                None
            },
            if dd.stage == "skin" {
                candidate.as_deref()
            } else {
                None
            },
            if dd.stage == "topColor" {
                candidate.as_deref()
            } else {
                None
            },
            if dd.stage == "bottomColor" {
                candidate.as_deref()
            } else {
                None
            },
        ))
    }

    fn character_preview_for(
        &self,
        override_char: Option<&str>,
        override_model: Option<&str>,
        override_skin: Option<&str>,
        override_top: Option<&str>,
        override_bottom: Option<&str>,
    ) -> CharacterPreviewRequest {
        let char_prod_id = override_char.unwrap_or(&self.custom.character);
        let prod = self.find_product(char_prod_id);
        let family = prod.map(|p| p.family).unwrap_or(GameFamily::Q1);
        let model = if let Some(m) = override_model {
            m.to_string()
        } else if override_char.is_some() {
            prod.and_then(|p| p.models.first().cloned())
                .unwrap_or_else(|| match family {
                    GameFamily::Q1 => "player".to_string(),
                    GameFamily::Q2 => "male".to_string(),
                    GameFamily::Q3 => "sarge".to_string(),
                })
        } else if !self.custom.model.is_empty() {
            self.custom.model.clone()
        } else {
            match family {
                GameFamily::Q1 => "player".to_string(),
                GameFamily::Q2 => "male".to_string(),
                GameFamily::Q3 => "sarge".to_string(),
            }
        };
        let skin = if let Some(s) = override_skin {
            s.to_string()
        } else if override_char.is_some() || override_model.is_some() {
            prod.and_then(|p| p.skins_by_model.get(&model))
                .and_then(|s| s.first().cloned())
                .unwrap_or_default()
        } else {
            self.custom.skin.clone()
        };
        let top_color = override_top
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(self.custom.top_color);
        let bottom_color = override_bottom
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(self.custom.bottom_color);
        CharacterPreviewRequest::character(
            char_prod_id.to_string(),
            family,
            model,
            skin,
            top_color,
            bottom_color,
        )
    }

    fn find_product(&self, id: &str) -> Option<&CatalogProductInfo> {
        self.products.iter().find(|p| p.id == id)
    }

    pub fn refresh_saves(&mut self, user_root: Option<&str>) {
        let dir = AllSettings::data_dir(user_root).join("saves");
        let mut rows = Vec::new();
        if let Ok(read) = std::fs::read_dir(&dir) {
            for entry in read.flatten() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext != "json" && ext != "sav" {
                    continue;
                }
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("save")
                    .to_string();
                let saved_ms = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let mut label = id.clone();
                let mut map = "unknown".to_string();
                let mut game = "Quake".to_string();
                if ext == "json" {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                            if let Some(l) = val.get("label").and_then(|v| v.as_str()) {
                                label = l.to_string();
                            }
                            if let Some(m) = val.get("map").and_then(|v| v.as_str()) {
                                map = m
                                    .strip_prefix("maps/")
                                    .unwrap_or(m)
                                    .strip_suffix(".bsp")
                                    .unwrap_or(m)
                                    .to_string();
                            }
                            if let Some(p) = val.get("product").and_then(|v| v.as_str()) {
                                game = self
                                    .find_product(p)
                                    .map(|prod| prod.title.clone())
                                    .unwrap_or_else(|| p.to_string());
                            }
                        }
                    }
                }
                let thumb_path = path.with_extension("ppm");
                let (has_thumbnail, thumbnail_dims) = if thumb_path.exists() {
                    (true, read_ppm_dimensions(&thumb_path))
                } else {
                    (false, None)
                };
                rows.push(SaveRow {
                    id,
                    label,
                    map,
                    game,
                    saved_ms,
                    has_thumbnail,
                    thumbnail_dims,
                    unavailable: None,
                });
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.saved_ms));
        self.saves = rows;
    }

    fn refresh_mods(&mut self) {
        let mut rows = Vec::new();
        for p in &self.products {
            if p.id.contains("hipnotic")
                || p.id.contains("rogue")
                || p.id.contains("dopa")
                || p.id.contains("mg1")
                || p.id.contains("mg3")
                || p.id.contains("quake64")
                || p.id.contains("xatrix")
                || p.id.contains("mg2")
                || p.id.contains("n64")
                || p.id.contains("ctf")
                || p.id.contains("quakeworld")
                || p.id.contains("addon")
                || p.id.contains("missionpack")
            {
                rows.push(ModEntry {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    source: p.id.clone(),
                    enabled: false,
                    unavailable: if p.installed {
                        None
                    } else {
                        Some("Content not installed".to_string())
                    },
                });
            }
        }
        self.mods = rows;
    }

    fn refresh_library(&mut self, menu_id: &str, user_root: Option<&str>) {
        let data_dir = AllSettings::data_dir(user_root);
        let items = match menu_id {
            MENU_LIB_ADDONS => {
                let mut list = Vec::new();
                for p in &self.products {
                    if p.installed
                        && (p.id.contains("dopa")
                            || p.id.contains("mg1")
                            || p.id.contains("mg2")
                            || p.id.contains("mg3")
                            || p.id.contains("quake64")
                            || p.id.contains("n64")
                            || p.id.contains("ctf")
                            || p.id.contains("addon"))
                    {
                        list.push(LibraryItem {
                            id: p.id.clone(),
                            label: p.title.clone(),
                            detail: format!("Installed · {} maps", p.maps.len()),
                            unavailable: None,
                        });
                    }
                }
                let addons_dir = data_dir.join("addons");
                if let Ok(rd) = std::fs::read_dir(&addons_dir) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        list.push(LibraryItem {
                            id: format!("addon:{name}"),
                            label: name,
                            detail: "User add-on".to_string(),
                            unavailable: None,
                        });
                    }
                }
                if list.is_empty() {
                    self.library_status.insert(
                        menu_id.to_string(),
                        "Place Quaddicted .zip/.pak add-ons in user content/addons".to_string(),
                    );
                } else {
                    self.library_status.insert(
                        menu_id.to_string(),
                        format!("{} installed add-on(s)", list.len()),
                    );
                }
                list
            }
            MENU_LIB_DEMOS => {
                scan_dir_library(&data_dir.join("demos"), &["dem", "dm2", "dm_68"], "Demo")
            }
            MENU_LIB_MOVIES => scan_dir_library(
                &data_dir.join("movies"),
                &["cin", "roq", "ogv", "webm"],
                "Movie",
            ),
            MENU_LIB_CONFIGS => {
                let mut list = scan_dir_library(&data_dir.join("configs"), &["cfg"], "Config");
                if data_dir.join("preferences.json").exists() {
                    list.insert(
                        0,
                        LibraryItem {
                            id: "preferences.json".into(),
                            label: "preferences.json".into(),
                            detail: "Active user preferences".into(),
                            unavailable: None,
                        },
                    );
                }
                list
            }
            MENU_LIB_PROFILES => scan_dir_library(
                &data_dir.join("server-profiles"),
                &["json"],
                "Server profile",
            ),
            MENU_LIB_PROGRESS => {
                let installed = self.products.iter().filter(|p| p.installed).count();
                vec![
                    LibraryItem {
                        id: "installed-games".into(),
                        label: "Installed catalog titles".into(),
                        detail: format!("{installed} / {}", self.products.len()),
                        unavailable: None,
                    },
                    LibraryItem {
                        id: "saves-count".into(),
                        label: "Saved games".into(),
                        detail: format!("{} slot(s)", self.saves.len()),
                        unavailable: None,
                    },
                ]
            }
            _ => Vec::new(),
        };
        self.library_entries.insert(menu_id.to_string(), items);
    }

    // -------------------------------------------------------------------------
    // Input Routing
    // -------------------------------------------------------------------------

    pub fn handle_key(
        &mut self,
        scancode: i32,
        down: bool,
        repeat: bool,
        ctx: &MenuHostContext,
    ) -> Vec<MenuEffect> {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return Vec::new();
        };
        if self.busy {
            return Vec::new();
        }
        let ui_key = scancode_to_ui_key(scancode);
        let raw_name = sdl_scancode_to_key_name(scancode);

        // Special TS Escape rules:
        // - Main startup menu never closes on Escape.
        // - Death menu ignores Escape.
        // - Custom game open dropdown closes/retreats dropdown instead of leaving Custom game.
        if down && !repeat && ui_key == Some(UiKey::Escape) && !self.controller.capturing_binding {
            if active == MENU_MAIN || active == MENU_DEATH {
                return Vec::new();
            }
            if active == MENU_SESSION && self.dropdown.is_some() {
                if !self.retreat_dropdown_stage() {
                    self.dropdown = None;
                    self.builder_preview_focus_armed = false;
                }
                self.controller.queue_sound("close");
                return Vec::new();
            }
        }

        // Custom Game dropdown PageUp/PageDown + keyboard preview arming
        if active == MENU_SESSION && self.dropdown.is_some() {
            if let Some(k) = ui_key {
                if matches!(
                    k,
                    UiKey::Tab
                        | UiKey::Up
                        | UiKey::Down
                        | UiKey::Left
                        | UiKey::Right
                        | UiKey::PageUp
                        | UiKey::PageDown
                        | UiKey::Home
                        | UiKey::End
                ) {
                    self.builder_preview_focus_armed = true;
                }
                if down && (k == UiKey::PageDown || k == UiKey::PageUp) {
                    self.scroll_builder_dropdown(if k == UiKey::PageDown { 7 } else { -7 });
                    return Vec::new();
                }
            }
        }

        let menu = self.build_menu(&active, ctx);
        let events = if let Some(k) = ui_key {
            self.controller
                .handle_key(menu, k, down, raw_name.as_deref())
        } else if self.controller.capturing_binding && down {
            if let Some(name) = raw_name {
                self.controller.capturing_binding = false;
                vec![UiControlEvent::BindingCaptured { input_name: name }]
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        self.process_events(&active, events, ctx)
    }

    pub fn handle_text(&mut self, text: &str, ctx: &MenuHostContext) -> Vec<MenuEffect> {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return Vec::new();
        };
        let menu = self.build_menu(&active, ctx);
        let events = self.controller.handle_text(menu, text);
        self.process_events(&active, events, ctx)
    }

    pub fn handle_mouse_motion(
        &mut self,
        px: f32,
        py: f32,
        ctx: &MenuHostContext,
    ) -> Vec<MenuEffect> {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return Vec::new();
        };
        let menu = self.build_menu(&active, ctx);
        let events = self.controller.handle_mouse_motion(menu, px, py);
        self.process_events(&active, events, ctx)
    }

    pub fn handle_mouse_button(
        &mut self,
        button: u8,
        down: bool,
        px: f32,
        py: f32,
        ctx: &MenuHostContext,
    ) -> Vec<MenuEffect> {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return Vec::new();
        };
        // Right click on main / death does not pop; on open dropdown retreats/closes dropdown.
        if down && button == 3 && !self.controller.capturing_binding {
            if active == MENU_MAIN || active == MENU_DEATH {
                return Vec::new();
            }
            if active == MENU_SESSION && self.dropdown.is_some() {
                if !self.retreat_dropdown_stage() {
                    self.dropdown = None;
                    self.builder_preview_focus_armed = false;
                }
                self.controller.queue_sound("close");
                return Vec::new();
            }
        }
        let menu = self.build_menu(&active, ctx);
        let events = self
            .controller
            .handle_mouse_button(menu, button, down, px, py);
        self.process_events(&active, events, ctx)
    }

    pub fn handle_mouse_wheel(&mut self, delta_y: i32, ctx: &MenuHostContext) -> Vec<MenuEffect> {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return Vec::new();
        };
        if active == MENU_SESSION && self.dropdown.is_some() && delta_y != 0 {
            self.scroll_builder_dropdown(if delta_y < 0 { 1 } else { -1 });
            return Vec::new();
        }
        if active == MENU_LOAD && delta_y != 0 && !self.saves.is_empty() {
            let pages = self.saves.len().div_ceil(5).max(1);
            if delta_y < 0 {
                self.save_page = (self.save_page + 1).min(pages - 1);
            } else {
                self.save_page = self.save_page.saturating_sub(1);
            }
            return Vec::new();
        }
        let menu = self.build_menu(&active, ctx);
        let events = self.controller.handle_mouse_wheel(menu, delta_y);
        self.process_events(&active, events, ctx)
    }

    // -------------------------------------------------------------------------
    // Native Campaigns & Custom Builder Helpers
    // -------------------------------------------------------------------------

    #[cfg(test)]
    fn native_campaigns(&self) -> Vec<&NativePreset> {
        let sp_presets: Vec<&NativePreset> = self
            .presets
            .iter()
            .filter(|p| {
                p.family == self.native_family
                    && p.mode == "singleplayer"
                    && p.rules == "standard"
                    && self
                        .find_product(&p.product_id)
                        .is_none_or(|prod| !is_multiplayer_only_product(prod))
            })
            .collect();
        let has_both_editions = sp_presets.iter().any(|p| p.edition == "classic")
            && sp_presets.iter().any(|p| p.edition == "rerelease");
        let mut order: Vec<String> = Vec::new();
        let mut by_label: HashMap<String, Vec<&NativePreset>> = HashMap::new();
        for p in sp_presets {
            if !by_label.contains_key(&p.label) {
                order.push(p.label.clone());
            }
            by_label.entry(p.label.clone()).or_default().push(p);
        }
        order
            .into_iter()
            .filter_map(|lbl| {
                let list = by_label.get(&lbl)?;
                if has_both_editions && self.native_family != GameFamily::Q3 {
                    list.iter()
                        .find(|p| p.edition == self.native_edition)
                        .copied()
                } else {
                    list.iter()
                        .find(|p| p.edition == self.native_edition)
                        .or_else(|| list.first())
                        .copied()
                }
            })
            .collect()
    }

    fn native_pack_has_edition_toggle(&self) -> bool {
        if !self.native_show_addons && self.native_family == GameFamily::Q3 {
            return false;
        }
        let mut has_classic = false;
        let mut has_rerelease = false;
        for p in &self.presets {
            if p.id != p.product_id {
                continue;
            }
            let in_view = if self.native_show_addons {
                is_addon_product_id(&p.product_id)
            } else {
                p.family == self.native_family && !is_addon_product_id(&p.product_id)
            };
            if !in_view {
                continue;
            }
            if p.edition == "classic" {
                has_classic = true;
            } else if p.edition == "rerelease" {
                has_rerelease = true;
            }
        }
        has_classic && has_rerelease
    }

    /// Unified game-first pack list for `MENU_NATIVE_CAMPAIGN`:
    /// - When `native_show_addons` is true, lists all installed community add-ons (`QDOOM`, `Honey`,
    ///   `Rubicon 2`, etc.) deduplicated by edition (respecting the `Classic` / `Rerelease` toggle).
    /// - Otherwise lists every official pack in `native_family` + `native_edition` (including MP
    ///   packs like QuakeWorld & CTF packs so nothing is hidden), keeping add-ons cleanly in Add-ons.
    pub fn native_pack_presets(&self) -> Vec<&NativePreset> {
        let raw_packs: Vec<&NativePreset> = self
            .presets
            .iter()
            .filter(|p| {
                p.id == p.product_id
                    && if self.native_show_addons {
                        is_addon_product_id(&p.product_id)
                    } else {
                        p.family == self.native_family && !is_addon_product_id(&p.product_id)
                    }
            })
            .collect();
        if self.native_pack_has_edition_toggle() {
            if self.native_show_addons {
                // Deduplicate Classic/Rerelease pairs of the same add-on while preserving order
                // and keeping single-edition add-ons reachable.
                let mut order: Vec<(&'static str, String)> = Vec::new();
                let mut by_key: HashMap<(&'static str, String), Vec<&NativePreset>> =
                    HashMap::new();
                for p in raw_packs {
                    let key = (family_code(p.family), p.label.to_ascii_lowercase());
                    if !by_key.contains_key(&key) {
                        order.push(key.clone());
                    }
                    by_key.entry(key).or_default().push(p);
                }
                order
                    .into_iter()
                    .filter_map(|key| {
                        let list = by_key.get(&key)?;
                        list.iter()
                            .find(|p| p.edition == self.native_edition)
                            .or_else(|| list.first())
                            .copied()
                    })
                    .collect()
            } else {
                raw_packs
                    .into_iter()
                    .filter(|p| {
                        if self.native_edition == "classic" {
                            p.edition == "classic" || p.edition == "quakeworld"
                        } else {
                            p.edition == "rerelease"
                        }
                    })
                    .collect()
            }
        } else {
            raw_packs
        }
    }

    fn has_installed_addons(&self) -> bool {
        self.presets
            .iter()
            .any(|p| p.id == p.product_id && is_addon_product_id(&p.product_id))
    }

    /// Resolve smart default map for `(product, launch_mode)` when opening Game setup or changing Mode.
    fn default_map_for_launch(&self, product_id: &str, launch_mode: &str) -> Option<String> {
        let prod = self.find_product(product_id)?;
        Some(default_map_for_launch_mode(prod, launch_mode))
    }

    pub fn horde_presets(&self) -> Vec<&NativePreset> {
        let fam_horde: Vec<&NativePreset> = self
            .presets
            .iter()
            .filter(|p| p.family == self.horde_family && p.rules == "horde")
            .collect();
        if self.horde_family == GameFamily::Q3 {
            return fam_horde;
        }
        let has_both = fam_horde.iter().any(|p| p.edition == "classic")
            && fam_horde.iter().any(|p| p.edition == "rerelease");
        if has_both {
            fam_horde
                .into_iter()
                .filter(|p| p.edition == self.native_edition)
                .collect()
        } else {
            fam_horde
        }
    }

    pub fn multiplayer_presets(&self) -> Vec<&NativePreset> {
        let fam_mp: Vec<&NativePreset> = self
            .presets
            .iter()
            .filter(|p| p.family == self.mp_family && (p.mode == "deathmatch" || p.mode == "coop"))
            .collect();
        if self.mp_family == GameFamily::Q3 {
            return fam_mp;
        }
        let has_both = fam_mp.iter().any(|p| p.edition == "classic")
            && fam_mp.iter().any(|p| p.edition == "rerelease");
        if has_both {
            fam_mp
                .into_iter()
                .filter(|p| p.edition == self.native_edition)
                .collect()
        } else {
            fam_mp
        }
    }

    /// Resolve `"native"` / `"map"` enemy product for Custom Game: when `map_product` shares
    /// the same family as `self.custom.product`, prefer the installed edition matching
    /// `self.custom.product`.
    fn resolve_native_enemy_product(&self, map_prod: &str) -> String {
        let Some(base_p) = self.find_product(&self.custom.product) else {
            return map_prod.to_string();
        };
        let Some(map_p) = self.find_product(map_prod) else {
            return map_prod.to_string();
        };
        if base_p.family == map_p.family
            && base_p.family != GameFamily::Q3
            && base_p.edition != map_p.edition
            && (base_p.edition == "classic" || base_p.edition == "rerelease")
        {
            let target_seg = format!("-{}-", base_p.edition);
            let candidate = if map_prod.contains("-classic-") {
                map_prod.replacen("-classic-", &target_seg, 1)
            } else if map_prod.contains("-rerelease-") {
                map_prod.replacen("-rerelease-", &target_seg, 1)
            } else {
                String::new()
            };
            if !candidate.is_empty() && self.find_product(&candidate).is_some_and(|c| c.installed) {
                return candidate;
            }
        }
        map_prod.to_string()
    }

    fn custom_rows(&self) -> Vec<SelectionRow> {
        let choice_for_product = |p: &CatalogProductInfo,
                                  include_edition: bool,
                                  label_override: Option<String>|
         -> SelectionChoice {
            let label = label_override.unwrap_or_else(|| {
                if (p.edition == "quakeworld" || p.id.contains("quakeworld"))
                    && !p.title.to_ascii_lowercase().contains("quakeworld")
                {
                    format!("{} (QuakeWorld)", p.title)
                } else {
                    p.title.clone()
                }
            });
            let edition = if include_edition && p.family != GameFamily::Q3 {
                if p.edition == "rerelease" {
                    Some("rerelease".to_string())
                } else {
                    // Map `"quakeworld"` (and `"classic"`) to `"classic"` with distinct labels
                    // so `variant_key` stays unique and QuakeWorld never hides behind the 2-way toggle!
                    Some("classic".to_string())
                }
            } else {
                None
            };
            SelectionChoice {
                id: p.id.clone(),
                label,
                group: Some(family_label(p.family).to_string()),
                edition,
                unavailable: if p.installed {
                    None
                } else {
                    Some(format!("{} is not installed", p.title))
                },
            }
        };
        let product_choices = |include_edition: bool| -> Vec<SelectionChoice> {
            self.products
                .iter()
                .filter(|p| p.edition != "demo" || p.installed)
                .map(|p| choice_for_product(p, include_edition, None))
                .collect()
        };

        let map_prod = self.find_product(&self.custom.map_product);
        let map_choices: Vec<SelectionChoice> = map_prod
            .map(|p| {
                p.maps
                    .iter()
                    .map(|m| {
                        let short = m
                            .strip_prefix("maps/")
                            .unwrap_or(m)
                            .strip_suffix(".bsp")
                            .unwrap_or(m);
                        let label = p
                            .map_labels
                            .get(m)
                            .cloned()
                            .unwrap_or_else(|| short.to_string());
                        SelectionChoice {
                            id: m.clone(),
                            label,
                            group: None,
                            edition: None,
                            unavailable: None,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let char_prod = self.find_product(&self.custom.character);
        let char_family = char_prod.map(|p| p.family).unwrap_or(GameFamily::Q1);
        let model_choices: Vec<SelectionChoice> = char_prod
            .map(|p| {
                if p.models.is_empty() {
                    vec![SelectionChoice {
                        id: "player".into(),
                        label: "Quake player".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    }]
                } else {
                    p.models
                        .iter()
                        .map(|m| SelectionChoice {
                            id: m.clone(),
                            label: if p.family == GameFamily::Q1 && m == "player" {
                                "Quake player".to_string()
                            } else {
                                m.clone()
                            },
                            group: None,
                            edition: None,
                            unavailable: None,
                        })
                        .collect()
                }
            })
            .unwrap_or_default();

        let current_title = self
            .find_product(&self.custom.product)
            .map(|p| p.title.clone())
            .unwrap_or_else(|| "Quake".to_string());
        let map_family = self
            .find_product(&self.custom.map_product)
            .map(|p| p.family)
            .unwrap_or(GameFamily::Q1);
        let map_title = self
            .find_product(&self.custom.map_product)
            .map(|p| p.title.clone())
            .unwrap_or_else(|| current_title.clone());
        let monster_product_choices = || -> Vec<SelectionChoice> {
            self.products
                .iter()
                .filter(|p| !is_multiplayer_only_product(p) && (p.edition != "demo" || p.installed))
                .map(|p| {
                    let lbl = if p.family == GameFamily::Q3 {
                        Some(format!("{} bots", p.title))
                    } else {
                        None
                    };
                    choice_for_product(p, true, lbl)
                })
                .collect()
        };
        let weapon_product_choices = || -> Vec<SelectionChoice> {
            let mut list = vec![SelectionChoice {
                id: "native".into(),
                label: format!("{current_title} weapons"),
                group: None,
                edition: None,
                unavailable: None,
            }];
            list.extend(product_choices(true));
            list
        };
        let enemy_choices = {
            let native_lbl = if map_family == GameFamily::Q3 {
                format!("{map_title} bots")
            } else {
                format!("{current_title} authored monsters")
            };
            let mut c = vec![
                SelectionChoice {
                    id: "native".into(),
                    label: native_lbl,
                    group: None,
                    edition: None,
                    unavailable: None,
                },
                SelectionChoice {
                    id: "custom".into(),
                    label: "Custom roster".into(),
                    group: None,
                    edition: None,
                    unavailable: None,
                },
            ];
            c.extend(monster_product_choices());
            c
        };
        let mut char_choices = product_choices(true);
        if !char_choices.iter().any(|c| c.id == self.custom.character) {
            if let Some(p) = self.find_product(&self.custom.character) {
                char_choices.push(choice_for_product(p, true, None));
            }
        }

        let mut rows = vec![
            SelectionRow {
                id: "product".into(),
                label: "Game".into(),
                value: self.custom.product.clone(),
                choices: product_choices(true),
            },
            SelectionRow {
                id: "mapProduct".into(),
                label: "Map set".into(),
                value: self.custom.map_product.clone(),
                choices: product_choices(true),
            },
            SelectionRow {
                id: "map".into(),
                label: "Starting map".into(),
                value: self.custom.map.clone(),
                choices: map_choices,
            },
            SelectionRow {
                id: "enemies".into(),
                label: if map_family == GameFamily::Q3 {
                    "Enemies".into()
                } else {
                    "Monsters".into()
                },
                value: self.custom.enemies.clone(),
                choices: enemy_choices,
            },
            SelectionRow {
                id: "character".into(),
                label: "Character".into(),
                value: self.custom.character.clone(),
                choices: char_choices,
            },
            SelectionRow {
                id: "model".into(),
                label: "Character model".into(),
                value: self.custom.model.clone(),
                choices: model_choices,
            },
        ];

        if char_family == GameFamily::Q1 {
            let color_choices: Vec<SelectionChoice> = Q1_COLOR_NAMES
                .iter()
                .enumerate()
                .map(|(i, name)| SelectionChoice {
                    id: i.to_string(),
                    label: (*name).to_string(),
                    group: None,
                    edition: None,
                    unavailable: None,
                })
                .collect();
            rows.push(SelectionRow {
                id: "topColor".into(),
                label: "Shirt color".into(),
                value: self.custom.top_color.to_string(),
                choices: color_choices.clone(),
            });
            rows.push(SelectionRow {
                id: "bottomColor".into(),
                label: "Pants color".into(),
                value: self.custom.bottom_color.to_string(),
                choices: color_choices,
            });
        } else {
            let skins = char_prod
                .and_then(|p| p.skins_by_model.get(&self.custom.model))
                .cloned()
                .unwrap_or_else(|| vec!["default".to_string()]);
            rows.push(SelectionRow {
                id: "skin".into(),
                label: "Skin".into(),
                value: self.custom.skin.clone(),
                choices: skins
                    .into_iter()
                    .map(|s| SelectionChoice {
                        id: s.clone(),
                        label: if s.is_empty() {
                            "Default".to_string()
                        } else {
                            s
                        },
                        group: None,
                        edition: None,
                        unavailable: None,
                    })
                    .collect(),
            });
        }

        let mut mv_choices: Vec<SelectionChoice> = [
            ("q1-classic-id1", "Quake (NetQuake 72Hz)"),
            ("q1-quakeworld", "QuakeWorld (72Hz Bunnyhop)"),
            ("q2-classic-baseq2", "Quake II (Classic 10Hz)"),
            ("q2-rerelease-baseq2", "Quake II (Rerelease 40Hz)"),
            ("q2-rerelease-n64", "Quake II 64"),
            ("q3-baseq3", "Quake III Arena (125Hz Strafe)"),
        ]
        .into_iter()
        .map(|(id, label)| SelectionChoice {
            id: id.into(),
            label: label.into(),
            group: None,
            edition: None,
            unavailable: None,
        })
        .collect();
        if self.custom.movement == "q1-rerelease-id1" {
            mv_choices.push(SelectionChoice {
                id: "q1-rerelease-id1".into(),
                label: "Quake (Rerelease 72Hz)".into(),
                group: None,
                edition: None,
                unavailable: None,
            });
        } else if !mv_choices.iter().any(|c| c.id == self.custom.movement) {
            let fallback_lbl = self
                .find_product(&self.custom.movement)
                .map(|p| p.title.clone())
                .unwrap_or_else(|| self.custom.movement.clone());
            mv_choices.push(SelectionChoice {
                id: self.custom.movement.clone(),
                label: fallback_lbl,
                group: None,
                edition: None,
                unavailable: None,
            });
        }
        rows.extend([
            SelectionRow {
                id: "movement".into(),
                label: "Movement".into(),
                value: self.custom.movement.clone(),
                choices: mv_choices,
            },
            SelectionRow {
                id: "weapons".into(),
                label: "Weapons".into(),
                value: self.custom.weapons.clone(),
                choices: weapon_product_choices(),
            },
            SelectionRow {
                id: "seats".into(),
                label: "Players".into(),
                value: self.custom.seats.clone(),
                choices: ["1", "2", "3", "4"]
                    .iter()
                    .map(|s| SelectionChoice {
                        id: (*s).into(),
                        label: (*s).into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    })
                    .collect(),
            },
            SelectionRow {
                id: "mode".into(),
                label: "Mode".into(),
                value: self.custom.mode.clone(),
                choices: vec![
                    SelectionChoice {
                        id: "singleplayer".into(),
                        label: "Single player".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "coop".into(),
                        label: "Cooperative".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "deathmatch".into(),
                        label: "Deathmatch".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                ],
            },
            SelectionRow {
                id: "rules".into(),
                label: "Rules".into(),
                value: self.custom.rules.clone(),
                choices: vec![
                    ("standard", "Standard"),
                    ("horde", "Horde"),
                    ("ctf", "Capture the Flag"),
                    ("threewave", "ThreeWave CTF"),
                    ("lmctf", "Loki's Minions CTF"),
                    ("1fctf", "One-Flag CTF"),
                    ("obelisk", "Overload"),
                    ("harvester", "Harvester"),
                    ("tourney", "Tournament (1v1)"),
                    ("tag", "Tag"),
                    ("deathball", "DeathBall"),
                ]
                .into_iter()
                .map(|(id, label)| SelectionChoice {
                    id: id.into(),
                    label: label.into(),
                    group: None,
                    edition: None,
                    unavailable: None,
                })
                .collect(),
            },
            SelectionRow {
                id: "skill".into(),
                label: "Difficulty".into(),
                value: self.custom.skill.clone(),
                choices: vec![
                    ("0", "Easy"),
                    ("1", "Normal"),
                    ("2", "Hard"),
                    ("3", "Nightmare"),
                ]
                .into_iter()
                .map(|(id, label)| SelectionChoice {
                    id: id.into(),
                    label: label.into(),
                    group: None,
                    edition: None,
                    unavailable: None,
                })
                .collect(),
            },
            SelectionRow {
                id: "grapple".into(),
                label: "Hook".into(),
                value: self.custom.grapple.clone(),
                choices: vec![
                    ("disabled", "Off"),
                    ("slot", "Weapon slot"),
                    ("offhand", "Offhand"),
                ]
                .into_iter()
                .map(|(id, label)| SelectionChoice {
                    id: id.into(),
                    label: label.into(),
                    group: None,
                    edition: None,
                    unavailable: None,
                })
                .collect(),
            },
        ]);
        if self.custom.grapple != "disabled" && self.custom.grapple != "off" {
            rows.push(SelectionRow {
                id: "grappleStyle".into(),
                label: "Hook style".into(),
                value: self.custom.grapple_style.clone(),
                choices: vec![
                    ("q1-ctf", "ThreeWave CTF (Q1)"),
                    ("q2-ctf", "Quake II CTF"),
                    ("q2-lmctf", "Loki's Minions CTF"),
                ]
                .into_iter()
                .map(|(id, label)| SelectionChoice {
                    id: id.into(),
                    label: label.into(),
                    group: None,
                    edition: None,
                    unavailable: None,
                })
                .collect(),
            });
        }
        rows.extend([
            SelectionRow {
                id: "grenades".into(),
                label: "Grenades".into(),
                value: self.custom.grenades.clone(),
                choices: vec![
                    SelectionChoice {
                        id: "disabled".into(),
                        label: "Off".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "enabled".into(),
                        label: "On".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                ],
            },
            SelectionRow {
                id: "balancePreset".into(),
                label: "Balance".into(),
                value: self.settings.balance_preset.clone(),
                choices: vec![
                    SelectionChoice {
                        id: "authentic".into(),
                        label: "Authentic Raw".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "normalized".into(),
                        label: "Normalized".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                ],
            },
            SelectionRow {
                id: "environment".into(),
                label: "Environment".into(),
                value: self.settings.audio_environment.clone(),
                choices: vec![
                    SelectionChoice {
                        id: "audio-content".into(),
                        label: "Match audio content".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "q2-rerelease-baseq2".into(),
                        label: "Quake II Rerelease Reverb".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "disabled".into(),
                        label: "Off".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                ],
            },
            SelectionRow {
                id: "doppler".into(),
                label: "Doppler".into(),
                value: self.settings.audio_doppler.clone(),
                choices: vec![
                    SelectionChoice {
                        id: "source".into(),
                        label: "Match game".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                    SelectionChoice {
                        id: "disabled".into(),
                        label: "Off".into(),
                        group: None,
                        edition: None,
                        unavailable: None,
                    },
                ],
            },
        ]);
        rows
    }

    fn apply_custom_choice(&mut self, field: &str, value: &str) {
        match field {
            "product" => {
                // Update `product`, `map_product`, and `map` (default authored start map) —
                // NEVER overwrite customized movement/weapons/character/enemies!
                self.custom.product = value.to_string();
                self.custom.map_product = value.to_string();
                if let Some(p) = self.find_product(value).cloned() {
                    self.custom.map = p.default_map.clone();
                }
            }
            "mapProduct" => {
                self.custom.map_product = value.to_string();
                if let Some(p) = self.find_product(value).cloned() {
                    self.custom.map = p.default_map.clone();
                }
            }
            "map" => self.custom.map = value.to_string(),
            "enemies" => self.custom.enemies = value.to_string(),
            "character" => {
                self.custom.character = value.to_string();
                if let Some(p) = self.find_product(value).cloned() {
                    let (m, s) = default_character_model_and_skin(&p);
                    self.custom.model = m;
                    self.custom.skin = s;
                }
            }
            "model" => {
                self.custom.model = value.to_string();
                if let Some(p) = self.find_product(&self.custom.character) {
                    if let Some(skins) = p.skins_by_model.get(value) {
                        if !skins.contains(&self.custom.skin) {
                            self.custom.skin = skins.first().cloned().unwrap_or_default();
                        }
                    }
                }
            }
            "skin" => self.custom.skin = value.to_string(),
            "topColor" => {
                if let Ok(n) = value.parse::<u8>() {
                    self.custom.top_color = n.min(13);
                }
            }
            "bottomColor" => {
                if let Ok(n) = value.parse::<u8>() {
                    self.custom.bottom_color = n.min(13);
                }
            }
            "movement" => self.custom.movement = value.to_string(),
            "weapons" => self.custom.weapons = value.to_string(),
            "seats" => self.custom.seats = value.to_string(),
            "mode" => self.custom.mode = value.to_string(),
            "rules" => self.custom.rules = value.to_string(),
            "skill" => self.custom.skill = value.to_string(),
            "grapple" => self.custom.grapple = value.to_string(),
            "grappleStyle" => self.custom.grapple_style = value.to_string(),
            "grenades" => self.custom.grenades = value.to_string(),
            "balancePreset" => self.settings.balance_preset = value.to_string(),
            "environment" => self.settings.audio_environment = value.to_string(),
            "doppler" => self.settings.audio_doppler = value.to_string(),
            _ => {}
        }
    }

    fn open_builder_dropdown(&mut self, field: &str) {
        let rows = self.custom_rows();
        let Some(row) = rows.iter().find(|r| r.id == field) else {
            return;
        };
        let (edition, collapsed, scroll) = dropdown_open_state(row);
        self.dropdown = Some(BuilderDropdownState {
            field: field.to_string(),
            stage: field.to_string(),
            edition,
            collapsed,
            scroll,
        });
        self.builder_preview_focus_armed = false;
    }

    fn stage_chain(field: &str) -> &'static [&'static str] {
        match field {
            // Selecting a Map set (`mapProduct`) sets `self.custom.map = p.default_map`
            // (e.g. `maps/start.bsp`) automatically and closes the dropdown immediately —
            // NEVER force the user into a second map picker stage!
            "character" => &["character", "model", "skin", "topColor", "bottomColor"],
            _ => &[],
        }
    }

    fn advance_dropdown_stage(&mut self) -> bool {
        let Some(dd) = self.dropdown.clone() else {
            return false;
        };
        let chain = Self::stage_chain(&dd.field);
        let Some(pos) = chain.iter().position(|&s| s == dd.stage) else {
            return false;
        };
        let rows = self.custom_rows();
        let Some(&next_stage) = chain[pos + 1..]
            .iter()
            .find(|&&s| rows.iter().any(|r| r.id == s))
        else {
            return false;
        };
        let Some(row) = rows.iter().find(|r| r.id == next_stage) else {
            return false;
        };
        let (edition, collapsed, scroll) = dropdown_open_state(row);
        self.dropdown = Some(BuilderDropdownState {
            field: dd.field,
            stage: next_stage.to_string(),
            edition,
            collapsed,
            scroll,
        });
        true
    }

    fn retreat_dropdown_stage(&mut self) -> bool {
        let Some(dd) = self.dropdown.clone() else {
            return false;
        };
        if dd.stage == dd.field {
            return false;
        }
        let chain = Self::stage_chain(&dd.field);
        let Some(pos) = chain.iter().position(|&s| s == dd.stage) else {
            return false;
        };
        let rows = self.custom_rows();
        let Some(&prev_stage) = chain[..pos]
            .iter()
            .rev()
            .find(|&&s| rows.iter().any(|r| r.id == s))
        else {
            return false;
        };
        let Some(row) = rows.iter().find(|r| r.id == prev_stage) else {
            return false;
        };
        let (edition, collapsed, scroll) = dropdown_open_state(row);
        self.dropdown = Some(BuilderDropdownState {
            field: dd.field,
            stage: prev_stage.to_string(),
            edition,
            collapsed,
            scroll,
        });
        true
    }

    fn scroll_builder_dropdown(&mut self, delta: isize) {
        let Some(dd) = self.dropdown.clone() else {
            return;
        };
        let rows = self.custom_rows();
        let Some(row) = rows.iter().find(|r| r.id == dd.stage) else {
            return;
        };
        let entries = dropdown_entries(row, dd.edition.as_deref(), &dd.collapsed);
        let staged = dd.stage != dd.field;
        let visible = if dd.edition.is_none() { 8 } else { 7 } - usize::from(staged);
        let max_scroll = entries.len().saturating_sub(visible);
        let next = (dd.scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
        if let Some(mut_dd) = self.dropdown.as_mut() {
            mut_dd.scroll = next;
        }
    }

    // -------------------------------------------------------------------------
    // Menu Definitions (`build_menu`)
    // -------------------------------------------------------------------------

    pub fn build_menu(&self, id: &str, ctx: &MenuHostContext) -> UiMenu {
        let btn = |cid: &str, label: &str, row: usize, wide: bool| -> UiControl {
            UiControl::button(
                format!("ui:startup:{cid}"),
                label,
                UiRect::new(
                    64.0,
                    114.0 + row as f32 * 33.0,
                    if wide { 512.0 } else { 224.0 },
                    29.0,
                ),
            )
            .with_enabled(!self.busy)
        };
        let back_wide = || btn("back", "Back", 9, true);

        match id {
            MENU_MAIN => UiMenu {
                id: id.into(),
                title: String::new(),
                controls: vec![
                    btn("play-game", "Play a game", 0, false),
                    btn("multiplayer", "Multiplayer", 1, false),
                    btn("load", "Load Game", 2, false),
                    btn("options", "Options", 3, false),
                    btn("library", "Library", 4, false),
                    btn("quit", "Quit", 5, false),
                ],
                scroll: None,
            },
            MENU_NATIVE_FAMILY => {
                let mut controls = Vec::new();
                for (i, (fam, label)) in [
                    (GameFamily::Q1, "Quake"),
                    (GameFamily::Q2, "Quake II"),
                    (GameFamily::Q3, "Quake III"),
                ]
                .iter()
                .enumerate()
                {
                    let has = self.presets.iter().any(|p| {
                        p.id == p.product_id
                            && p.family == *fam
                            && !is_addon_product_id(&p.product_id)
                    });
                    controls.push(
                        btn(&format!("game:{}", family_code(*fam)), label, i, true)
                            .with_enabled(!self.busy && has),
                    );
                }
                controls.push(
                    btn("game:addons", "Add-ons", 3, true)
                        .with_enabled(!self.busy && self.has_installed_addons()),
                );
                controls.push(btn("custom", "Custom game", 4, true));
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_NATIVE_CAMPAIGN => {
                let has_toggle = self.native_pack_has_edition_toggle();
                let offset = usize::from(has_toggle);
                let packs = self.native_pack_presets();
                let per_page = 8 - offset;
                let pages = packs.len().div_ceil(per_page).max(1);
                let page = self.campaign_page.min(pages - 1);

                let mut controls = Vec::new();
                for (idx, preset) in packs
                    .iter()
                    .skip(page * per_page)
                    .take(per_page)
                    .enumerate()
                {
                    let label = if preset.unavailable.is_some() {
                        format!("{} (unavailable)", preset.label)
                    } else {
                        preset.label.clone()
                    };
                    controls.push(
                        btn(&format!("preset:{}", preset.id), &label, offset + idx, true)
                            .with_enabled(!self.busy && preset.unavailable.is_none()),
                    );
                }
                if has_toggle {
                    for (i, (ed, lbl)) in [("classic", "Classic"), ("rerelease", "Rerelease")]
                        .iter()
                        .enumerate()
                    {
                        let text = if self.native_edition == *ed {
                            format!("> {lbl}")
                        } else {
                            (*lbl).to_string()
                        };
                        controls.push(UiControl::button(
                            format!("ui:startup:edition-{ed}"),
                            text,
                            UiRect::new(if i == 0 { 64.0 } else { 328.0 }, 114.0, 248.0, 29.0),
                        ));
                    }
                }
                if pages > 1 {
                    let more_lbl = if self.native_show_addons {
                        format!("More add-ons ({}/{pages})", page + 1)
                    } else {
                        format!("More packs ({}/{pages})", page + 1)
                    };
                    controls.push(btn("campaign-page", &more_lbl, 8, true));
                }
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_HORDE => {
                let show_edition = self.horde_family != GameFamily::Q3;
                let start_row = 1 + usize::from(show_edition);
                let presets = self.horde_presets();
                let per_page = 8 - start_row;
                let pages = presets.len().div_ceil(per_page).max(1);
                let page = self.horde_page.min(pages - 1);

                let mut controls = Vec::new();
                for (idx, preset) in presets
                    .iter()
                    .skip(page * per_page)
                    .take(per_page)
                    .enumerate()
                {
                    let label = if preset.unavailable.is_some() {
                        format!("{} (unavailable)", preset.label)
                    } else {
                        preset.label.clone()
                    };
                    controls.push(
                        btn(
                            &format!("preset:{}", preset.id),
                            &label,
                            start_row + idx,
                            true,
                        )
                        .with_enabled(!self.busy && preset.unavailable.is_none()),
                    );
                }
                for (fam, lbl, rx, rw) in [
                    (GameFamily::Q1, "Quake", 64.0, 165.0),
                    (GameFamily::Q2, "Quake II", 237.0, 166.0),
                    (GameFamily::Q3, "Quake III", 411.0, 165.0),
                ] {
                    let text = if self.horde_family == fam {
                        format!("> {lbl}")
                    } else {
                        lbl.to_string()
                    };
                    controls.push(
                        UiControl::button(
                            format!("ui:startup:horde-family:{}", family_code(fam)),
                            text,
                            UiRect::new(rx, 114.0, rw, 29.0),
                        )
                        .with_enabled(!self.busy),
                    );
                }
                if show_edition {
                    for (i, (ed, lbl)) in [("classic", "Classic"), ("rerelease", "Rerelease")]
                        .iter()
                        .enumerate()
                    {
                        let text = if self.native_edition == *ed {
                            format!("> {lbl}")
                        } else {
                            (*lbl).to_string()
                        };
                        controls.push(
                            UiControl::button(
                                format!("ui:startup:edition-{ed}"),
                                text,
                                UiRect::new(if i == 0 { 64.0 } else { 328.0 }, 147.0, 248.0, 29.0),
                            )
                            .with_enabled(!self.busy),
                        );
                    }
                }
                if pages > 1 {
                    controls.push(btn(
                        "horde-page",
                        &format!("More Horde maps ({}/{pages})", page + 1),
                        8,
                        true,
                    ));
                }
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_MULTIPLAYER => UiMenu {
                id: id.into(),
                title: String::new(),
                controls: vec![
                    btn("browse", "Find servers", 0, true),
                    btn("local-lobby", "Local lobbies", 1, true),
                    btn("hosting", "Host a game", 2, true),
                    btn("quick-skirmish", "Offline bot match", 3, true),
                    btn("custom-mp", "Custom multiplayer", 4, true),
                    back_wide(),
                ],
                scroll: None,
            },
            MENU_ARENA_SELECTION => {
                let arena_prod = self
                    .native_preset_id
                    .as_deref()
                    .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
                    .map(|p| p.product_id.as_str())
                    .unwrap_or("q3-baseq3");
                let arenas = self
                    .find_product(arena_prod)
                    .map(|p| p.maps.clone())
                    .unwrap_or_else(|| vec!["maps/q3dm0.bsp".into(), "maps/q3dm1.bsp".into()]);
                let pages = arenas.len().div_ceil(7).max(1);
                let page = self.arena_page.min(pages - 1);
                let mut controls: Vec<UiControl> = arenas
                    .iter()
                    .skip(page * 7)
                    .take(7)
                    .enumerate()
                    .map(|(i, map)| {
                        let short = map
                            .strip_prefix("maps/")
                            .unwrap_or(map)
                            .strip_suffix(".bsp")
                            .unwrap_or(map);
                        UiControl::button(format!("ui:arena:map:{map}"), short, menu_row(i))
                    })
                    .collect();
                if pages > 1 {
                    controls.push(UiControl::button(
                        "ui:arena:page",
                        format!("More arenas ({}/{pages})", page + 1),
                        menu_row(8),
                    ));
                }
                controls.push(UiControl::button("ui:arena:back", "Back", menu_row(10)));
                UiMenu {
                    id: id.into(),
                    title: "Select arena".into(),
                    controls,
                    scroll: None,
                }
            }
            MENU_NATIVE_DIFFICULTY => {
                let preset = self
                    .native_preset_id
                    .as_deref()
                    .and_then(|pid| self.presets.iter().find(|p| p.id == pid));
                let mut controls = Vec::new();
                if let Some(p) = preset {
                    let prod = self.find_product(&p.product_id);
                    // Row 0: Mode (`Campaign`, `Horde`, `Deathmatch`, `TDM`, `CTF`, `Tourney`, `Co-op`, `Tag`, ...)
                    let mode_pairs = launch_mode_choices_for_product(prod);
                    let mode_choices: Vec<UiChoice> = mode_pairs
                        .iter()
                        .map(|(cid, lbl)| UiChoice::new(*cid, *lbl))
                        .collect();
                    let active_mode = if mode_pairs
                        .iter()
                        .any(|(cid, _)| *cid == self.native_launch_mode)
                    {
                        self.native_launch_mode.clone()
                    } else {
                        mode_pairs
                            .first()
                            .map(|(cid, _)| (*cid).to_string())
                            .unwrap_or_else(|| "campaign".to_string())
                    };
                    controls.push(UiControl {
                        id: "ui:startup:launch-mode".into(),
                        label: "Mode".into(),
                        rect: UiRect::new(64.0, 114.0, 512.0, 29.0),
                        enabled: !self.busy,
                        visible: true,
                        kind: UiControlKind::Choice {
                            selected: active_mode.clone(),
                            choices: mode_choices,
                        },
                    });

                    // Row 1: Map selector (auto-defaults cleanly for the chosen mode, cycles all pack maps!)
                    let maps: Vec<String> = prod
                        .map(|pr| pr.maps.clone())
                        .filter(|m| !m.is_empty())
                        .unwrap_or_else(|| {
                            prod.map(|pr| vec![pr.default_map.clone()])
                                .unwrap_or_default()
                        });
                    let selected_map = self
                        .native_arena
                        .as_ref()
                        .filter(|m| maps.is_empty() || maps.iter().any(|x| x == *m))
                        .cloned()
                        .or_else(|| prod.map(|pr| default_map_for_launch_mode(pr, &active_mode)))
                        .or_else(|| maps.first().cloned())
                        .unwrap_or_default();
                    let map_choices: Vec<UiChoice> = maps
                        .iter()
                        .map(|m| {
                            let short = m
                                .strip_prefix("maps/")
                                .unwrap_or(m)
                                .strip_suffix(".bsp")
                                .unwrap_or(m);
                            UiChoice::new(m.clone(), short.to_string())
                        })
                        .collect();
                    if !map_choices.is_empty() {
                        controls.push(UiControl {
                            id: "ui:startup:launch-map".into(),
                            label: "Map".into(),
                            rect: UiRect::new(64.0, 147.0, 512.0, 29.0),
                            enabled: !self.busy,
                            visible: true,
                            kind: UiControlKind::Choice {
                                selected: selected_map,
                                choices: map_choices,
                            },
                        });
                    }

                    // Row 2: Difficulty selector (authentic game-specific skill names)
                    let diffs = difficulties_for_product(&p.product_id);
                    let diff_choices: Vec<UiChoice> = diffs
                        .iter()
                        .map(|(did, lbl)| UiChoice::new(*did, *lbl))
                        .collect();
                    let active_diff = if diffs.iter().any(|(did, _)| *did == self.native_skill) {
                        self.native_skill.clone()
                    } else {
                        p.default_skill.clone()
                    };
                    controls.push(UiControl {
                        id: "ui:startup:launch-difficulty".into(),
                        label: "Difficulty".into(),
                        rect: UiRect::new(64.0, 180.0, 512.0, 29.0),
                        enabled: !self.busy,
                        visible: true,
                        kind: UiControlKind::Choice {
                            selected: active_diff,
                            choices: diff_choices,
                        },
                    });

                    // Rows 3 & 4 (Team Arena only): Clan choices
                    if p.product_id == "q3-missionpack" {
                        let teams: Vec<UiChoice> = ["Stroggs", "Pagans", "Crusaders", "Intruders"]
                            .iter()
                            .map(|t| UiChoice::new(*t, *t))
                            .collect();
                        controls.push(UiControl {
                            id: "ui:startup:team:player".into(),
                            label: "Your team".into(),
                            rect: UiRect::new(64.0, 213.0, 512.0, 29.0),
                            enabled: !self.busy,
                            visible: true,
                            kind: UiControlKind::Choice {
                                selected: self.team_arena_player.clone(),
                                choices: teams.clone(),
                            },
                        });
                        controls.push(UiControl {
                            id: "ui:startup:team:opponent".into(),
                            label: "Opponent".into(),
                            rect: UiRect::new(64.0, 246.0, 512.0, 29.0),
                            enabled: !self.busy,
                            visible: true,
                            kind: UiControlKind::Choice {
                                selected: self.team_arena_opponent.clone(),
                                choices: teams,
                            },
                        });
                    }

                    // Action buttons: Browse maps (if >1), Customize (Mix & Match), Play!
                    if maps.len() > 1 {
                        controls.push(btn("browse-maps", "Browse maps...", 5, true));
                    }
                    controls.push(btn(
                        "customize-preset",
                        "Customize (Mix & Match)...",
                        6,
                        true,
                    ));
                    controls.push(
                        btn("play-preset", "Play", 7, true)
                            .with_enabled(!self.busy && p.unavailable.is_none()),
                    );
                }
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_SESSION => self.build_session_menu(),
            MENU_ROSTER => {
                let map_fam = self
                    .find_product(&self.custom.map_product)
                    .map(|p| p.family)
                    .unwrap_or(GameFamily::Q1);
                let roster_fam = match map_fam {
                    GameFamily::Q1 => quake_content::monster_roster::GameFamily::Q1,
                    GameFamily::Q2 => quake_content::monster_roster::GameFamily::Q2,
                    GameFamily::Q3 => quake_content::monster_roster::GameFamily::Q3,
                };
                let slots = quake_content::monster_roster::campaign_monster_slots(roster_fam);
                let mut scrolled = Vec::new();
                for (idx, slot) in slots.iter().enumerate() {
                    let cls = slot.classname;
                    let lbl = cls
                        .strip_prefix("monster_")
                        .unwrap_or(cls)
                        .replace('_', " ");
                    let eff = self
                        .monster_overrides
                        .get(cls)
                        .map(String::as_str)
                        .unwrap_or("Default");
                    scrolled.push(UiControl::button(
                        format!("ui:startup:monster:{cls}"),
                        format!("{lbl}: {eff}"),
                        UiRect::new(64.0, 114.0 + idx as f32 * 33.0, 512.0, 29.0),
                    ));
                }
                let scroll_ids: Vec<String> = scrolled.iter().map(|c| c.id.clone()).collect();
                let content_h = scrolled.len() as f32 * 33.0;
                let mut controls = vec![UiControl::button(
                    "ui:startup:monster-source",
                    format!("Monster source: {}", self.monster_source),
                    UiRect::new(64.0, 78.0, 512.0, 26.0),
                )];
                controls.extend(scrolled);
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: Some(UiScrollRegion {
                        rect: UiRect::new(64.0, 114.0, 512.0, 297.0),
                        content_height: content_h,
                        controls: scroll_ids,
                    }),
                }
            }
            MENU_SELECT => {
                let rows = self.custom_rows();
                let row = rows.iter().find(|r| r.id == self.select_field);
                let mut scrolled = Vec::new();
                if let Some(r) = row {
                    for (idx, ch) in r.choices.iter().enumerate() {
                        let prefix = if r.value == ch.id { "> " } else { "" };
                        let suffix = if ch.unavailable.is_some() {
                            " (unavailable)"
                        } else {
                            ""
                        };
                        scrolled.push(
                            btn(
                                &format!("choice:{}", ch.id),
                                &format!("{prefix}{}{suffix}", ch.label),
                                idx,
                                true,
                            )
                            .with_enabled(ch.unavailable.is_none() && !self.busy),
                        );
                    }
                }
                let scroll_ids: Vec<String> = scrolled.iter().map(|c| c.id.clone()).collect();
                let content_h = scrolled.len() as f32 * 33.0;
                let mut controls = scrolled;
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: Some(UiScrollRegion {
                        rect: UiRect::new(64.0, 114.0, 512.0, 297.0),
                        content_height: content_h,
                        controls: scroll_ids,
                    }),
                }
            }
            MENU_HOSTING => {
                let prod_fam = self
                    .find_product(&self.custom.product)
                    .map(|p| p.family)
                    .unwrap_or(GameFamily::Q1);
                let hint = if self.custom.mode == "singleplayer" && self.host_kind != "offline" {
                    if prod_fam == GameFamily::Q3 {
                        "Uses Deathmatch. Change rules in Combat."
                    } else {
                        "Uses Co-op. Change rules in Combat."
                    }
                } else {
                    "Choose game rules and difficulty in Combat."
                };
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls: vec![
                        UiControl {
                            id: "ui:startup:host-kind".into(),
                            label: "Connections".into(),
                            rect: menu_row(0),
                            enabled: !self.busy,
                            visible: true,
                            kind: UiControlKind::Choice {
                                selected: self.host_kind.clone(),
                                choices: vec![
                                    UiChoice::new("offline", "Local only"),
                                    UiChoice::new("native-server", "Native game clients"),
                                    UiChoice::new("unified-server", "This client: mixed games"),
                                ],
                            },
                        },
                        UiControl {
                            id: "ui:startup:host-port".into(),
                            label: "Port".into(),
                            rect: menu_row(1),
                            enabled: !self.busy && self.host_kind != "offline",
                            visible: true,
                            kind: UiControlKind::TextEntry {
                                text: self.host_port.clone(),
                                max_len: 5,
                                masked: false,
                            },
                        },
                        UiControl {
                            id: "ui:startup:host-q1-protocol".into(),
                            label: "Quake protocol".into(),
                            rect: menu_row(2),
                            enabled: !self.busy,
                            visible: self.host_kind == "native-server"
                                && prod_fam == GameFamily::Q1,
                            kind: UiControlKind::Choice {
                                selected: self.host_q1_protocol.clone(),
                                choices: vec![
                                    UiChoice::new("15", "NetQuake (15)"),
                                    UiChoice::new("666", "FitzQuake (666)"),
                                    UiChoice::new("999", "RMQ (999)"),
                                ],
                            },
                        },
                        btn("host-mode", hint, 3, true).disabled(),
                        btn("host-apply", "Apply", 4, true),
                        back_wide(),
                    ],
                    scroll: None,
                }
            }
            MENU_SERVERS => self.build_servers_menu(),
            MENU_SERVER_FILTERS => UiMenu {
                id: id.into(),
                title: String::new(),
                controls: vec![
                    UiControl {
                        id: "ui:startup:server-sort".into(),
                        label: "Sort".into(),
                        rect: UiRect::new(64.0, 118.0, 512.0, 30.0),
                        enabled: true,
                        visible: true,
                        kind: UiControlKind::Choice {
                            selected: self.browser.sort_order.clone(),
                            choices: SERVER_SORT_ORDERS
                                .iter()
                                .map(|(id, lbl)| UiChoice::new(*id, *lbl))
                                .collect(),
                        },
                    },
                    UiControl {
                        id: "ui:startup:server-hide-empty".into(),
                        label: "Hide empty".into(),
                        rect: UiRect::new(64.0, 152.0, 512.0, 30.0),
                        enabled: true,
                        visible: true,
                        kind: UiControlKind::Toggle {
                            checked: self.browser.hide_empty,
                        },
                    },
                    UiControl {
                        id: "ui:startup:server-hide-full".into(),
                        label: "Hide full".into(),
                        rect: UiRect::new(64.0, 186.0, 512.0, 30.0),
                        enabled: true,
                        visible: true,
                        kind: UiControlKind::Toggle {
                            checked: self.browser.hide_full,
                        },
                    },
                    UiControl {
                        id: "ui:startup:server-master".into(),
                        label: "Master address or HTTP list".into(),
                        rect: UiRect::new(64.0, 226.0, 512.0, 30.0),
                        enabled: true,
                        visible: true,
                        kind: UiControlKind::TextEntry {
                            text: self.browser.current_master(),
                            max_len: 2048,
                            masked: false,
                        },
                    },
                    btn("server-discover", "Find Internet servers", 5, true),
                    btn("server-filters-back", "Back", 7, true),
                ],
                scroll: None,
            },
            MENU_SERVER_DETAILS => {
                let mut lines: Vec<String> = Vec::new();
                if let Some(sel) = &self.browser.selected {
                    if let Some(entry) = self
                        .browser
                        .entries_by_proto
                        .get(&self.browser.protocol)
                        .and_then(|v| v.iter().find(|e| &e.addr == sel))
                    {
                        lines.push(entry.name.clone());
                        lines.push(entry.addr.clone());
                        lines.push(format!(
                            "Map: {}  Players: {}/{}",
                            if entry.map.is_empty() {
                                "?"
                            } else {
                                &entry.map
                            },
                            entry.players,
                            entry.max_players
                        ));
                        for (k, v) in &entry.rules {
                            lines.push(format!("{k}: {v}"));
                        }
                    } else {
                        lines.push("Select a server first.".into());
                    }
                } else {
                    lines.push("Select a server first.".into());
                }
                let pages = lines.len().div_ceil(8).max(1);
                let page = self.browser.details_page.min(pages - 1);
                let mut controls: Vec<UiControl> = lines
                    .iter()
                    .skip(page * 8)
                    .take(8)
                    .enumerate()
                    .map(|(i, line)| btn(&format!("server-detail:{i}"), line, i, true).disabled())
                    .collect();
                controls.push(btn(
                    "server-detail-page",
                    &format!("Page {}/{pages}", page + 1),
                    8,
                    true,
                ));
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_OPTIONS => UiMenu {
                id: id.into(),
                title: String::new(),
                controls: vec![
                    btn("display", "Display", 0, true),
                    btn("sound", "Sound", 1, true),
                    btn("controls", "Controls", 2, true),
                    btn("accessibility", "Accessibility", 3, true),
                    btn("all-options", "All options", 4, true),
                    btn("llm", "LLM options", 5, true),
                    back_wide(),
                ],
                scroll: None,
            },
            MENU_SOUND => self.build_sound_menu(ctx),
            MENU_LIBRARY => {
                let items = [
                    ("addons", "Add-ons — Quaddicted"),
                    ("demos", "Demos"),
                    ("movies", "Movies"),
                    ("configurations", "Configurations"),
                    ("server-profiles", "Server profiles"),
                    ("player-progress", "Achievements and progress"),
                ];
                let mut controls: Vec<UiControl> = items
                    .iter()
                    .enumerate()
                    .map(|(i, (slug, lbl))| btn(&format!("library:{slug}"), lbl, i, true))
                    .collect();
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_LIB_ADDONS | MENU_LIB_DEMOS | MENU_LIB_MOVIES | MENU_LIB_CONFIGS
            | MENU_LIB_PROFILES | MENU_LIB_PROGRESS => self.build_library_page(id),
            MENU_LOAD => {
                let pages = self.saves.len().div_ceil(5).max(1);
                let page = self.save_page.min(pages - 1);
                let mut controls: Vec<UiControl> = self
                    .saves
                    .iter()
                    .skip(page * 5)
                    .take(5)
                    .enumerate()
                    .map(|(i, save)| {
                        UiControl::button(
                            format!("ui:startup:save:{}", save.id),
                            format!("{}  -  {}", save.label, save.map),
                            UiRect::new(64.0, 118.0 + i as f32 * 46.0, 512.0, 42.0),
                        )
                        .with_enabled(save.unavailable.is_none() && !self.busy)
                    })
                    .collect();
                if pages > 1 {
                    controls.push(btn("older-saves", "Older saves", 7, true));
                }
                controls.push(btn("refresh-saves", "Refresh", 8, true));
                controls.push(back_wide());
                UiMenu {
                    id: id.into(),
                    title: String::new(),
                    controls,
                    scroll: None,
                }
            }
            MENU_MODS => self.build_mods_menu(),
            MENU_LOCAL_LOBBY => self.build_local_lobby_menu(),
            MENU_SETTINGS_ROOT => self.build_settings_root_menu(ctx),
            MENU_SETTINGS_DISPLAY => self.build_display_settings_menu(ctx),
            MENU_SETTINGS_VIDEO => self.build_video_settings_menu(),
            MENU_SETTINGS_AUDIO => self.build_audio_settings_root_menu(),
            MENU_SETTINGS_AUDIO_OUTPUT => self.build_audio_output_settings_menu(ctx),
            MENU_SETTINGS_AUDIO_MUSIC => self.build_audio_music_settings_menu(),
            MENU_SETTINGS_INPUT => self.build_controls_root_menu(),
            MENU_SETTINGS_INPUT_MOUSE => self.build_controls_mouse_menu(),
            MENU_SETTINGS_INPUT_MOVEMENT => self.build_controls_movement_menu(),
            MENU_SETTINGS_INPUT_GAMEPAD => self.build_controls_gamepad_menu(),
            MENU_SETTINGS_INPUT_JOYSTICK => self.build_controls_joystick_menu(),
            MENU_SETTINGS_INPUT_MIDI => self.build_controls_midi_menu(),
            MENU_SETTINGS_INPUT_ASSIGNMENT => self.build_controls_assignment_menu(),
            MENU_SETTINGS_NETWORK => self.build_network_settings_menu(),
            MENU_SETTINGS_ACCESSIBILITY => self.build_accessibility_menu(),
            MENU_SETTINGS_LANGUAGE => self.build_language_menu(),
            MENU_SETTINGS_GYRO => self.build_gyro_menu(),
            MENU_SETTINGS_LLM => self.build_llm_menu(),
            MENU_SETTINGS_LLM_MODELS => self.build_llm_models_menu(),
            MENU_SETTINGS_RESET => UiMenu {
                id: id.into(),
                title: "Reset player preferences...".into(),
                controls: vec![
                    UiControl::button("ui:settings:keep", "Keep current settings", menu_row(3)),
                    UiControl::button("ui:settings:reset-apply", "Restore defaults", menu_row(5)),
                ],
                scroll: None,
            },
            MENU_BINDINGS => self.build_bindings_menu(),
            MENU_BINDINGS_CONFLICT => self.build_bindings_conflict_menu(),
            MENU_BINDINGS_RESET => UiMenu {
                id: id.into(),
                title: "Restore this player's default bindings?".into(),
                controls: vec![
                    UiControl::button("ui:bindings:keep", "Keep bindings", menu_row(3)),
                    UiControl::button("ui:bindings:restore", "Restore defaults", menu_row(4)),
                ],
                scroll: None,
            },
            MENU_PAUSE => {
                let mut controls = vec![
                    UiControl::button("ui:application:resume", "Resume game", menu_row(1)),
                    UiControl::button("ui:application:save", "Save game", menu_row(2)),
                    UiControl::button("ui:application:load", "Load game", menu_row(3)),
                    UiControl::button("ui:application:settings", "Options", menu_row(4)),
                    UiControl::button("ui:application:console", "Console", menu_row(5)),
                ];
                if ctx.active_family == GameFamily::Q3 {
                    controls.push(UiControl::button(
                        "ui:application:progress",
                        "Arena progress",
                        menu_row(6),
                    ));
                    controls.push(UiControl::button(
                        "ui:application:match",
                        "Match controls",
                        menu_row(7),
                    ));
                }
                controls.push(UiControl::button(
                    "ui:application:quit",
                    "End game",
                    menu_row(8),
                ));
                let title = if ctx.is_hosting && !ctx.active_product.is_empty() {
                    format!("Paused (Hosting {})", ctx.active_product)
                } else if !ctx.active_product.is_empty() {
                    format!("Paused ({})", ctx.active_product)
                } else {
                    "Paused".into()
                };
                UiMenu {
                    id: id.into(),
                    title,
                    controls,
                    scroll: None,
                }
            }
            MENU_DEATH => UiMenu {
                id: id.into(),
                title: "You died".into(),
                controls: vec![
                    UiControl::button("ui:death:load", "Load saved game", menu_row(2)),
                    UiControl::button("ui:death:restart", "Restart level", menu_row(3)),
                    UiControl::button("ui:death:quit", "End game", menu_row(6)),
                ],
                scroll: None,
            },
            MENU_MATCH => UiMenu {
                id: id.into(),
                title: "Match controls".into(),
                controls: vec![
                    UiControl::button("ui:match:restart", "Restart match", menu_row(1)),
                    UiControl::button("ui:match:next", "Next map", menu_row(2)),
                    UiControl::button("ui:match:back", "Back", menu_row(11)),
                ],
                scroll: None,
            },
            MENU_ARENA_PROGRESS => UiMenu {
                id: id.into(),
                title: "Arena progress".into(),
                controls: vec![
                    UiControl::button(
                        "ui:progress:current",
                        format!("Current map: {}", ctx.active_map),
                        menu_row(1),
                    )
                    .disabled(),
                    UiControl::button("ui:progress:back", "Back", menu_row(11)),
                ],
                scroll: None,
            },
            MENU_SAVES_SAVE => self.build_ingame_saves_menu(true),
            MENU_SAVES_LOAD => self.build_ingame_saves_menu(false),
            MENU_SAVES_NAME => UiMenu {
                id: id.into(),
                title: "New saved game".into(),
                controls: vec![
                    UiControl {
                        id: "ui:saves:name".into(),
                        label: "Name".into(),
                        rect: menu_row(1),
                        enabled: !self.busy,
                        visible: true,
                        kind: UiControlKind::TextEntry {
                            text: self.save_draft_name.clone(),
                            max_len: 48,
                            masked: false,
                        },
                    },
                    UiControl::button("ui:saves:write", "Save game", menu_row(3)),
                    UiControl::button("ui:saves:back", "Cancel", menu_row(11)),
                ],
                scroll: None,
            },
            MENU_SAVES_OVERWRITE => UiMenu {
                id: id.into(),
                title: "Overwrite saved game?".into(),
                controls: vec![
                    UiControl::button("ui:saves:selected", &self.save_draft_name, menu_row(1))
                        .disabled(),
                    UiControl::button(
                        "ui:saves:overwrite",
                        "Overwrite this saved game",
                        menu_row(3),
                    ),
                    UiControl::button("ui:saves:back", "Cancel", menu_row(11)),
                ],
                scroll: None,
            },
            _ => UiMenu {
                id: id.into(),
                title: "Menu".into(),
                controls: vec![back_wide()],
                scroll: None,
            },
        }
    }

    fn build_session_menu(&self) -> UiMenu {
        let rows = self.custom_rows();
        let by_id: HashMap<&str, &SelectionRow> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
        let dd = self.dropdown.as_ref();
        let appearance_dd = dd.is_some_and(|d| is_turntable_preview_stage(&d.stage));
        let panel_x: f32 = match dd {
            None => -1.0,
            Some(_) if appearance_dd => 64.0,
            Some(d)
                if matches!(
                    d.field.as_str(),
                    "product"
                        | "mapProduct"
                        | "map"
                        | "enemies"
                        | "character"
                        | "model"
                        | "skin"
                        | "topColor"
                        | "bottomColor"
                        | "movement"
                        | "weapons"
                ) =>
            {
                328.0
            }
            Some(_) => 64.0,
        };

        let mut controls: Vec<UiControl> = Vec::new();

        // 1. Open dropdown items & edition toggle
        if let Some(d) = dd {
            if let Some(row) = by_id.get(d.stage.as_str()) {
                let entries = dropdown_entries(row, d.edition.as_deref(), &d.collapsed);
                let staged = d.stage != d.field;
                let visible_count = if d.edition.is_none() { 8 } else { 7 } - usize::from(staged);
                let items_top = if d.edition.is_none() { 138.0 } else { 164.0 };
                let scroll = d.scroll.min(entries.len().saturating_sub(visible_count));

                if staged {
                    controls.push(UiControl::button(
                        "ui:startup:stage-back",
                        "",
                        UiRect::new(panel_x, items_top, 248.0, 26.0),
                    ));
                }
                for (index, entry) in entries.iter().skip(scroll).take(visible_count).enumerate() {
                    let rect = UiRect::new(
                        panel_x,
                        items_top + (index + usize::from(staged)) as f32 * 27.0,
                        248.0,
                        26.0,
                    );
                    match entry {
                        DropdownEntry::Header { group, .. } => {
                            controls.push(UiControl::button(
                                format!("ui:startup:group:{group}"),
                                "",
                                rect,
                            ));
                        }
                        DropdownEntry::Choice(choice) => {
                            let effective = effective_dropdown_choice(row, choice);
                            controls.push(
                                UiControl::button(
                                    format!("ui:startup:choice:{}", effective.id),
                                    "",
                                    rect,
                                )
                                .with_enabled(effective.unavailable.is_none() && !self.busy),
                            );
                        }
                    }
                }
                if d.edition.is_some() {
                    controls.push(UiControl::button(
                        "ui:startup:edition-classic",
                        "",
                        UiRect::new(panel_x, 136.0, 120.0, 22.0),
                    ));
                    controls.push(UiControl::button(
                        "ui:startup:edition-rerelease",
                        "",
                        UiRect::new(panel_x + 128.0, 136.0, 120.0, 22.0),
                    ));
                }
            }
            if appearance_dd {
                controls.push(UiControl::button(
                    "ui:startup:preview-done",
                    "",
                    UiRect::new(328.0, 358.0, 248.0, 20.0),
                ));
            }
        }

        // 2. Two-column fields (hidden behind open dropdown / character viewer)
        type BuilderSection<'a> = (&'a str, f32, &'a [(&'a str, &'a str, bool)]);
        let sections: &[BuilderSection<'_>] = &[
            (
                "WORLD",
                64.0,
                &[
                    ("product", "Game", true),
                    ("mapProduct", "Map set", true),
                    ("map", "Starting map", true),
                    ("enemies", "Monsters", true),
                ],
            ),
            (
                "PLAYER",
                64.0,
                &[
                    ("character", "Character", true),
                    ("movement", "Movement", true),
                    ("weapons", "Weapons", true),
                ],
            ),
            (
                "MATCH",
                328.0,
                &[
                    ("seats", "Players", false),
                    ("mode", "Mode", false),
                    ("rules", "Rules", true),
                    ("skill", "Difficulty", false),
                ],
            ),
            (
                "KIT",
                328.0,
                &[
                    ("grapple", "Hook", false),
                    ("grappleStyle", "Hook style", true),
                    ("grenades", "Grenades", false),
                    ("balancePreset", "Balance", false),
                ],
            ),
        ];
        let mut cursor_y: HashMap<i32, f32> = HashMap::new();
        for &(_, sec_x, specs) in sections {
            if appearance_dd || (sec_x - panel_x).abs() < 1.0 {
                continue;
            }
            let present: Vec<&(&str, &str, bool)> = specs
                .iter()
                .filter(|(fid, _, _)| by_id.contains_key(fid))
                .collect();
            if present.is_empty() {
                continue;
            }
            let start_y = *cursor_y.get(&(sec_x as i32)).unwrap_or(&110.0);
            for (idx, &&(fid, _, is_picker)) in present.iter().enumerate() {
                let row = by_id[fid];
                let rect = UiRect::new(sec_x, start_y + 15.0 + idx as f32 * 23.0, 248.0, 22.0);
                let enabled = !self.busy;
                if is_picker {
                    controls.push(
                        UiControl::button(format!("ui:startup:{fid}"), "", rect)
                            .with_enabled(enabled),
                    );
                } else {
                    let avail: Vec<UiChoice> = row
                        .choices
                        .iter()
                        .filter(|c| c.unavailable.is_none())
                        .map(|c| UiChoice::new(&c.id, ""))
                        .collect();
                    controls.push(UiControl {
                        id: format!("ui:startup:{fid}"),
                        label: String::new(),
                        rect,
                        enabled,
                        visible: true,
                        kind: UiControlKind::Choice {
                            selected: row.value.clone(),
                            choices: avail,
                        },
                    });
                }
            }
            cursor_y.insert(
                sec_x as i32,
                start_y + 15.0 + present.len() as f32 * 23.0 + 8.0,
            );
        }

        // 3. Footer rows (exact TS widths: hosting flex + Mods 72 + Find servers 118 + Local lobby 102)
        // Always keep footer buttons (`Play`, `Back`, etc.) enabled even while a dropdown is open!
        let footer_enabled = !self.busy;
        let fixed_w = 72.0 + 118.0 + 102.0;
        let gaps = 3.0 * 8.0;
        let hosting_w = 512.0 - fixed_w - gaps;
        let footer_row1 = [
            ("ui:startup:hosting", hosting_w),
            ("ui:startup:mods", 72.0),
            ("ui:startup:browse", 118.0),
            ("ui:startup:local-lobby", 102.0),
        ];
        let mut fx = 64.0f32;
        for (cid, w) in footer_row1 {
            controls.push(
                UiControl::button(cid, "", UiRect::new(fx, 388.0, w, 24.0))
                    .with_enabled(footer_enabled),
            );
            fx += w + 8.0;
        }
        controls.push(
            UiControl::button("ui:startup:back", "", UiRect::new(64.0, 416.0, 248.0, 26.0))
                .with_enabled(footer_enabled),
        );
        controls.push(
            UiControl::button(
                "ui:startup:play",
                "",
                UiRect::new(328.0, 416.0, 248.0, 26.0),
            )
            .with_enabled(footer_enabled),
        );

        UiMenu {
            id: MENU_SESSION.into(),
            title: String::new(),
            controls,
            scroll: None,
        }
    }

    fn build_servers_menu(&self) -> UiMenu {
        let entries = self.browser.filtered_rows();
        let pages = entries.len().div_ceil(3).max(1);
        let page = self.browser.page.min(pages - 1);
        let mut controls = vec![
            UiControl {
                id: "ui:startup:server-protocol".into(),
                label: "Game".into(),
                rect: UiRect::new(64.0, 108.0, 512.0, 30.0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.browser.protocol.clone(),
                    choices: vec![
                        UiChoice::new("q1", "Quake"),
                        UiChoice::new("qw", "QuakeWorld"),
                        UiChoice::new("q2", "Quake II"),
                        UiChoice::new("q3", "Quake III Arena"),
                    ],
                },
            },
            UiControl {
                id: "ui:startup:server-address".into(),
                label: "Address".into(),
                rect: UiRect::new(64.0, 144.0, 512.0, 30.0),
                enabled: !self.busy,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.browser.current_address(),
                    max_len: 255,
                    masked: false,
                },
            },
            UiControl::button(
                "ui:startup:server-query",
                "Query",
                UiRect::new(64.0, 180.0, 160.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-lan",
                "Find LAN",
                UiRect::new(240.0, 180.0, 160.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-favorite",
                "Favorite",
                UiRect::new(416.0, 180.0, 160.0, 30.0),
            ),
            UiControl {
                id: "ui:startup:server-filter".into(),
                label: "Filter".into(),
                rect: UiRect::new(64.0, 216.0, 320.0, 30.0),
                enabled: !self.busy,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.browser.filter.clone(),
                    max_len: 255,
                    masked: false,
                },
            },
            UiControl::button(
                "ui:startup:server-sort-filter",
                if self.browser.hide_empty || self.browser.hide_full {
                    "Filters on"
                } else {
                    "Sort/filter"
                },
                UiRect::new(400.0, 216.0, 176.0, 30.0),
            ),
        ];
        for (idx, entry) in entries.iter().skip(page * 3).take(3).enumerate() {
            let star = if entry.favorite { "* " } else { "" };
            let ping = entry.ping_ms.map(|p| format!("{p}ms")).unwrap_or_default();
            let players = if entry.max_players > 0 {
                format!("{}/{}", entry.players, entry.max_players)
            } else {
                "?".to_string()
            };
            controls.push(UiControl::button(
                format!("ui:startup:server:{}", entry.addr),
                format!("{star}{}  {players}  {ping}", entry.name),
                UiRect::new(64.0, 252.0 + idx as f32 * 34.0, 512.0, 30.0),
            ));
        }
        controls.extend([
            UiControl::button(
                "ui:startup:server-page",
                format!("Page {}/{pages}", page + 1),
                UiRect::new(64.0, 358.0, 240.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-favorites",
                if self.browser.favorites_only {
                    "Favorites only"
                } else {
                    "All servers"
                },
                UiRect::new(320.0, 358.0, 256.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-connect",
                "Connect",
                UiRect::new(64.0, 396.0, 160.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-details",
                "Details",
                UiRect::new(240.0, 396.0, 160.0, 30.0),
            ),
            UiControl::button(
                "ui:startup:server-back",
                "Back",
                UiRect::new(416.0, 396.0, 160.0, 30.0),
            ),
        ]);
        UiMenu {
            id: MENU_SERVERS.into(),
            title: String::new(),
            controls,
            scroll: None,
        }
    }

    fn build_sound_menu(&self, ctx: &MenuHostContext) -> UiMenu {
        let rect = |i: usize| UiRect::new(64.0, 114.0 + i as f32 * 36.0, 496.0, 32.0);
        let env_label = match self.settings.audio_environment.as_str() {
            "disabled" => "Off",
            "q2-rerelease-baseq2" => "Quake II Rerelease Reverb",
            _ => "Match audio content",
        };
        let doppler_label = if self.settings.audio_doppler == "disabled" {
            "Off"
        } else {
            "Match game"
        };
        let mut dev_choices = vec![UiChoice::new("default", "System default")];
        for dev in &ctx.audio_devices {
            dev_choices.push(UiChoice::new(format!("device:{dev}"), dev));
        }
        let controls = vec![
            UiControl::button(
                "ui:startup:environment",
                format!("Environment: {env_label}"),
                rect(0),
            ),
            UiControl::button(
                "ui:startup:doppler",
                format!("Doppler: {doppler_label}"),
                rect(1),
            ),
            UiControl {
                id: "ui:audio:device".into(),
                label: "Output device".into(),
                rect: rect(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_device.clone(),
                    choices: dev_choices,
                },
            },
            UiControl {
                id: "ui:audio:rate".into(),
                label: "Output sample rate".into(),
                rect: rect(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_sample_rate.to_string(),
                    choices: vec![
                        UiChoice::new("11025", "11025 Hz"),
                        UiChoice::new("22050", "22050 Hz"),
                        UiChoice::new("44100", "44100 Hz"),
                        UiChoice::new("48000", "48000 Hz"),
                    ],
                },
            },
            UiControl {
                id: "ui:audio:bits".into(),
                label: "Output sample bits".into(),
                rect: rect(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_sample_bits.to_string(),
                    choices: vec![UiChoice::new("8", "8-bit"), UiChoice::new("16", "16-bit")],
                },
            },
            UiControl {
                id: "ui:audio:channels".into(),
                label: "Output channels".into(),
                rect: rect(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_channels.to_string(),
                    choices: vec![UiChoice::new("1", "Mono"), UiChoice::new("2", "Stereo")],
                },
            },
            UiControl {
                id: "ui:audio:effects".into(),
                label: "Effects volume".into(),
                rect: rect(6),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.effects_volume,
                    min: 0.0,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.effects_volume * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:audio:music".into(),
                label: "Music volume".into(),
                rect: rect(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.music_volume,
                    min: 0.0,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.music_volume * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:audio:geometry".into(),
                label: "Geometry sound obstruction".into(),
                rect: rect(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.geometry_acoustics,
                },
            },
            UiControl {
                id: "ui:audio:spatial-hrtf".into(),
                label: "Binaural HRTF (opt-in 3D audio)".into(),
                rect: rect(9),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.spatial_hrtf,
                },
            },
            UiControl {
                id: "ui:audio:efx-reverb".into(),
                label: "EFX room reverb (opt-in)".into(),
                rect: rect(10),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.efx_reverb,
                },
            },
            UiControl {
                id: "ui:audio:playback-mode".into(),
                label: "Gameplay music".into(),
                rect: rect(11),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.music_playback_mode.clone(),
                    choices: vec![
                        UiChoice::new("map", "Match map"),
                        UiChoice::new("shuffle", "Shuffle soundtrack"),
                        UiChoice::new("loop", "Loop current track"),
                        UiChoice::new("off", "Off"),
                    ],
                },
            },
            UiControl {
                id: "ui:audio:soundtrack".into(),
                label: "Soundtrack source".into(),
                rect: rect(12),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.music_soundtrack_source.clone(),
                    choices: self.soundtrack_source_choices(),
                },
            },
            UiControl {
                id: "ui:audio:menu-music".into(),
                label: "Menu music".into(),
                rect: rect(13),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.menu_music_track.clone(),
                    choices: self.menu_music_choices(),
                },
            },
        ];
        let scroll_ids: Vec<String> = controls.iter().map(|c| c.id.clone()).collect();
        let content_h = controls.len() as f32 * 36.0;
        let mut all = controls;
        all.push(UiControl::button(
            "ui:startup:back",
            "Back",
            UiRect::new(64.0, 114.0 + 9.0 * 33.0, 512.0, 29.0),
        ));
        UiMenu {
            id: MENU_SOUND.into(),
            title: String::new(),
            controls: all,
            scroll: Some(UiScrollRegion {
                rect: UiRect::new(64.0, 114.0, 512.0, 288.0),
                content_height: content_h,
                controls: scroll_ids,
            }),
        }
    }

    fn build_settings_root_menu(&self, _ctx: &MenuHostContext) -> UiMenu {
        let cats = [
            ("display", "Display"),
            ("video", "Graphics"),
            ("audio", "Audio"),
            ("input", "Controls"),
            ("network", "Network"),
            ("accessibility", "Accessibility"),
            ("language", "Language"),
        ];
        let mut controls: Vec<UiControl> = cats
            .iter()
            .enumerate()
            .map(|(i, (slug, lbl))| {
                UiControl::button(format!("ui:settings:category:{slug}"), *lbl, menu_row(i))
            })
            .collect();
        controls.push(UiControl::button(
            "ui:settings:llm",
            "LLM options",
            menu_row(cats.len()),
        ));
        controls.push(UiControl::button(
            "ui:settings:reset",
            "Reset player preferences...",
            menu_row(cats.len() + 1),
        ));
        controls.push(UiControl::button("ui:settings:back", "Back", menu_row(11)));
        UiMenu {
            id: MENU_SETTINGS_ROOT.into(),
            title: "Options".into(),
            controls,
            scroll: None,
        }
    }

    fn scrollable_settings_page(id: &str, title: &str, controls: Vec<UiControl>) -> UiMenu {
        let scroll_ids: Vec<String> = controls.iter().map(|c| c.id.clone()).collect();
        let content_h = controls.len() as f32 * 28.0;
        let mut all = controls;
        all.push(UiControl::button("ui:settings:back", "Back", menu_row(11)));
        UiMenu {
            id: id.into(),
            title: title.into(),
            controls: all,
            scroll: Some(UiScrollRegion {
                rect: UiRect::new(64.0, 92.0, 512.0, 308.0),
                content_height: content_h,
                controls: scroll_ids,
            }),
        }
    }

    fn build_display_settings_menu(&self, ctx: &MenuHostContext) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let mut res_choices = Vec::new();
        let cur_res = format!("{}x{}", ctx.window_width, ctx.window_height);
        let mut seen = HashSet::new();
        for &(w, h) in &ctx.display_modes {
            let key = format!("{w}x{h}");
            if seen.insert(key.clone()) {
                res_choices.push(UiChoice::new(key, format!("{w} x {h}")));
            }
        }
        for &(w, h) in &[
            (960, 600),
            (1280, 720),
            (1600, 900),
            (1920, 1080),
            (2560, 1440),
        ] {
            let key = format!("{w}x{h}");
            if seen.insert(key.clone()) {
                res_choices.push(UiChoice::new(key, format!("{w} x {h}")));
            }
        }
        if !seen.contains(&cur_res) {
            res_choices.insert(
                0,
                UiChoice::new(
                    cur_res.clone(),
                    format!("{} x {}", ctx.window_width, ctx.window_height),
                ),
            );
        }

        let controls = vec![
            UiControl {
                id: "ui:display:gamma".into(),
                label: "Brightness".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.gamma,
                    min: 0.5,
                    max: 3.0,
                    step: 0.05,
                    value_label: Some(format_slider_number(self.settings.gamma)),
                },
            },
            UiControl::button("ui:display:gamma-reset", "Reset brightness", row(1))
                .with_enabled((self.settings.gamma - 1.0).abs() > 1e-6),
            UiControl {
                id: "ui:display:fullscreen".into(),
                label: "Borderless fullscreen".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: ctx.fullscreen,
                },
            },
            UiControl {
                id: "ui:display:resolution".into(),
                label: "Window resolution".into(),
                rect: row(3),
                enabled: !ctx.fullscreen,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: cur_res,
                    choices: res_choices,
                },
            },
            UiControl {
                id: "ui:display:custom-width".into(),
                label: "Custom width (320-8192)".into(),
                rect: row(4),
                enabled: !ctx.fullscreen,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.settings.custom_width.clone(),
                    max_len: 4,
                    masked: false,
                },
            },
            UiControl {
                id: "ui:display:custom-height".into(),
                label: "Custom height (200-8192)".into(),
                rect: row(5),
                enabled: !ctx.fullscreen,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.settings.custom_height.clone(),
                    max_len: 4,
                    masked: false,
                },
            },
            UiControl::button(
                "ui:display:apply-custom-size",
                "Apply custom window size",
                row(6),
            )
            .with_enabled(!ctx.fullscreen),
            UiControl {
                id: "ui:display:vsync".into(),
                label: "Vertical sync".into(),
                rect: row(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.vsync,
                },
            },
            UiControl {
                id: "ui:display:render-worker".into(),
                label: "Render worker".into(),
                rect: row(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.render_worker,
                },
            },
            UiControl {
                id: "ui:display:renderer".into(),
                label: "Renderer".into(),
                rect: row(9),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.renderer_draft.clone(),
                    choices: vec![UiChoice::new("gl", "OpenGL"), UiChoice::new("cpu", "CPU")],
                },
            },
            UiControl::button("ui:display:apply-renderer", "Apply renderer", row(10))
                .with_enabled(self.settings.renderer_draft != ctx.renderer_backend),
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_DISPLAY, "Display", controls)
    }

    fn build_video_settings_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let aniso_selected = match self.settings.anisotropy.round() as i32 {
            16.. => "16",
            8..=15 => "8",
            4..=7 => "4",
            _ => "1",
        };
        let controls = vec![
            UiControl {
                id: "ui:video:visual-preset".into(),
                label: "Visual preset".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.visual_preset.clone(),
                    choices: vec![
                        UiChoice::new("classic", "Classic Accurate"),
                        UiChoice::new("modern", "Modern Enhanced"),
                    ],
                },
            },
            UiControl {
                id: "ui:video:anisotropy".into(),
                label: "Anisotropy".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: aniso_selected.to_string(),
                    choices: vec![
                        UiChoice::new("1", "1x (Classic)"),
                        UiChoice::new("4", "4x"),
                        UiChoice::new("8", "8x"),
                        UiChoice::new("16", "16x"),
                    ],
                },
            },
            UiControl {
                id: "ui:video:msaa".into(),
                label: "MSAA anti-aliasing".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.msaa,
                },
            },
            UiControl {
                id: "ui:video:bloom".into(),
                label: "Bloom".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.bloom,
                },
            },
            UiControl {
                id: "ui:video:smooth-anim".into(),
                label: "Smooth animations".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.smooth_anim,
                },
            },
            UiControl {
                id: "ui:video:dynamic-shadows".into(),
                label: "Dynamic shadows".into(),
                rect: row(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.dynamic_shadows,
                },
            },
            UiControl {
                id: "ui:video:hud-style".into(),
                label: "HUD style".into(),
                rect: row(6),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.hud_style.clone(),
                    choices: vec![
                        UiChoice::new("native", "Native (Q1/Q2/Q3)"),
                        UiChoice::new("compact", "Compact"),
                        UiChoice::new("minimal", "Minimal"),
                    ],
                },
            },
            UiControl {
                id: "ui:video:profiler".into(),
                label: "Profiler HUD (F3)".into(),
                rect: row(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.profiler_overlay,
                },
            },
            UiControl {
                id: "ui:video:fov".into(),
                label: "Field of view".into(),
                rect: row(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.fov,
                    min: 60.0,
                    max: 130.0,
                    step: 5.0,
                    value_label: Some(format!("{:.0}", self.settings.fov)),
                },
            },
            UiControl {
                id: "ui:video:draw-gun".into(),
                label: "Show weapon model".into(),
                rect: row(9),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.draw_gun,
                },
            },
            UiControl {
                id: "ui:video:replacement-images".into(),
                label: "Replacement images".into(),
                rect: row(10),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.replacement_images.clone(),
                    choices: vec![
                        UiChoice::new("0", "Off"),
                        UiChoice::new("1", "Auto"),
                        UiChoice::new("2", "Always"),
                    ],
                },
            },
            UiControl {
                id: "ui:video:replace-skins".into(),
                label: "Replace model skins".into(),
                rect: row(11),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.replace_model_skins,
                },
            },
            UiControl {
                id: "ui:video:replace-sprites".into(),
                label: "Replace sprites".into(),
                rect: row(12),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.replace_sprites,
                },
            },
            UiControl {
                id: "ui:video:replace-walls".into(),
                label: "Replace wall textures".into(),
                rect: row(13),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.replace_wall_textures,
                },
            },
            UiControl {
                id: "ui:video:replace-pics".into(),
                label: "Replace pictures".into(),
                rect: row(14),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.replace_pictures,
                },
            },
            UiControl {
                id: "ui:video:replace-sky".into(),
                label: "Replace sky".into(),
                rect: row(15),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.replace_sky,
                },
            },
            UiControl {
                id: "ui:video:q1-enhanced".into(),
                label: "Enhanced Quake models".into(),
                rect: row(16),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.q1_enhanced_models,
                },
            },
            UiControl {
                id: "ui:video:q2-md5-load".into(),
                label: "Load Quake II MD5 models".into(),
                rect: row(17),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.q2_md5_load,
                },
            },
            UiControl {
                id: "ui:video:q2-md5-use".into(),
                label: "Use Quake II MD5 models".into(),
                rect: row(18),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.q2_md5_use,
                },
            },
            UiControl {
                id: "ui:video:simple-items".into(),
                label: "Simple items".into(),
                rect: row(19),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.simple_items,
                },
            },
            UiControl {
                id: "ui:video:wall-marks".into(),
                label: "Wall marks".into(),
                rect: row(20),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.wall_marks,
                },
            },
            UiControl {
                id: "ui:video:target-names".into(),
                label: "Show target names".into(),
                rect: row(21),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.target_names,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_VIDEO, "Graphics", controls)
    }

    fn build_audio_settings_root_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl::button("ui:settings:group:audio:output", "Output", row(0)),
            UiControl::button("ui:settings:group:audio:music", "Music", row(1)),
            UiControl {
                id: "ui:audio:effects".into(),
                label: "Effects volume".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.effects_volume,
                    min: 0.0,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.effects_volume * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:audio:music".into(),
                label: "Music volume".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.music_volume,
                    min: 0.0,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.music_volume * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:audio:geometry".into(),
                label: "Geometry sound obstruction".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.geometry_acoustics,
                },
            },
            UiControl {
                id: "ui:audio:spatial-hrtf".into(),
                label: "Binaural HRTF (opt-in 3D audio)".into(),
                rect: row(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.spatial_hrtf,
                },
            },
            UiControl {
                id: "ui:audio:efx-reverb".into(),
                label: "EFX room reverb (opt-in)".into(),
                rect: row(6),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.efx_reverb,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_AUDIO, "Audio", controls)
    }

    fn build_audio_output_settings_menu(&self, ctx: &MenuHostContext) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let mut dev_choices = vec![UiChoice::new("default", "System default")];
        for dev in &ctx.audio_devices {
            dev_choices.push(UiChoice::new(format!("device:{dev}"), dev));
        }
        let controls = vec![
            UiControl {
                id: "ui:audio:device".into(),
                label: "Output device".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_device.clone(),
                    choices: dev_choices,
                },
            },
            UiControl {
                id: "ui:audio:rate".into(),
                label: "Output sample rate".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_sample_rate.to_string(),
                    choices: vec![
                        UiChoice::new("11025", "11025 Hz"),
                        UiChoice::new("22050", "22050 Hz"),
                        UiChoice::new("44100", "44100 Hz"),
                        UiChoice::new("48000", "48000 Hz"),
                    ],
                },
            },
            UiControl {
                id: "ui:audio:bits".into(),
                label: "Output sample bits".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_sample_bits.to_string(),
                    choices: vec![UiChoice::new("8", "8-bit"), UiChoice::new("16", "16-bit")],
                },
            },
            UiControl {
                id: "ui:audio:channels".into(),
                label: "Output channels".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.audio_channels.to_string(),
                    choices: vec![UiChoice::new("1", "Mono"), UiChoice::new("2", "Stereo")],
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_AUDIO_OUTPUT, "Output", controls)
    }

    fn soundtrack_source_choices(&self) -> Vec<UiChoice> {
        let mut choices = vec![
            UiChoice::new("auto", "Match game / missionpack"),
            UiChoice::new("strict", "Current pack only"),
        ];
        for bank in &self.music_view.soundtrack_banks {
            choices.push(UiChoice::new(
                bank.id.clone(),
                format!("{} ({})", bank.label, bank.track_count),
            ));
        }
        if !choices
            .iter()
            .any(|c| c.id == self.settings.music_soundtrack_source)
        {
            choices.push(UiChoice::new(
                self.settings.music_soundtrack_source.clone(),
                crate::audio_host::soundtrack_display_name(&self.settings.music_soundtrack_source),
            ));
        }
        choices
    }

    fn gameplay_track_choices(&self) -> Vec<UiChoice> {
        let mut choices = vec![UiChoice::new("auto", "Automatic (map / shuffle)")];
        for t in &self.music_view.available_tracks {
            choices.push(UiChoice::new(t.id.clone(), t.label.clone()));
        }
        if !choices
            .iter()
            .any(|c| c.id == self.settings.music_selected_track)
        {
            choices.push(UiChoice::new(
                self.settings.music_selected_track.clone(),
                self.settings.music_selected_track.clone(),
            ));
        }
        choices
    }

    fn menu_music_choices(&self) -> Vec<UiChoice> {
        let mut choices = vec![
            UiChoice::new("auto", "Match game / missionpack"),
            UiChoice::new("anthology", "Quake Anthology theme"),
            UiChoice::new("0", "Off"),
        ];
        for t in &self.music_view.available_tracks {
            choices.push(UiChoice::new(t.id.clone(), t.label.clone()));
        }
        if !choices
            .iter()
            .any(|c| c.id == self.settings.menu_music_track)
        {
            choices.push(UiChoice::new(
                self.settings.menu_music_track.clone(),
                self.settings.menu_music_track.clone(),
            ));
        }
        choices
    }

    fn build_audio_music_settings_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let now_playing = if self.music_view.now_playing.is_empty() {
            "Stopped".to_string()
        } else {
            self.music_view.now_playing.clone()
        };
        let pause_label = if self.music_view.music_paused {
            "Resume music"
        } else {
            "Pause music"
        };
        let controls = vec![
            UiControl::button(
                "ui:audio:now-playing",
                format!("Now playing: {now_playing}"),
                row(0),
            )
            .disabled(),
            UiControl {
                id: "ui:audio:music".into(),
                label: "Music volume".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.music_volume,
                    min: 0.0,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.music_volume * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:audio:playback-mode".into(),
                label: "Gameplay music".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.music_playback_mode.clone(),
                    choices: vec![
                        UiChoice::new("map", "Match map (Default)"),
                        UiChoice::new("shuffle", "Shuffle soundtrack"),
                        UiChoice::new("loop", "Loop current track"),
                        UiChoice::new("off", "Off"),
                    ],
                },
            },
            UiControl {
                id: "ui:audio:soundtrack".into(),
                label: "Soundtrack source".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.music_soundtrack_source.clone(),
                    choices: self.soundtrack_source_choices(),
                },
            },
            UiControl {
                id: "ui:audio:track".into(),
                label: "Track".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.music_selected_track.clone(),
                    choices: self.gameplay_track_choices(),
                },
            },
            UiControl::button("ui:audio:music-pause", pause_label, row(5)),
            UiControl::button("ui:audio:music-next", "Next track", row(6)),
            UiControl {
                id: "ui:audio:menu-music".into(),
                label: "Menu music".into(),
                rect: row(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.menu_music_track.clone(),
                    choices: self.menu_music_choices(),
                },
            },
            UiControl {
                id: "ui:audio:pause-on-menu".into(),
                label: "Pause music when game is paused".into(),
                rect: row(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.pause_music_on_menu,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_AUDIO_MUSIC, "Music", controls)
    }

    fn build_controls_root_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl::button("ui:settings:group:input:mouse", "Mouse", row(0)),
            UiControl::button("ui:settings:group:input:movement", "Movement", row(1)),
            UiControl::button("ui:settings:group:input:gamepad", "Gamepad", row(2)),
            UiControl::button("ui:settings:group:input:joystick", "Joystick", row(3)),
            UiControl::button("ui:settings:group:input:midi", "MIDI", row(4)),
            UiControl::button(
                "ui:settings:group:input:player-assignment",
                "Player assignment",
                row(5),
            ),
            UiControl::button("ui:startup:bindings", "Bindings (Player 1)", row(6)),
            UiControl::button("ui:startup:gyro", "Gyro controls", row(7)),
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT, "Controls", controls)
    }

    fn build_controls_mouse_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl {
                id: "ui:input:sensitivity".into(),
                label: "Mouse sensitivity".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.sensitivity,
                    min: 0.1,
                    max: 20.0,
                    step: 0.1,
                    value_label: Some(format_slider_number(self.settings.sensitivity)),
                },
            },
            UiControl {
                id: "ui:input:yaw".into(),
                label: "Mouse horizontal speed".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.yaw_percent,
                    min: 0.0,
                    max: 200.0,
                    step: 5.0,
                    value_label: Some(format!("{}%", self.settings.yaw_percent.round() as i32)),
                },
            },
            UiControl {
                id: "ui:input:pitch".into(),
                label: "Mouse vertical speed".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.pitch_percent,
                    min: 0.0,
                    max: 200.0,
                    step: 5.0,
                    value_label: Some(format!("{}%", self.settings.pitch_percent.round() as i32)),
                },
            },
            UiControl {
                id: "ui:input:invert-mouse".into(),
                label: "Invert mouse look".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.invert_mouse,
                },
            },
            UiControl {
                id: "ui:input:mouse-accel".into(),
                label: "Mouse acceleration".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.mouse_acceleration,
                    min: 0.0,
                    max: 2.0,
                    step: 0.1,
                    value_label: Some(format_slider_number(self.settings.mouse_acceleration)),
                },
            },
            UiControl {
                id: "ui:input:mouse-smooth".into(),
                label: "Mouse smoothing".into(),
                rect: row(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.mouse_smoothing,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT_MOUSE, "Mouse", controls)
    }

    fn build_controls_movement_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl {
                id: "ui:input:always-run".into(),
                label: "Always run".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.always_run,
                },
            },
            UiControl {
                id: "ui:input:look-spring".into(),
                label: "Look spring".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.look_spring,
                },
            },
            UiControl {
                id: "ui:input:look-strafe".into(),
                label: "Look strafe".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.look_strafe,
                },
            },
            UiControl {
                id: "ui:input:free-look".into(),
                label: "Free look".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.free_look,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT_MOVEMENT, "Movement", controls)
    }

    fn build_controls_gamepad_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl {
                id: "ui:gp:vibration".into(),
                label: "Controller vibration".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.controller_vibration,
                },
            },
            UiControl {
                id: "ui:gp:vibration-strength".into(),
                label: "Vibration strength".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.controller_vibration_strength,
                    min: 0.0,
                    max: 1.0,
                    step: 0.1,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.controller_vibration_strength * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:gp:invert".into(),
                label: "Invert controller look".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.invert_controller,
                },
            },
            UiControl {
                id: "ui:gp:swap-sticks".into(),
                label: "Swap controller sticks".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.swap_sticks,
                },
            },
            UiControl {
                id: "ui:gp:turn-speed".into(),
                label: "Controller turn speed".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.controller_turn_speed,
                    min: 60.0,
                    max: 540.0,
                    step: 10.0,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:look-speed".into(),
                label: "Controller look speed".into(),
                rect: row(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.controller_look_speed,
                    min: 60.0,
                    max: 360.0,
                    step: 10.0,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:move-deadzone".into(),
                label: "Move stick deadzone".into(),
                rect: row(6),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.move_deadzone,
                    min: 0.0,
                    max: 0.5,
                    step: 0.025,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:look-deadzone".into(),
                label: "Look stick deadzone".into(),
                rect: row(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.look_deadzone,
                    min: 0.0,
                    max: 0.5,
                    step: 0.025,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:look-curve".into(),
                label: "Look stick response curve".into(),
                rect: row(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.look_curve,
                    min: 1.0,
                    max: 4.0,
                    step: 0.25,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:trigger".into(),
                label: "Trigger threshold".into(),
                rect: row(9),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.trigger_threshold,
                    min: 0.05,
                    max: 0.9,
                    step: 0.05,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:move-curve".into(),
                label: "Move stick response curve".into(),
                rect: row(10),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.move_curve,
                    min: 1.0,
                    max: 4.0,
                    step: 0.25,
                    value_label: None,
                },
            },
            UiControl {
                id: "ui:gp:move-shape".into(),
                label: "Move deadzone shape".into(),
                rect: row(11),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.move_deadzone_shape.clone(),
                    choices: vec![
                        UiChoice::new("radial", "Radial"),
                        UiChoice::new("axial", "Axial"),
                    ],
                },
            },
            UiControl {
                id: "ui:gp:look-shape".into(),
                label: "Look deadzone shape".into(),
                rect: row(12),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.look_deadzone_shape.clone(),
                    choices: vec![
                        UiChoice::new("radial", "Radial"),
                        UiChoice::new("axial", "Axial"),
                    ],
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT_GAMEPAD, "Gamepad", controls)
    }

    fn build_controls_joystick_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl {
                id: "ui:joy:enabled".into(),
                label: "Joystick input".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.joystick_enabled,
                },
            },
            UiControl {
                id: "ui:joy:profile".into(),
                label: "Joystick profile".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.joystick_profile.clone(),
                    choices: vec![
                        UiChoice::new("linux", "Linux"),
                        UiChoice::new("windows", "Windows"),
                    ],
                },
            },
            UiControl {
                id: "ui:joy:threshold".into(),
                label: "Joystick threshold".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.joystick_threshold,
                    min: 0.05,
                    max: 0.5,
                    step: 0.05,
                    value_label: None,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT_JOYSTICK, "Joystick", controls)
    }

    fn build_controls_midi_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let controls = vec![
            UiControl {
                id: "ui:midi:enabled".into(),
                label: "MIDI input".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: self.settings.midi_enabled,
                },
            },
            UiControl {
                id: "ui:midi:channel".into(),
                label: "MIDI channel".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.midi_channel,
                    min: 1.0,
                    max: 16.0,
                    step: 1.0,
                    value_label: None,
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_INPUT_MIDI, "MIDI", controls)
    }

    fn build_controls_assignment_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let seat_choices = vec![
            UiChoice::new("0", "Player 1"),
            UiChoice::new("1", "Player 2"),
            UiChoice::new("2", "Player 3"),
            UiChoice::new("3", "Player 4"),
            UiChoice::new("none", "Unassigned"),
        ];
        let controls = vec![
            UiControl {
                id: "ui:assign:kb".into(),
                label: "Keyboard & mouse".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.keyboard_player.clone(),
                    choices: seat_choices.clone(),
                },
            },
            UiControl {
                id: "ui:assign:gp".into(),
                label: "Controller".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.controller_player.clone(),
                    choices: seat_choices,
                },
            },
            UiControl {
                id: "ui:assign:gp-dev".into(),
                label: "Controller device".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.controller_device.clone(),
                    choices: vec![
                        UiChoice::new("automatic", "Automatic"),
                        UiChoice::new("none", "None"),
                    ],
                },
            },
        ];
        Self::scrollable_settings_page(
            MENU_SETTINGS_INPUT_ASSIGNMENT,
            "Player assignment",
            controls,
        )
    }

    fn build_network_settings_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let color_choices: Vec<UiChoice> = Q1_COLOR_NAMES
            .iter()
            .enumerate()
            .map(|(i, n)| UiChoice::new(i.to_string(), *n))
            .collect();
        let controls = vec![
            UiControl {
                id: "ui:net:name".into(),
                label: "Player name".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.settings.player_name.clone(),
                    max_len: 32,
                    masked: false,
                },
            },
            UiControl {
                id: "ui:net:shirt".into(),
                label: "Shirt color".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.player_shirt_color.clone(),
                    choices: color_choices.clone(),
                },
            },
            UiControl {
                id: "ui:net:pants".into(),
                label: "Pants color".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.player_pants_color.clone(),
                    choices: color_choices,
                },
            },
            UiControl {
                id: "ui:net:hand".into(),
                label: "Weapon hand".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.weapon_hand.clone(),
                    choices: vec![
                        UiChoice::new("0", "Right"),
                        UiChoice::new("1", "Left"),
                        UiChoice::new("2", "Center"),
                    ],
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_NETWORK, "Network", controls)
    }

    fn build_accessibility_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        let a = &self.settings.appearance;
        let controls = vec![
            UiControl {
                id: "ui:a11y:typeface".into(),
                label: "Typeface".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: a.typeface.as_id().to_string(),
                    choices: vec![
                        UiChoice::new("standard", "Standard"),
                        UiChoice::new("bold", "Bold"),
                    ],
                },
            },
            UiControl {
                id: "ui:a11y:colors".into(),
                label: "Colorblind mode".into(),
                rect: row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: a.color_mode.as_id().to_string(),
                    choices: vec![
                        UiChoice::new("standard", "Standard"),
                        UiChoice::new("blue-yellow", "Blue and yellow"),
                        UiChoice::new("monochrome", "Monochrome"),
                    ],
                },
            },
            UiControl {
                id: "ui:a11y:hud-scale".into(),
                label: "HUD size".into(),
                rect: row(2),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: f64::from(a.hud_scale),
                    min: 0.5,
                    max: 1.5,
                    step: 0.05,
                    value_label: Some(format!("{}%", (a.hud_scale * 100.0).round() as i32)),
                },
            },
            UiControl {
                id: "ui:a11y:text-scale".into(),
                label: "Text size".into(),
                rect: row(3),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: f64::from(a.text_scale),
                    min: 0.75,
                    max: 2.0,
                    step: 0.05,
                    value_label: Some(format!("{}%", (a.text_scale * 100.0).round() as i32)),
                },
            },
            UiControl {
                id: "ui:a11y:menu-scale".into(),
                label: "Menu size".into(),
                rect: row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: f64::from(a.menu_scale),
                    min: 0.75,
                    max: 1.0,
                    step: 0.05,
                    value_label: Some(format!("{}%", (a.menu_scale * 100.0).round() as i32)),
                },
            },
            UiControl {
                id: "ui:a11y:crosshair".into(),
                label: "Crosshair".into(),
                rect: row(5),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: a.crosshair,
                },
            },
            UiControl {
                id: "ui:a11y:crosshair-style".into(),
                label: "Crosshair style".into(),
                rect: row(6),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.crosshair_style.clone(),
                    choices: vec![
                        UiChoice::new("classic", "Classic +"),
                        UiChoice::new("dot", "Dot"),
                        UiChoice::new("cross", "Cross"),
                        UiChoice::new("circle", "Circle"),
                        UiChoice::new("chevron", "Chevron"),
                        UiChoice::new("brackets", "Brackets"),
                        UiChoice::new("none", "None"),
                    ],
                },
            },
            UiControl {
                id: "ui:a11y:crosshair-color".into(),
                label: "Crosshair color".into(),
                rect: row(7),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.crosshair_color.clone(),
                    choices: vec![
                        UiChoice::new("white", "White"),
                        UiChoice::new("green", "Green"),
                        UiChoice::new("cyan", "Cyan"),
                        UiChoice::new("yellow", "Yellow"),
                        UiChoice::new("red", "Red"),
                        UiChoice::new("magenta", "Magenta"),
                    ],
                },
            },
            UiControl {
                id: "ui:a11y:crosshair-size".into(),
                label: "Crosshair size".into(),
                rect: row(8),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: f64::from(a.crosshair_size),
                    min: 2.0,
                    max: 32.0,
                    step: 1.0,
                    value_label: Some(format!("{} px", a.crosshair_size.round() as i32)),
                },
            },
            UiControl {
                id: "ui:a11y:view-bob".into(),
                label: "View bob".into(),
                rect: row(9),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.view_bob,
                    min: 0.0,
                    max: 1.5,
                    step: 0.1,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.view_bob * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:a11y:screen-shake".into(),
                label: "Screen shake".into(),
                rect: row(10),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.settings.screen_shake,
                    min: 0.0,
                    max: 1.5,
                    step: 0.1,
                    value_label: Some(format!(
                        "{}%",
                        (self.settings.screen_shake * 100.0).round() as i32
                    )),
                },
            },
            UiControl {
                id: "ui:a11y:high-contrast".into(),
                label: "High contrast".into(),
                rect: row(11),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: a.high_contrast,
                },
            },
            UiControl {
                id: "ui:a11y:reduced-flashes".into(),
                label: "Reduce HUD flashes".into(),
                rect: row(12),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: a.reduced_flashes,
                },
            },
            UiControl {
                id: "ui:a11y:captions".into(),
                label: "Closed captions".into(),
                rect: row(13),
                enabled: true,
                visible: true,
                kind: UiControlKind::Toggle {
                    checked: a.captions,
                },
            },
            UiControl::button("ui:a11y:reset", "Reset accessibility settings", row(14)),
            UiControl {
                id: "ui:a11y:console-scale".into(),
                label: "Console text size".into(),
                rect: row(15),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.console_scale.clone(),
                    choices: vec![
                        UiChoice::new("0", "Auto"),
                        UiChoice::new("1", "1x"),
                        UiChoice::new("2", "2x"),
                        UiChoice::new("3", "3x"),
                        UiChoice::new("4", "4x"),
                    ],
                },
            },
        ];
        Self::scrollable_settings_page(MENU_SETTINGS_ACCESSIBILITY, "Accessibility", controls)
    }

    fn build_language_menu(&self) -> UiMenu {
        let row = |i: usize| menu_row_opts(i, 64.0, 92.0, 496.0, 28.0);
        Self::scrollable_settings_page(
            MENU_SETTINGS_LANGUAGE,
            "Language",
            vec![UiControl {
                id: "ui:lang:select".into(),
                label: "Language".into(),
                rect: row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.language.clone(),
                    choices: vec![UiChoice::new("english", "English")],
                },
            }],
        )
    }

    fn build_gyro_menu(&self) -> UiMenu {
        UiMenu {
            id: MENU_SETTINGS_GYRO.into(),
            title: String::new(),
            controls: vec![
                UiControl::button("ui:gyro:device", "Controller", menu_row(0)).disabled(),
                UiControl {
                    id: "ui:gyro:enabled".into(),
                    label: "Gyro aiming".into(),
                    rect: menu_row(1),
                    enabled: false,
                    visible: true,
                    kind: UiControlKind::Toggle {
                        checked: self.settings.gyro_enabled,
                    },
                },
                UiControl::button("ui:gyro:calibrate", "Calibrate", menu_row(2)).disabled(),
                UiControl::button("ui:gyro:cancel", "Cancel calibration", menu_row(3)).disabled(),
                UiControl::button("ui:gyro:status", "No controller connected.", menu_row(4))
                    .disabled(),
                UiControl::button("ui:gyro:reset", "Reset calibration", menu_row(5)).disabled(),
                UiControl::button(
                    "ui:gyro:reconnect",
                    "Recalibrate after reconnecting.",
                    menu_row(6),
                )
                .disabled(),
                UiControl::button("ui:gyro:saved", "", menu_row(7)).disabled(),
                UiControl {
                    id: "ui:gyro:yaw".into(),
                    label: "Gyro yaw sensitivity".into(),
                    rect: menu_row(8),
                    enabled: false,
                    visible: true,
                    kind: UiControlKind::Slider {
                        value: self.settings.gyro_yaw_sensitivity,
                        min: 0.0,
                        max: 10.0,
                        step: 0.1,
                        value_label: None,
                    },
                },
                UiControl {
                    id: "ui:gyro:pitch".into(),
                    label: "Gyro pitch sensitivity".into(),
                    rect: menu_row(9),
                    enabled: false,
                    visible: true,
                    kind: UiControlKind::Slider {
                        value: self.settings.gyro_pitch_sensitivity,
                        min: 0.0,
                        max: 10.0,
                        step: 0.1,
                        value_label: None,
                    },
                },
                UiControl::button("ui:gyro:back", "Back", menu_row(11)),
            ],
            scroll: None,
        }
    }

    fn build_llm_menu(&self) -> UiMenu {
        let provider = self.settings.llm_provider.as_str();
        let pending = self.llm_view.signin_pending;
        let selected_meta = self
            .llm_view
            .models
            .iter()
            .find(|m| m.id == self.settings.llm_model);
        let mut effort_choices = vec![UiChoice::new("", "Model default")];
        let supported_efforts: Vec<String> = selected_meta
            .map(|m| m.reasoning_efforts.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["low".to_string(), "medium".to_string(), "high".to_string()]);
        for eff in &supported_efforts {
            effort_choices.push(UiChoice::new(eff.clone(), eff.clone()));
        }
        let mut controls = vec![
            UiControl {
                id: "ui:llm:provider".into(),
                label: "Provider".into(),
                rect: menu_row(0),
                enabled: !pending,
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.llm_provider.clone(),
                    choices: vec![
                        UiChoice::new("chatgpt-subscription", "ChatGPT Subscription"),
                        UiChoice::new("chatgpt-api", "ChatGPT API"),
                        UiChoice::new("other-api", "Other API"),
                    ],
                },
            },
            UiControl::button(
                "ui:llm:status",
                if pending {
                    "Waiting for browser sign-in"
                } else if self.settings.llm_configured {
                    "Credential stored"
                } else {
                    "No credential stored"
                },
                menu_row(1),
            )
            .disabled(),
            UiControl::button(
                "ui:llm:model",
                format!(
                    "Model: {}",
                    if self.settings.llm_model.is_empty() {
                        "Select a model"
                    } else {
                        &self.settings.llm_model
                    }
                ),
                menu_row(2),
            )
            .with_enabled(!pending),
            UiControl {
                id: "ui:llm:effort".into(),
                label: "Reasoning effort".into(),
                rect: menu_row(3),
                enabled: !pending && !self.settings.llm_model.is_empty(),
                visible: true,
                kind: UiControlKind::Choice {
                    selected: self.settings.llm_reasoning_effort.clone(),
                    choices: effort_choices,
                },
            },
        ];
        if provider == "chatgpt-subscription" {
            controls.push(
                UiControl::button("ui:llm:signin", "Sign in with ChatGPT", menu_row(4))
                    .with_enabled(!pending),
            );
            controls.push(
                UiControl::button("ui:llm:cancel-signin", "Cancel sign-in", menu_row(5))
                    .with_enabled(pending),
            );
            controls.push(
                UiControl::button("ui:llm:signout", "Sign out", menu_row(6))
                    .with_enabled(!pending && self.settings.llm_configured),
            );
        } else {
            controls.push(UiControl {
                id: "ui:llm:key".into(),
                label: "Paste API key".into(),
                rect: menu_row(4),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.settings.llm_api_key.clone(),
                    max_len: 512,
                    masked: true,
                },
            });
            controls.push(
                UiControl::button("ui:llm:remove-key", "Remove stored key", menu_row(5))
                    .with_enabled(self.settings.llm_configured),
            );
            if provider == "other-api" {
                controls.push(UiControl {
                    id: "ui:llm:base-url".into(),
                    label: "Base URL".into(),
                    rect: menu_row(6),
                    enabled: true,
                    visible: true,
                    kind: UiControlKind::TextEntry {
                        text: self.settings.llm_base_url.clone(),
                        max_len: 512,
                        masked: false,
                    },
                });
                controls.push(
                    UiControl::button(
                        "ui:llm:transport",
                        "OpenAI-compatible Chat Completions",
                        menu_row(7),
                    )
                    .disabled(),
                );
            }
        }
        // Row 8: Save settings + Refresh models (exact TS split layout!)
        controls.push(
            UiControl::button(
                "ui:llm:save",
                "Save settings",
                UiRect::new(64.0, menu_row(8).y, 248.0, menu_row(8).height),
            )
            .with_enabled(!pending),
        );
        controls.push(
            UiControl::button(
                "ui:llm:refresh",
                if self.llm_view.catalog_loading {
                    "Loading models..."
                } else {
                    "Refresh models"
                },
                UiRect::new(328.0, menu_row(8).y, 248.0, menu_row(8).height),
            )
            .with_enabled(
                !pending && !self.llm_view.catalog_loading && self.settings.llm_configured,
            ),
        );
        let msg = if !self.settings.llm_status.is_empty() {
            self.settings.llm_status.as_str()
        } else if self.settings.llm_model.is_empty() {
            "Select a model after signing in or saving an API key."
        } else {
            "Console: llm_ask or llm_exec"
        };
        for (i, line) in wrap_words(msg, 54).into_iter().take(2).enumerate() {
            controls.push(
                UiControl::button(format!("ui:llm:msg:{i}"), line, menu_row(9 + i)).disabled(),
            );
        }
        controls.push(UiControl::button("ui:llm:back", "Back", menu_row(11)));
        UiMenu {
            id: MENU_SETTINGS_LLM.into(),
            title: "LLM options".into(),
            controls,
            scroll: None,
        }
    }

    fn build_llm_models_menu(&self) -> UiMenu {
        let models = if !self.llm_view.models.is_empty() {
            self.llm_view.models.clone()
        } else {
            crate::llm_host::fallback_models_for_provider(&self.settings.llm_provider)
        };
        let per_page = 9usize;
        let pages = models.len().div_ceil(per_page).max(1);
        let page = self.llm_view.model_page.min(pages - 1);
        let mut controls: Vec<UiControl> = models
            .iter()
            .skip(page * per_page)
            .take(per_page)
            .enumerate()
            .map(|(i, m)| {
                let prefix = if self.settings.llm_model == m.id {
                    "> "
                } else {
                    ""
                };
                let label = if m.recommended {
                    format!("{prefix}{} (recommended)", m.id)
                } else {
                    format!("{prefix}{}", m.id)
                };
                UiControl::button(format!("ui:llm:pick-model:{}", m.id), label, menu_row(i))
            })
            .collect();
        if pages > 1 {
            controls.push(UiControl::button(
                "ui:llm:models-page",
                format!("More models ({}/{pages})", page + 1),
                menu_row(9),
            ));
        }
        controls.push(UiControl::button(
            "ui:llm:models-back",
            "Back",
            menu_row(11),
        ));
        UiMenu {
            id: MENU_SETTINGS_LLM_MODELS.into(),
            title: "Select LLM model".into(),
            controls,
            scroll: None,
        }
    }

    fn binding_rows(&self) -> Vec<(String, String, String, Option<String>)> {
        let terms: Vec<String> = self
            .bindings_query
            .to_ascii_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let mut rows = Vec::new();
        for b in &self.settings.bindings {
            let hay = format!("{} {}", b.label, b.keys.join(" ")).to_ascii_lowercase();
            if !terms.iter().all(|t| hay.contains(t.as_str())) {
                continue;
            }
            if b.keys.is_empty() {
                rows.push((
                    b.action_id.clone(),
                    b.action_id.clone(),
                    b.label.clone(),
                    None,
                ));
            } else {
                for k in &b.keys {
                    rows.push((
                        format!("{}:{k}", b.action_id),
                        b.action_id.clone(),
                        b.label.clone(),
                        Some(k.clone()),
                    ));
                }
            }
        }
        rows
    }

    fn build_bindings_menu(&self) -> UiMenu {
        let rows = self.binding_rows();
        let selected = self
            .bindings_selected
            .as_deref()
            .filter(|s| rows.iter().any(|r| r.0 == *s))
            .or_else(|| rows.first().map(|r| r.0.as_str()))
            .map(str::to_string);
        let cur = selected
            .as_deref()
            .and_then(|s| rows.iter().find(|r| r.0 == s));
        let list_rows: Vec<UiListRow> = if rows.is_empty() {
            vec![UiListRow {
                id: "empty".into(),
                cells: vec!["No matching actions".into()],
                enabled: false,
                action_label: None,
            }]
        } else {
            rows.iter()
                .map(|(rid, _, lbl, key)| UiListRow {
                    id: rid.clone(),
                    cells: vec![
                        lbl.clone(),
                        key.clone().unwrap_or_else(|| "Unbound".to_string()),
                    ],
                    enabled: true,
                    action_label: key.as_ref().map(|_| "X".to_string()),
                })
                .collect()
        };
        UiMenu {
            id: MENU_BINDINGS.into(),
            title: "Bindings".into(),
            controls: vec![
                UiControl {
                    id: "ui:bindings:search".into(),
                    label: "Search actions".into(),
                    rect: UiRect::new(48.0, 80.0, 544.0, 28.0),
                    enabled: true,
                    visible: true,
                    kind: UiControlKind::TextEntry {
                        text: self.bindings_query.clone(),
                        max_len: 80,
                        masked: false,
                    },
                },
                UiControl::button(
                    "ui:bindings:head",
                    "Action",
                    UiRect::new(48.0, 112.0, 316.0, 24.0),
                )
                .disabled(),
                UiControl::button(
                    "ui:bindings:key-head",
                    "Key",
                    UiRect::new(364.0, 112.0, 228.0, 24.0),
                )
                .disabled(),
                UiControl {
                    id: "ui:bindings:list".into(),
                    label: "Bindings".into(),
                    rect: UiRect::new(48.0, 136.0, 544.0, 240.0),
                    enabled: !rows.is_empty(),
                    visible: true,
                    kind: UiControlKind::List {
                        rows: list_rows,
                        selected,
                        row_height: 24.0,
                        column_widths: Some(vec![316.0, 208.0]),
                    },
                },
                UiControl::button(
                    "ui:bindings:add",
                    "Add binding",
                    UiRect::new(48.0, 380.0, 176.0, 28.0),
                )
                .with_enabled(cur.is_some()),
                UiControl::button(
                    "ui:bindings:remove",
                    "Remove key",
                    UiRect::new(232.0, 380.0, 176.0, 28.0),
                )
                .with_enabled(cur.is_some_and(|c| c.3.is_some())),
                UiControl::button(
                    "ui:bindings:clear",
                    "Clear action",
                    UiRect::new(416.0, 380.0, 176.0, 28.0),
                )
                .with_enabled(cur.is_some_and(|c| c.3.is_some())),
                UiControl::button(
                    "ui:bindings:back",
                    "Back",
                    UiRect::new(48.0, 412.0, 100.0, 28.0),
                ),
                UiControl::button(
                    "ui:bindings:reset",
                    "Reset bindings",
                    UiRect::new(416.0, 412.0, 176.0, 28.0),
                ),
            ],
            scroll: None,
        }
    }

    fn build_bindings_conflict_menu(&self) -> UiMenu {
        let Some(c) = &self.bindings_conflict else {
            return UiMenu {
                id: MENU_BINDINGS_CONFLICT.into(),
                title: "Binding conflict".into(),
                controls: vec![UiControl::button(
                    "ui:bindings:cancel",
                    "Cancel",
                    menu_row(4),
                )],
                scroll: None,
            };
        };
        UiMenu {
            id: MENU_BINDINGS_CONFLICT.into(),
            title: format!("{} is already bound", c.new_key),
            controls: vec![
                UiControl::button(
                    "ui:bindings:old",
                    format!("Currently: {}", c.previous_action_label),
                    menu_row(1),
                )
                .disabled(),
                UiControl::button(
                    "ui:bindings:new",
                    format!("Replace with: {}", c.action_label),
                    menu_row(2),
                )
                .disabled(),
                UiControl::button("ui:bindings:cancel", "Cancel", menu_row(4)),
                UiControl::button("ui:bindings:replace", "Replace binding", menu_row(5)),
            ],
            scroll: None,
        }
    }

    fn build_library_page(&self, id: &str) -> UiMenu {
        let title = match id {
            MENU_LIB_ADDONS => "Add-ons — Quaddicted",
            MENU_LIB_DEMOS => "Demos",
            MENU_LIB_MOVIES => "Movies",
            MENU_LIB_CONFIGS => "Configurations",
            MENU_LIB_PROFILES => "Server profiles",
            MENU_LIB_PROGRESS => "Achievements and progress",
            _ => "Library",
        };
        let query = self.library_query.get(id).cloned().unwrap_or_default();
        let qlow = query.to_ascii_lowercase();
        let entries: Vec<&LibraryItem> = self
            .library_entries
            .get(id)
            .map(|v| {
                v.iter()
                    .filter(|e| {
                        format!("{} {}", e.label, e.detail)
                            .to_ascii_lowercase()
                            .contains(&qlow)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let selected = self
            .library_selected
            .get(id)
            .filter(|s| entries.iter().any(|e| &e.id == *s))
            .cloned()
            .or_else(|| entries.first().map(|e| e.id.clone()));
        let can_open = selected
            .as_deref()
            .and_then(|s| entries.iter().find(|e| e.id == s))
            .is_some_and(|e| e.unavailable.is_none());
        let status = self
            .library_status
            .get(id)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if entries.is_empty() {
                    "No matching entries".to_string()
                } else {
                    format!("{} entries", entries.len())
                }
            });
        let has_create = id == MENU_LIB_CONFIGS || id == MENU_LIB_PROFILES;
        let create_name = self
            .library_create_name
            .get(id)
            .cloned()
            .unwrap_or_default();

        let mut controls = vec![
            UiControl {
                id: "ui:library:search".into(),
                label: "Search".into(),
                rect: UiRect::new(48.0, 88.0, 544.0, 28.0),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: query,
                    max_len: 80,
                    masked: false,
                },
            },
            UiControl {
                id: "ui:library:entries".into(),
                label: title.into(),
                rect: UiRect::new(48.0, 122.0, 544.0, 198.0),
                enabled: true,
                visible: true,
                kind: UiControlKind::List {
                    rows: entries
                        .iter()
                        .map(|e| UiListRow {
                            id: e.id.clone(),
                            cells: vec![
                                e.label.clone(),
                                e.unavailable.clone().unwrap_or_else(|| e.detail.clone()),
                            ],
                            enabled: e.unavailable.is_none(),
                            action_label: None,
                        })
                        .collect(),
                    selected,
                    row_height: 33.0,
                    column_widths: None,
                },
            },
            UiControl::button(
                "ui:library:open",
                "Open",
                UiRect::new(48.0, 326.0, 164.0, 28.0),
            )
            .with_enabled(can_open),
            UiControl::button(
                "ui:library:refresh",
                "Refresh",
                UiRect::new(222.0, 326.0, 164.0, 28.0),
            ),
        ];
        if has_create {
            controls.push(UiControl {
                id: "ui:library:name".into(),
                label: "Name".into(),
                rect: UiRect::new(48.0, 358.0, 354.0, 28.0),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: create_name.clone(),
                    max_len: 128,
                    masked: false,
                },
            });
            controls.push(
                UiControl::button(
                    "ui:library:create",
                    if id == MENU_LIB_CONFIGS {
                        "Save config"
                    } else {
                        "Save profile"
                    },
                    UiRect::new(414.0, 358.0, 178.0, 28.0),
                )
                .with_enabled(!create_name.trim().is_empty()),
            );
        }
        controls.push(
            UiControl::button(
                "ui:library:status",
                status,
                UiRect::new(48.0, 390.0, 544.0, 22.0),
            )
            .disabled(),
        );
        controls.push(UiControl::button(
            "ui:library:back",
            "Back",
            UiRect::new(48.0, 418.0, 544.0, 28.0),
        ));
        UiMenu {
            id: id.into(),
            title: title.into(),
            controls,
            scroll: None,
        }
    }

    fn build_mods_menu(&self) -> UiMenu {
        let terms: Vec<String> = self
            .mods_query
            .to_ascii_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let rows: Vec<&ModEntry> = self
            .mods
            .iter()
            .filter(|r| {
                let hay = format!("{} {}", r.title, r.source).to_ascii_lowercase();
                terms.iter().all(|t| hay.contains(t.as_str()))
            })
            .collect();
        let selected = self
            .mods_selected
            .as_deref()
            .filter(|s| rows.iter().any(|r| r.id == *s))
            .or_else(|| rows.first().map(|r| r.id.as_str()))
            .map(str::to_string);
        let cur = selected
            .as_deref()
            .and_then(|s| rows.iter().find(|r| r.id == s))
            .copied();
        let enabled_count = self.mods.iter().filter(|m| m.enabled).count();
        let mut detail_msgs = Vec::new();
        if let Some(c) = cur {
            detail_msgs.push(format!("{} ({})", c.title, c.source));
            if let Some(unavail) = &c.unavailable {
                detail_msgs.push(unavail.clone());
            }
        }
        detail_msgs.push(if !self.mods_status.is_empty() {
            self.mods_status.clone()
        } else {
            format!("{enabled_count} enabled")
        });
        let detail_lines: Vec<String> =
            detail_msgs.iter().flat_map(|m| wrap_words(m, 42)).collect();
        let details: Vec<UiControl> = detail_lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                UiControl::button(
                    format!("ui:mods:detail:{i}"),
                    line.trim(),
                    UiRect::new(48.0, 372.0 + i as f32 * 24.0, 528.0, 24.0),
                )
                .disabled()
            })
            .collect();
        let detail_ids: Vec<String> = details.iter().map(|c| c.id.clone()).collect();
        let list_rows = if rows.is_empty() {
            vec![UiListRow {
                id: "empty".into(),
                cells: vec![if self.mods.is_empty() {
                    "No mods available".into()
                } else {
                    "No matching mods".into()
                }],
                enabled: false,
                action_label: None,
            }]
        } else {
            rows.iter()
                .map(|r| UiListRow {
                    id: r.id.clone(),
                    cells: vec![
                        r.title.clone(),
                        r.source.clone(),
                        if r.enabled {
                            "Enabled".into()
                        } else if r.unavailable.is_none() {
                            "Disabled".into()
                        } else {
                            "Unavailable".into()
                        },
                    ],
                    enabled: true,
                    action_label: None,
                })
                .collect()
        };
        let mut controls = vec![
            UiControl {
                id: "ui:mods:search".into(),
                label: "Search mods".into(),
                rect: UiRect::new(48.0, 80.0, 544.0, 28.0),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.mods_query.clone(),
                    max_len: 80,
                    masked: false,
                },
            },
            UiControl::button(
                "ui:mods:title",
                "Mod",
                UiRect::new(48.0, 112.0, 216.0, 28.0),
            )
            .disabled(),
            UiControl::button(
                "ui:mods:source",
                "Source",
                UiRect::new(264.0, 112.0, 168.0, 28.0),
            )
            .disabled(),
            UiControl::button(
                "ui:mods:state",
                "State",
                UiRect::new(432.0, 112.0, 160.0, 28.0),
            )
            .disabled(),
            UiControl {
                id: "ui:mods:list".into(),
                label: "Mods".into(),
                rect: UiRect::new(48.0, 140.0, 544.0, 192.0),
                enabled: !rows.is_empty(),
                visible: true,
                kind: UiControlKind::List {
                    rows: list_rows,
                    selected,
                    row_height: 32.0,
                    column_widths: Some(vec![216.0, 168.0, 144.0]),
                },
            },
            UiControl::button(
                "ui:mods:toggle",
                if cur.is_some_and(|c| c.enabled) {
                    "Disable"
                } else {
                    "Enable"
                },
                UiRect::new(48.0, 340.0, 176.0, 28.0),
            )
            .with_enabled(cur.is_some_and(|c| c.enabled || c.unavailable.is_none())),
            UiControl::button(
                "ui:mods:refresh",
                "Refresh",
                UiRect::new(232.0, 340.0, 176.0, 28.0),
            ),
            UiControl::button(
                "ui:mods:back",
                "Back",
                UiRect::new(416.0, 340.0, 176.0, 28.0),
            ),
        ];
        controls.extend(details);
        UiMenu {
            id: MENU_MODS.into(),
            title: "Mods".into(),
            controls,
            scroll: Some(UiScrollRegion {
                rect: UiRect::new(48.0, 372.0, 544.0, 72.0),
                content_height: detail_lines.len() as f32 * 24.0,
                controls: detail_ids,
            }),
        }
    }

    fn build_local_lobby_menu(&self) -> UiMenu {
        let mut controls = Vec::new();
        if let Some(lobby) = &self.active_lobby {
            controls.push(
                UiControl::button(
                    "ui:lobby:phase",
                    format!("{}: Waiting for readiness", lobby.name),
                    menu_row(0),
                )
                .disabled(),
            );
            controls.push(
                UiControl::button(
                    "ui:lobby:member-0",
                    format!(
                        "{}: {} ({} seat{})",
                        self.settings.player_name,
                        if lobby.ready { "Ready" } else { "Not ready" },
                        lobby.seats,
                        if lobby.seats == 1 { "" } else { "s" }
                    ),
                    menu_row(1),
                )
                .disabled(),
            );
            controls.push(UiControl::button(
                "ui:lobby:ready",
                if lobby.ready { "Not ready" } else { "Ready" },
                menu_row(5),
            ));
            controls.push(
                UiControl::button("ui:lobby:start", "Start match", menu_row(6))
                    .with_enabled(lobby.ready),
            );
            controls.push(UiControl::button(
                "ui:lobby:leave",
                "Close lobby",
                menu_row(7),
            ));
            controls.push(
                UiControl::button("ui:lobby:members", "More members", menu_row(8)).disabled(),
            );
        } else {
            controls.push(UiControl {
                id: "ui:lobby:name".into(),
                label: "Lobby name".into(),
                rect: menu_row(0),
                enabled: true,
                visible: true,
                kind: UiControlKind::TextEntry {
                    text: self.lobby_name.clone(),
                    max_len: 64,
                    masked: false,
                },
            });
            controls.push(UiControl {
                id: "ui:lobby:capacity".into(),
                label: "Player capacity".into(),
                rect: menu_row(1),
                enabled: true,
                visible: true,
                kind: UiControlKind::Slider {
                    value: self.lobby_capacity as f64,
                    min: 1.0,
                    max: 64.0,
                    step: 1.0,
                    value_label: None,
                },
            });
            controls.push(
                UiControl::button("ui:lobby:host", "Host selected game", menu_row(2))
                    .with_enabled(!self.lobby_name.trim().is_empty()),
            );
            controls.push(
                UiControl::button("ui:lobby:previous", "Previous lobbies", menu_row(7)).disabled(),
            );
            controls
                .push(UiControl::button("ui:lobby:next", "Next lobbies", menu_row(8)).disabled());
        }
        controls.push(
            UiControl::button(
                "ui:lobby:status",
                if self.lobby_status.is_empty() {
                    "Local shared service; not a retail platform lobby."
                } else {
                    &self.lobby_status
                },
                menu_row(9),
            )
            .disabled(),
        );
        controls.push(UiControl::button("ui:lobby:back", "Back", menu_row(11)));
        UiMenu {
            id: MENU_LOCAL_LOBBY.into(),
            title: "Local lobbies".into(),
            controls,
            scroll: None,
        }
    }

    fn build_ingame_saves_menu(&self, saving: bool) -> UiMenu {
        let pages = self.saves.len().div_ceil(5).max(1);
        let page = self.save_page.min(pages - 1);
        let mut controls = Vec::new();
        if saving {
            controls.push(UiControl::button(
                "ui:saves:new",
                "New saved game",
                menu_row(0),
            ));
        }
        for (idx, row) in self.saves.iter().skip(page * 5).take(5).enumerate() {
            let thumb_tag = if row.has_thumbnail { " [THUMB]" } else { "" };
            controls.push(UiControl::button(
                format!("ui:saves:slot:{}", row.id),
                format!("{} - {}{thumb_tag}", row.label, row.map),
                menu_row(idx + 1),
            ));
        }
        if pages > 1 {
            controls.push(UiControl::button(
                "ui:saves:previous",
                "Previous page",
                menu_row(6),
            ));
            controls.push(UiControl::button(
                "ui:saves:next",
                format!("Next page ({}/{pages})", page + 1),
                menu_row(7),
            ));
        }
        controls.push(UiControl::button(
            "ui:saves:refresh",
            "Refresh",
            menu_row(8),
        ));
        let msg = if !self.save_message.is_empty() {
            self.save_message.as_str()
        } else if self.saves.is_empty() {
            "No saved games yet."
        } else {
            ""
        };
        for (i, line) in wrap_words(msg, 48).into_iter().take(2).enumerate() {
            controls.push(
                UiControl::button(format!("ui:saves:msg:{i}"), line, menu_row(9 + i)).disabled(),
            );
        }
        controls.push(UiControl::button("ui:saves:back", "Cancel", menu_row(11)));
        UiMenu {
            id: if saving {
                MENU_SAVES_SAVE
            } else {
                MENU_SAVES_LOAD
            }
            .into(),
            title: if saving { "Save game" } else { "Load game" }.into(),
            controls,
            scroll: None,
        }
    }

    // -------------------------------------------------------------------------
    // Event Dispatch (`process_events`)
    // -------------------------------------------------------------------------

    fn process_events(
        &mut self,
        active_menu: &str,
        events: Vec<UiControlEvent>,
        ctx: &MenuHostContext,
    ) -> Vec<MenuEffect> {
        let mut out = Vec::new();
        for ev in events {
            match ev {
                UiControlEvent::MenuClosed { .. } => {
                    if active_menu == MENU_SESSION {
                        self.dropdown = None;
                    }
                    if self.controller.stack_len() == 0 {
                        if ctx.in_game {
                            out.push(MenuEffect::ResumeGame);
                        } else {
                            self.controller.open_menu(MENU_MAIN);
                        }
                    }
                }
                UiControlEvent::BindingCaptureCancelled => {
                    self.bindings_capture_target = None;
                }
                UiControlEvent::BindingCaptured { input_name } => {
                    if let Some((action_id, old_key)) = self.bindings_capture_target.take() {
                        if let Some(existing_action) = self
                            .settings
                            .action_for_key(&input_name)
                            .map(str::to_string)
                        {
                            if existing_action != action_id {
                                let prev_lbl = self
                                    .settings
                                    .bindings
                                    .iter()
                                    .find(|b| b.action_id == existing_action)
                                    .map(|b| b.label.clone())
                                    .unwrap_or(existing_action);
                                let new_lbl = self
                                    .settings
                                    .bindings
                                    .iter()
                                    .find(|b| b.action_id == action_id)
                                    .map(|b| b.label.clone())
                                    .unwrap_or_else(|| action_id.clone());
                                self.bindings_conflict = Some(PendingBindingConflict {
                                    action_id,
                                    action_label: new_lbl,
                                    previous_action_label: prev_lbl,
                                    old_key,
                                    new_key: input_name,
                                });
                                self.controller.open_menu(MENU_BINDINGS_CONFLICT);
                                continue;
                            }
                        }
                        if let Some(old) = old_key {
                            self.settings.unbind_key(&old);
                        }
                        self.settings.bind_key(&action_id, &input_name);
                        self.bindings_selected = Some(format!("{action_id}:{input_name}"));
                        out.push(MenuEffect::PersistSettings);
                    }
                }
                UiControlEvent::ActivateButton { id } => {
                    self.handle_button(active_menu, &id, ctx, &mut out);
                }
                UiControlEvent::ToggleChanged { id, checked } => {
                    self.handle_toggle(&id, checked, &mut out);
                }
                UiControlEvent::SliderChanged { id, value } => {
                    self.handle_slider(&id, value, &mut out);
                }
                UiControlEvent::ChoiceSelected { id, value } => {
                    self.handle_choice(&id, &value, &mut out);
                }
                UiControlEvent::TextChanged { id, text } => {
                    self.handle_text_change(active_menu, &id, text);
                }
                UiControlEvent::TextSubmitted { id, text } => {
                    self.handle_text_submit(active_menu, &id, text, &mut out);
                }
                UiControlEvent::ListSelected { id, row_id } => {
                    if id == "ui:bindings:list" {
                        self.bindings_selected = Some(row_id);
                    } else if id == "ui:library:entries" {
                        self.library_selected
                            .insert(active_menu.to_string(), row_id);
                    } else if id == "ui:mods:list" {
                        self.mods_selected = Some(row_id);
                    }
                }
                UiControlEvent::ListActivated { id, row_id } => {
                    if id == "ui:bindings:list" {
                        self.bindings_selected = Some(row_id.clone());
                        let rows = self.binding_rows();
                        if let Some((_, aid, _, old_k)) = rows.into_iter().find(|r| r.0 == row_id) {
                            self.bindings_capture_target = Some((aid, old_k));
                            self.controller.begin_binding_capture();
                        }
                    } else if id == "ui:library:entries" {
                        self.library_selected
                            .insert(active_menu.to_string(), row_id.clone());
                        self.activate_library_item(active_menu, &row_id, &mut out);
                    } else if id == "ui:mods:list" {
                        self.toggle_mod(&row_id);
                    }
                }
                UiControlEvent::ListRowAction { id, row_id } => {
                    if id == "ui:bindings:list" {
                        let rows = self.binding_rows();
                        if let Some((_, _, _, Some(key))) = rows.into_iter().find(|r| r.0 == row_id)
                        {
                            self.settings.unbind_key(&key);
                            out.push(MenuEffect::PersistSettings);
                        }
                    }
                }
            }
        }
        out
    }

    fn handle_button(
        &mut self,
        active_menu: &str,
        id: &str,
        ctx: &MenuHostContext,
        out: &mut Vec<MenuEffect>,
    ) {
        // Common back buttons
        if matches!(
            id,
            "ui:startup:back"
                | "ui:settings:back"
                | "ui:bindings:back"
                | "ui:gyro:back"
                | "ui:llm:back"
                | "ui:llm:models-back"
                | "ui:library:back"
                | "ui:mods:back"
                | "ui:lobby:back"
                | "ui:saves:back"
                | "ui:match:back"
                | "ui:progress:back"
                | "ui:arena:back"
                | "ui:startup:server-back"
                | "ui:startup:server-filters-back"
                | "ui:bindings:cancel"
                | "ui:bindings:keep"
                | "ui:settings:keep"
        ) {
            self.dropdown = None;
            self.controller.close_menu();
            if self.controller.stack_len() == 0 {
                if ctx.in_game {
                    out.push(MenuEffect::ResumeGame);
                } else {
                    self.controller.open_menu(MENU_MAIN);
                }
            }
            return;
        }

        // Main menu
        match id {
            "ui:startup:play-game" => {
                self.status.clear();
                self.preferred_launch_mode = None;
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                return;
            }
            "ui:startup:quick-skirmish" => {
                self.status.clear();
                self.preferred_launch_mode = Some("deathmatch".to_string());
                self.controller.open_menu(MENU_NATIVE_FAMILY);
                return;
            }
            "ui:startup:custom-mp" => {
                self.status.clear();
                self.custom.mode = "deathmatch".to_string();
                self.custom.rules = "standard".to_string();
                if let Some(m) = self.default_map_for_launch(&self.custom.map_product, "deathmatch")
                {
                    self.custom.map = m;
                }
                self.dropdown = None;
                self.controller.open_menu(MENU_SESSION);
                return;
            }
            "ui:startup:browse-maps" => {
                self.arena_page = 0;
                self.controller.open_menu(MENU_ARENA_SELECTION);
                return;
            }
            "ui:startup:customize-preset" => {
                if let Some(preset) = self
                    .native_preset_id
                    .as_deref()
                    .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
                    .cloned()
                {
                    let (eng_mode, eng_rules) =
                        launch_mode_to_engine_mode_rules(&self.native_launch_mode);
                    let prod_id = preset.product_id.clone();
                    let map = self
                        .native_arena
                        .clone()
                        .or_else(|| self.default_map_for_launch(&prod_id, &self.native_launch_mode))
                        .unwrap_or_default();
                    let (def_model, def_skin) = self
                        .find_product(&prod_id)
                        .map(|p| {
                            let m = p
                                .models
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "player".to_string());
                            let s = p
                                .skins_by_model
                                .get(&m)
                                .and_then(|v| v.first())
                                .cloned()
                                .unwrap_or_else(|| "default".to_string());
                            (m, s)
                        })
                        .unwrap_or_else(|| ("player".to_string(), "default".to_string()));
                    self.custom.product = prod_id.clone();
                    self.custom.map_product = prod_id.clone();
                    if !map.is_empty() {
                        self.custom.map = map;
                    }
                    self.custom.movement = prod_id.clone();
                    self.custom.character = prod_id;
                    self.custom.model = def_model;
                    self.custom.skin = def_skin;
                    self.custom.weapons = "native".to_string();
                    self.custom.enemies = "native".to_string();
                    self.custom.mode = eng_mode.to_string();
                    self.custom.rules = eng_rules.to_string();
                    self.custom.skill = self.native_skill.clone();
                    self.custom.grapple = if matches!(eng_rules, "ctf" | "threewave" | "lmctf") {
                        "enabled".to_string()
                    } else {
                        "disabled".to_string()
                    };
                    self.dropdown = None;
                    self.status.clear();
                    self.controller.open_menu(MENU_SESSION);
                }
                return;
            }
            "ui:startup:horde" => {
                self.status.clear();
                self.horde_page = 0;
                if !self
                    .presets
                    .iter()
                    .any(|p| p.family == self.horde_family && p.rules == "horde")
                {
                    if let Some(first_fam) = [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
                        .into_iter()
                        .find(|&f| {
                            self.presets
                                .iter()
                                .any(|p| p.family == f && p.rules == "horde")
                        })
                    {
                        self.horde_family = first_fam;
                    }
                }
                self.controller.open_menu(MENU_HORDE);
                return;
            }
            "ui:startup:multiplayer" => {
                self.status.clear();
                self.mp_page = 0;
                if !self.presets.iter().any(|p| {
                    p.family == self.mp_family && (p.mode == "deathmatch" || p.mode == "coop")
                }) {
                    if let Some(first_fam) = [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
                        .into_iter()
                        .find(|&f| {
                            self.presets.iter().any(|p| {
                                p.family == f && (p.mode == "deathmatch" || p.mode == "coop")
                            })
                        })
                    {
                        self.mp_family = first_fam;
                    }
                }
                self.controller.open_menu(MENU_MULTIPLAYER);
                return;
            }
            "ui:startup:load" => {
                self.status.clear();
                self.save_page = 0;
                self.refresh_saves(ctx.user_root.as_deref());
                self.controller.open_menu(MENU_LOAD);
                return;
            }
            "ui:startup:options" => {
                self.status.clear();
                self.controller.open_menu(MENU_OPTIONS);
                return;
            }
            "ui:startup:library" => {
                self.status.clear();
                self.controller.open_menu(MENU_LIBRARY);
                return;
            }
            "ui:startup:quit" => {
                out.push(MenuEffect::QuitApp);
                return;
            }
            "ui:startup:custom" => {
                self.status.clear();
                self.dropdown = None;
                self.controller.open_menu(MENU_SESSION);
                return;
            }
            "ui:startup:display" => {
                self.controller.open_menu(MENU_SETTINGS_DISPLAY);
                return;
            }
            "ui:startup:sound" => {
                self.controller.open_menu(MENU_SOUND);
                return;
            }
            "ui:startup:controls" => {
                self.controller.open_menu(MENU_SETTINGS_INPUT);
                return;
            }
            "ui:startup:accessibility" => {
                self.controller.open_menu(MENU_SETTINGS_ACCESSIBILITY);
                return;
            }
            "ui:startup:all-options" => {
                self.controller.open_menu(MENU_SETTINGS_ROOT);
                return;
            }
            "ui:startup:llm" | "ui:settings:llm" => {
                self.controller.open_menu(MENU_SETTINGS_LLM);
                if self.settings.llm_configured
                    && self.llm_view.models.is_empty()
                    && !self.llm_view.catalog_loading
                {
                    self.llm_view.catalog_loading = true;
                    out.push(MenuEffect::LlmRefreshModels);
                }
                return;
            }
            "ui:audio:music-pause" => {
                out.push(MenuEffect::MusicTogglePause);
                return;
            }
            "ui:audio:music-next" => {
                // Switching to next track clears any single-track lock so skip works immediately.
                self.settings.music_selected_track = "auto".to_string();
                out.push(MenuEffect::MusicNextTrack);
                return;
            }
            "ui:startup:bindings" => {
                self.controller.open_menu(MENU_BINDINGS);
                return;
            }
            "ui:startup:gyro" => {
                self.controller.open_menu(MENU_SETTINGS_GYRO);
                return;
            }
            "ui:startup:hosting" => {
                self.status.clear();
                self.controller.open_menu(MENU_HOSTING);
                return;
            }
            "ui:startup:mods" => {
                self.refresh_mods();
                self.controller.open_menu(MENU_MODS);
                return;
            }
            "ui:startup:browse" => {
                self.controller.open_menu(MENU_SERVERS);
                return;
            }
            "ui:startup:local-lobby" => {
                self.controller.open_menu(MENU_LOCAL_LOBBY);
                return;
            }
            "ui:startup:preview-done" => {
                self.dropdown = None;
                self.builder_preview_focus_armed = false;
                return;
            }
            "ui:startup:stage-back" => {
                self.retreat_dropdown_stage();
                return;
            }
            "ui:startup:play" => {
                self.dropdown = None;
                self.builder_preview_focus_armed = false;
                let port = self.host_port.parse::<i64>().unwrap_or(26000);
                let title = self
                    .find_product(&self.custom.product)
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| self.custom.product.clone());
                let skill = self.custom.skill.parse::<i32>().unwrap_or(1);
                let weapon_prod = if self.custom.weapons == "native" {
                    self.custom.product.clone()
                } else {
                    self.custom.weapons.clone()
                };
                let enemy_prod = match self.custom.enemies.as_str() {
                    "native" => Some(self.resolve_native_enemy_product(&self.custom.map_product)),
                    "map" => Some(self.custom.map_product.clone()),
                    "custom" => Some(match self.monster_source.as_str() {
                        "native" => self.resolve_native_enemy_product(&self.custom.map_product),
                        "map" => self.custom.map_product.clone(),
                        other => other.to_string(),
                    }),
                    other => Some(other.to_string()),
                };
                // Exact TS `StartupSelectionModel.options`: PvP rules imply deathmatch.
                let eff_mode = if is_deathmatch_rules(&self.custom.rules) {
                    "deathmatch".to_string()
                } else {
                    self.custom.mode.clone()
                };
                let grapple = self.custom.grapple != "disabled" && self.custom.grapple != "off";
                let seats = self.custom.seats.parse::<usize>().unwrap_or(1).clamp(1, 4);
                out.push(MenuEffect::LaunchGame {
                    product: self.custom.product.clone(),
                    weapons_product: Some(weapon_prod),
                    map_product: Some(self.custom.map_product.clone()),
                    enemy_product: enemy_prod,
                    monster_overrides: self.monster_overrides.clone(),
                    character_product: Some(self.custom.character.clone()),
                    character_model: Some(self.custom.model.clone()),
                    movement_spec: Some(self.custom.movement.clone()),
                    map: self.custom.map.clone(),
                    mode: eff_mode,
                    rules: self.custom.rules.clone(),
                    skill,
                    grapple,
                    seats,
                    title,
                    hosting_kind: self.host_kind.clone(),
                    hosting_port: port,
                });
                return;
            }
            "ui:startup:play-preset" => {
                if let Some(preset) = self
                    .native_preset_id
                    .as_deref()
                    .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
                    .cloned()
                {
                    let launch_product = preset.product_id.clone();
                    let (mode, rules) = launch_mode_to_engine_mode_rules(&self.native_launch_mode);
                    let map = self
                        .native_arena
                        .clone()
                        .or_else(|| {
                            self.default_map_for_launch(&launch_product, &self.native_launch_mode)
                        })
                        .unwrap_or_default();
                    let skill = self.native_skill.parse::<i32>().unwrap_or(1);
                    let grapple = matches!(rules, "ctf" | "threewave" | "lmctf");
                    let title = if self.native_launch_mode == "campaign" {
                        preset.label
                    } else {
                        let mode_lbl = launch_mode_label(&self.native_launch_mode);
                        if preset.label.contains(" — ") {
                            preset.label
                        } else {
                            format!("{} — {mode_lbl}", preset.label)
                        }
                    };
                    out.push(MenuEffect::LaunchGame {
                        product: launch_product.clone(),
                        weapons_product: None,
                        map_product: Some(launch_product.clone()),
                        enemy_product: Some(launch_product),
                        monster_overrides: HashMap::new(),
                        character_product: None,
                        character_model: None,
                        movement_spec: None,
                        map,
                        mode: mode.into(),
                        rules: rules.into(),
                        skill,
                        grapple,
                        seats: 1,
                        title,
                        hosting_kind: "offline".into(),
                        hosting_port: 26000,
                    });
                }
                return;
            }
            "ui:startup:campaign-page" => {
                let has_toggle = self.native_pack_has_edition_toggle();
                let per_page = 8 - usize::from(has_toggle);
                let packs = self.native_pack_presets();
                let pages = packs.len().div_ceil(per_page).max(1);
                self.campaign_page = (self.campaign_page + 1) % pages;
                return;
            }
            "ui:startup:horde-page" => {
                let per_page = 8 - (1 + usize::from(self.horde_family != GameFamily::Q3));
                let pages = self.horde_presets().len().div_ceil(per_page).max(1);
                self.horde_page = (self.horde_page + 1) % pages;
                return;
            }
            "ui:startup:mp-page" => {
                let max_without_pager = 8 - (1 + usize::from(self.mp_family != GameFamily::Q3));
                let total = self.multiplayer_presets().len();
                let per_page = if total > max_without_pager {
                    max_without_pager - 1
                } else {
                    max_without_pager
                };
                let pages = total.div_ceil(per_page.max(1)).max(1);
                self.mp_page = (self.mp_page + 1) % pages;
                return;
            }
            "ui:startup:edition-classic" | "ui:startup:edition-rerelease" => {
                let target_ed = if id.ends_with("classic") {
                    "classic"
                } else {
                    "rerelease"
                };
                if active_menu == MENU_NATIVE_CAMPAIGN {
                    self.native_edition = target_ed.into();
                    self.campaign_page = 0;
                } else if active_menu == MENU_HORDE {
                    self.native_edition = target_ed.into();
                    self.horde_page = 0;
                } else if active_menu == MENU_MULTIPLAYER {
                    self.native_edition = target_ed.into();
                    self.mp_page = 0;
                } else if let Some(stage) = self.dropdown.as_ref().map(|d| d.stage.clone()) {
                    if let Some(dd) = self.dropdown.as_mut() {
                        dd.edition = Some(target_ed.into());
                        dd.scroll = 0;
                    }
                    // Also switch the active row's selected product to its Classic/Rerelease
                    // counterpart so clicking Classic/Rerelease immediately selects that edition!
                    let replacement = self
                        .custom_rows()
                        .into_iter()
                        .find(|r| r.id == stage)
                        .and_then(|row| {
                            let cur = row.choices.iter().find(|c| c.id == row.value)?;
                            let k = variant_key(cur);
                            row.choices
                                .iter()
                                .find(|c| {
                                    variant_key(c) == k
                                        && c.edition.as_deref() == Some(target_ed)
                                        && c.unavailable.is_none()
                                })
                                .map(|c| c.id.clone())
                        });
                    if let Some(new_id) = replacement {
                        self.apply_custom_choice(&stage, &new_id);
                    }
                }
                return;
            }
            "ui:startup:host-apply" => {
                if self.host_kind != "offline" {
                    match self.host_port.trim().parse::<u16>() {
                        Ok(p) if p > 0 => {
                            self.host_port = p.to_string();
                            self.status.clear();
                            self.controller.close_menu();
                        }
                        _ => {
                            self.status = "Port must be between 1 and 65535.".into();
                        }
                    }
                } else {
                    self.status.clear();
                    self.controller.close_menu();
                }
                return;
            }
            "ui:startup:environment" => {
                self.select_field = "environment".into();
                self.controller.open_menu(MENU_SELECT);
                return;
            }
            "ui:startup:doppler" => {
                self.select_field = "doppler".into();
                self.controller.open_menu(MENU_SELECT);
                return;
            }
            "ui:startup:older-saves" => {
                let pages = self.saves.len().div_ceil(5).max(1);
                self.save_page = (self.save_page + 1) % pages;
                return;
            }
            "ui:startup:refresh-saves" => {
                self.refresh_saves(ctx.user_root.as_deref());
                return;
            }
            "ui:startup:server-query" => {
                self.browser.query_current();
                return;
            }
            "ui:startup:server-lan" => {
                self.browser.scan_lan();
                return;
            }
            "ui:startup:server-favorite" => {
                self.browser.toggle_favorite();
                return;
            }
            "ui:startup:server-sort-filter" => {
                self.controller.open_menu(MENU_SERVER_FILTERS);
                return;
            }
            "ui:startup:server-page" => {
                let pages = self.browser.filtered_rows().len().div_ceil(3).max(1);
                self.browser.page = (self.browser.page + 1) % pages;
                return;
            }
            "ui:startup:server-favorites" => {
                self.browser.favorites_only = !self.browser.favorites_only;
                self.browser.page = 0;
                return;
            }
            "ui:startup:server-connect" => {
                let remote = self
                    .browser
                    .selected
                    .clone()
                    .unwrap_or_else(|| self.browser.current_address());
                out.push(MenuEffect::ConnectServer {
                    protocol: self.browser.protocol.clone(),
                    remote,
                });
                return;
            }
            "ui:startup:server-details" => {
                self.browser.details_page = 0;
                self.controller.open_menu(MENU_SERVER_DETAILS);
                return;
            }
            "ui:startup:server-discover" => {
                let m = self.browser.current_master();
                if m.trim().is_empty() {
                    self.browser.status =
                        "Enter a master address or HTTP server list first.".into();
                } else {
                    self.browser.status = format!("Querying master {m}...");
                }
                return;
            }
            "ui:startup:server-detail-page" => {
                self.browser.details_page = self.browser.details_page.wrapping_add(1);
                return;
            }
            // Display buttons
            "ui:display:gamma-reset" => {
                self.settings.gamma = 1.0;
                out.push(MenuEffect::ApplyDisplayGamma(1.0));
                out.push(MenuEffect::PersistSettings);
                return;
            }
            "ui:display:apply-custom-size" => {
                if let (Ok(w), Ok(h)) = (
                    self.settings.custom_width.trim().parse::<usize>(),
                    self.settings.custom_height.trim().parse::<usize>(),
                ) {
                    if (320..=8192).contains(&w) && (200..=8192).contains(&h) {
                        out.push(MenuEffect::ApplyWindowSize(w, h));
                    } else {
                        self.status = "Window size must be 320-8192 x 200-8192.".into();
                    }
                }
                return;
            }
            "ui:display:apply-renderer" => {
                out.push(MenuEffect::ApplyRenderer(
                    self.settings.renderer_draft.clone(),
                ));
                return;
            }
            "ui:a11y:reset" => {
                self.settings.appearance = UiAppearance::default();
                self.settings.console_scale = "0".into();
                out.push(MenuEffect::PersistSettings);
                return;
            }
            "ui:settings:reset" => {
                self.controller.open_menu(MENU_SETTINGS_RESET);
                return;
            }
            "ui:settings:reset-apply" => {
                self.settings = AllSettings::default();
                out.push(MenuEffect::ApplyDisplayGamma(self.settings.gamma));
                out.push(MenuEffect::ApplyAudioEffectsVolume(
                    self.settings.effects_volume,
                ));
                out.push(MenuEffect::ApplyAudioMusicVolume(
                    self.settings.music_volume,
                ));
                out.push(MenuEffect::ApplyPlayerSettings);
                out.push(MenuEffect::PersistSettings);
                self.controller.close_menu();
                return;
            }
            // Bindings buttons
            "ui:bindings:add" => {
                let rows = self.binding_rows();
                let sel = self.bindings_selected.as_deref();
                if let Some((_, aid, _, _)) = sel
                    .and_then(|s| rows.iter().find(|r| r.0 == s))
                    .or_else(|| rows.first())
                {
                    self.bindings_capture_target = Some((aid.clone(), None));
                    self.controller.begin_binding_capture();
                }
                return;
            }
            "ui:bindings:remove" => {
                let rows = self.binding_rows();
                let sel = self.bindings_selected.as_deref();
                if let Some((_, _, _, Some(key))) = sel
                    .and_then(|s| rows.iter().find(|r| r.0 == s))
                    .or_else(|| rows.first())
                {
                    self.settings.unbind_key(key);
                    out.push(MenuEffect::PersistSettings);
                }
                return;
            }
            "ui:bindings:clear" => {
                let rows = self.binding_rows();
                let sel = self.bindings_selected.as_deref();
                if let Some((_, aid, _, _)) = sel
                    .and_then(|s| rows.iter().find(|r| r.0 == s))
                    .or_else(|| rows.first())
                {
                    self.settings.clear_action(aid);
                    out.push(MenuEffect::PersistSettings);
                }
                return;
            }
            "ui:bindings:reset" => {
                self.controller.open_menu(MENU_BINDINGS_RESET);
                return;
            }
            "ui:bindings:restore" => {
                self.settings.reset_bindings();
                self.bindings_selected = None;
                out.push(MenuEffect::PersistSettings);
                self.controller.close_menu();
                return;
            }
            "ui:bindings:replace" => {
                if let Some(c) = self.bindings_conflict.take() {
                    if let Some(old) = c.old_key {
                        self.settings.unbind_key(&old);
                    }
                    self.settings.bind_key(&c.action_id, &c.new_key);
                    self.bindings_selected = Some(format!("{}:{}", c.action_id, c.new_key));
                    out.push(MenuEffect::PersistSettings);
                }
                self.controller.close_menu();
                return;
            }
            // LLM buttons
            "ui:llm:model" => {
                self.llm_view.model_page = 0;
                self.controller.open_menu(MENU_SETTINGS_LLM_MODELS);
                return;
            }
            "ui:llm:models-page" => {
                let total = if !self.llm_view.models.is_empty() {
                    self.llm_view.models.len()
                } else {
                    crate::llm_host::fallback_models_for_provider(&self.settings.llm_provider).len()
                };
                let pages = total.div_ceil(9).max(1);
                self.llm_view.model_page = (self.llm_view.model_page + 1) % pages;
                return;
            }
            "ui:llm:signin" => {
                self.llm_view.signin_pending = true;
                self.settings.llm_status = "Waiting for browser sign-in...".into();
                out.push(MenuEffect::LlmSignIn);
                return;
            }
            "ui:llm:cancel-signin" => {
                self.llm_view.signin_pending = false;
                self.settings.llm_status = "Sign-in canceled".into();
                out.push(MenuEffect::LlmCancelSignIn);
                return;
            }
            "ui:llm:signout" | "ui:llm:remove-key" => {
                self.settings.llm_api_key.clear();
                self.settings.llm_configured = false;
                self.settings.llm_status = "Credential removed.".into();
                out.push(MenuEffect::LlmSignOut);
                return;
            }
            "ui:llm:refresh" => {
                self.llm_view.catalog_loading = true;
                self.settings.llm_status = "Loading models... Settings can still be saved.".into();
                out.push(MenuEffect::LlmRefreshModels);
                return;
            }
            "ui:llm:save" => {
                if !self.settings.llm_api_key.trim().is_empty() {
                    self.settings.llm_configured = true;
                }
                self.settings.llm_status = "Saved".into();
                out.push(MenuEffect::LlmSaveSettings);
                out.push(MenuEffect::PersistSettings);
                return;
            }
            // Library buttons
            "ui:library:open" => {
                if let Some(sel) = self.library_selected.get(active_menu).cloned() {
                    self.activate_library_item(active_menu, &sel, out);
                }
                return;
            }
            "ui:library:refresh" => {
                self.refresh_library(active_menu, ctx.user_root.as_deref());
                return;
            }
            "ui:library:create" => {
                if let Some(name) = self.library_create_name.get(active_menu).cloned() {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        let subdir = if active_menu == MENU_LIB_CONFIGS {
                            "configs"
                        } else {
                            "server-profiles"
                        };
                        let ext = if active_menu == MENU_LIB_CONFIGS {
                            "cfg"
                        } else {
                            "json"
                        };
                        let dir = AllSettings::data_dir(ctx.user_root.as_deref()).join(subdir);
                        let _ = std::fs::create_dir_all(&dir);
                        let file = dir.join(format!("{trimmed}.{ext}"));
                        let body = if ext == "json" {
                            b"{\n  \"name\": \"Quake Anthology Server\"\n}\n".as_slice()
                        } else {
                            b"// Quake Anthology config\n".as_slice()
                        };
                        if std::fs::write(&file, body).is_ok() {
                            self.library_status
                                .insert(active_menu.to_string(), format!("Saved {trimmed}.{ext}"));
                            self.library_create_name
                                .insert(active_menu.to_string(), String::new());
                            self.refresh_library(active_menu, ctx.user_root.as_deref());
                        }
                    }
                }
                return;
            }
            // Mods buttons
            "ui:mods:toggle" => {
                if let Some(sel) = self.mods_selected.clone() {
                    self.toggle_mod(&sel);
                }
                return;
            }
            "ui:mods:refresh" => {
                self.refresh_mods();
                self.mods_status = "Refreshed mods.".into();
                return;
            }
            // Local lobby buttons
            "ui:lobby:host" => {
                let entry = LocalLobbyEntry {
                    id: "local-1".into(),
                    name: self.lobby_name.clone(),
                    capacity: self.lobby_capacity,
                    ready: false,
                    seats: self.custom.seats.parse().unwrap_or(1),
                };
                self.lobby_status = format!(
                    "Lobby '{}' [{}] created ({} / {} seats).",
                    entry.name, entry.id, entry.seats, entry.capacity
                );
                self.active_lobby = Some(entry);
                return;
            }
            "ui:lobby:ready" => {
                if let Some(l) = self.active_lobby.as_mut() {
                    l.ready = !l.ready;
                }
                return;
            }
            "ui:lobby:start" => {
                self.settings.audio_environment = self.custom.environment.clone();
                self.settings.audio_doppler = self.custom.doppler.clone();
                let port = self.host_port.parse::<i64>().unwrap_or(26000);
                let title = self
                    .find_product(&self.custom.product)
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| self.custom.product.clone());
                let weapons_prod = if self.custom.weapons == "native" {
                    self.custom.product.clone()
                } else {
                    self.custom.weapons.clone()
                };
                let enemy_prod = match self.custom.enemies.as_str() {
                    "native" => Some(self.resolve_native_enemy_product(&self.custom.map_product)),
                    "map" => Some(self.custom.map_product.clone()),
                    "custom" => Some(match self.monster_source.as_str() {
                        "native" => self.resolve_native_enemy_product(&self.custom.map_product),
                        "map" => self.custom.map_product.clone(),
                        other => other.to_string(),
                    }),
                    other => Some(other.to_string()),
                };
                let char_prod = if self.custom.character == "native" {
                    None
                } else {
                    Some(self.custom.character.clone())
                };
                let char_model = if self.custom.model == "native" {
                    None
                } else {
                    Some(self.custom.model.clone())
                };
                let movement_spec = if self.custom.movement == "native" {
                    None
                } else {
                    Some(self.custom.movement.clone())
                };
                let launch_mode = if is_deathmatch_rules(&self.custom.rules) {
                    "deathmatch".to_string()
                } else {
                    self.custom.mode.clone()
                };
                let grapple = self.custom.grapple != "disabled" && self.custom.grapple != "off";
                let seats = self.custom.seats.parse::<usize>().unwrap_or(1).clamp(1, 4);
                out.push(MenuEffect::LaunchGame {
                    product: self.custom.product.clone(),
                    weapons_product: Some(weapons_prod),
                    map_product: Some(self.custom.map_product.clone()),
                    enemy_product: enemy_prod,
                    monster_overrides: self.monster_overrides.clone(),
                    character_product: char_prod,
                    character_model: char_model,
                    movement_spec,
                    map: self.custom.map.clone(),
                    mode: launch_mode,
                    rules: self.custom.rules.clone(),
                    skill: self.custom.skill.parse().unwrap_or(1),
                    grapple,
                    seats,
                    title,
                    hosting_kind: "unified-server".into(),
                    hosting_port: port,
                });
                return;
            }
            "ui:lobby:leave" => {
                self.active_lobby = None;
                self.lobby_status = "Lobby closed.".into();
                return;
            }
            // In-game Pause / Death / Saves / Match buttons
            "ui:application:resume" => {
                self.controller.close_all();
                out.push(MenuEffect::ResumeGame);
                return;
            }
            "ui:application:save" => {
                self.save_page = 0;
                self.save_message.clear();
                self.refresh_saves(ctx.user_root.as_deref());
                self.controller.open_menu(MENU_SAVES_SAVE);
                return;
            }
            "ui:application:load" | "ui:death:load" => {
                self.save_page = 0;
                self.save_message.clear();
                self.refresh_saves(ctx.user_root.as_deref());
                self.controller.open_menu(MENU_SAVES_LOAD);
                return;
            }
            "ui:application:settings" => {
                self.controller.open_menu(MENU_SETTINGS_ROOT);
                return;
            }
            "ui:application:console" => {
                self.controller.close_all();
                out.push(MenuEffect::OpenConsole);
                return;
            }
            "ui:application:progress" => {
                self.controller.open_menu(MENU_ARENA_PROGRESS);
                return;
            }
            "ui:application:match" => {
                self.controller.open_menu(MENU_MATCH);
                return;
            }
            "ui:application:quit" | "ui:death:quit" => {
                out.push(MenuEffect::EndGame);
                return;
            }
            "ui:death:restart" | "ui:match:restart" => {
                self.controller.close_all();
                out.push(MenuEffect::RestartLevel);
                return;
            }
            "ui:match:next" => {
                self.controller.close_all();
                out.push(MenuEffect::RunConsoleCommand("map q3dm1".into()));
                return;
            }
            "ui:saves:new" => {
                self.save_overwrite_id = None;
                let mut idx = 1usize;
                while self
                    .saves
                    .iter()
                    .any(|s| s.label == format!("Save {:03}", idx))
                {
                    idx += 1;
                }
                self.save_draft_name = format!("Save {:03}", idx);
                self.controller.open_menu(MENU_SAVES_NAME);
                return;
            }
            "ui:saves:write" | "ui:saves:overwrite" => {
                out.push(MenuEffect::SaveGame {
                    slot_name: self.save_draft_name.clone(),
                    overwrite_id: self.save_overwrite_id.take(),
                });
                self.save_message = "Game saved.".into();
                self.controller.close_menu();
                return;
            }
            "ui:saves:refresh" => {
                self.refresh_saves(ctx.user_root.as_deref());
                return;
            }
            "ui:saves:previous" => {
                let pages = self.saves.len().div_ceil(5).max(1);
                self.save_page = (self.save_page + pages - 1) % pages;
                return;
            }
            "ui:saves:next" => {
                let pages = self.saves.len().div_ceil(5).max(1);
                self.save_page = (self.save_page + 1) % pages;
                return;
            }
            "ui:arena:page" => {
                let arena_prod = self
                    .native_preset_id
                    .as_deref()
                    .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
                    .map(|p| p.product_id.as_str())
                    .unwrap_or("q3-baseq3");
                let arenas_len = self
                    .find_product(arena_prod)
                    .map(|p| p.maps.len())
                    .unwrap_or(1);
                let pages = arenas_len.div_ceil(7).max(1);
                self.arena_page = (self.arena_page + 1) % pages;
                return;
            }
            _ => {}
        }

        // Prefix-dispatched buttons
        if let Some(fam) = id.strip_prefix("ui:startup:game:") {
            if fam == "addons" {
                self.native_show_addons = true;
            } else {
                self.native_show_addons = false;
                self.native_family = match fam {
                    "q2" => GameFamily::Q2,
                    "q3" => GameFamily::Q3,
                    _ => GameFamily::Q1,
                };
            }
            self.campaign_page = 0;
            self.status.clear();
            self.controller.open_menu(MENU_NATIVE_CAMPAIGN);
            return;
        }
        if let Some(fam) = id.strip_prefix("ui:startup:horde-family:") {
            self.horde_family = match fam {
                "q2" => GameFamily::Q2,
                "q3" => GameFamily::Q3,
                _ => GameFamily::Q1,
            };
            self.horde_page = 0;
            self.status.clear();
            return;
        }
        if let Some(fam) = id.strip_prefix("ui:startup:mp-family:") {
            self.mp_family = match fam {
                "q2" => GameFamily::Q2,
                "q3" => GameFamily::Q3,
                _ => GameFamily::Q1,
            };
            self.mp_page = 0;
            self.status.clear();
            return;
        }
        if let Some(pid) = id.strip_prefix("ui:startup:preset:") {
            if let Some(preset) = self.presets.iter().find(|p| p.id == pid).cloned() {
                self.native_preset_id = Some(preset.id.clone());
                self.native_skill = preset.default_skill.clone();
                let initial_mode = if preset.id != preset.product_id {
                    // Explicit mode preset (e.g. `:horde`, `:dm`, `:coop`, `:ctf`)
                    preset_to_launch_mode(&preset)
                } else if let Some(pref) = self.preferred_launch_mode.as_deref() {
                    pref.to_string()
                } else {
                    preset_to_launch_mode(&preset)
                };
                self.native_launch_mode = initial_mode.clone();
                self.native_arena = self.default_map_for_launch(&preset.product_id, &initial_mode);
                self.status.clear();
                self.controller.open_menu(MENU_NATIVE_DIFFICULTY);
            }
            return;
        }
        if let Some(map) = id.strip_prefix("ui:arena:map:") {
            self.native_arena = Some(map.to_string());
            self.controller.close_menu();
            if self.controller.active_menu() != Some(MENU_NATIVE_DIFFICULTY) {
                self.controller.open_menu(MENU_NATIVE_DIFFICULTY);
            }
            return;
        }
        if let Some(diff) = id.strip_prefix("ui:startup:difficulty:") {
            self.native_skill = diff.to_string();
            return;
        }
        if let Some(slug) = id.strip_prefix("ui:startup:library:") {
            let target = format!("menu:library:{slug}");
            self.refresh_library(&target, ctx.user_root.as_deref());
            self.controller.open_menu(target);
            return;
        }
        if let Some(save_id) = id.strip_prefix("ui:startup:save:") {
            out.push(MenuEffect::LoadSave {
                slot_id: save_id.to_string(),
            });
            return;
        }
        if let Some(save_id) = id.strip_prefix("ui:saves:slot:") {
            if active_menu == MENU_SAVES_SAVE {
                self.save_overwrite_id = Some(save_id.to_string());
                self.save_draft_name = self
                    .saves
                    .iter()
                    .find(|s| s.id == save_id)
                    .map(|s| s.label.clone())
                    .unwrap_or_else(|| save_id.to_string());
                self.controller.open_menu(MENU_SAVES_OVERWRITE);
            } else {
                out.push(MenuEffect::LoadSave {
                    slot_id: save_id.to_string(),
                });
            }
            return;
        }
        if let Some(addr) = id.strip_prefix("ui:startup:server:") {
            self.browser.selected = Some(addr.to_string());
            return;
        }
        if let Some(cat) = id.strip_prefix("ui:settings:category:") {
            self.controller.open_menu(format!("menu:settings:{cat}:0"));
            return;
        }
        if let Some(rest) = id.strip_prefix("ui:settings:group:") {
            self.controller.open_menu(format!("menu:settings:{rest}"));
            return;
        }
        if let Some(model) = id.strip_prefix("ui:llm:pick-model:") {
            self.settings.llm_model = model.to_string();
            self.controller.close_menu();
            return;
        }
        // Custom Game builder picker fields & dropdown actions
        if let Some(group) = id.strip_prefix("ui:startup:group:") {
            if let Some(dd) = self.dropdown.as_mut() {
                if let Some(pos) = dd.collapsed.iter().position(|g| g == group) {
                    dd.collapsed.remove(pos);
                } else {
                    dd.collapsed.push(group.to_string());
                }
            }
            return;
        }
        if let Some(choice_id) = id.strip_prefix("ui:startup:choice:") {
            if active_menu == MENU_SESSION {
                if let Some(dd) = self.dropdown.clone() {
                    let appearance = is_character_appearance_stage(&dd.stage);
                    let was_selected = self
                        .custom_rows()
                        .iter()
                        .find(|r| r.id == dd.stage)
                        .is_some_and(|r| r.value == choice_id);
                    self.apply_custom_choice(&dd.stage, choice_id);
                    self.status.clear();
                    if dd.stage == "enemies" && choice_id == "custom" {
                        self.dropdown = None;
                        self.controller.open_menu(MENU_ROSTER);
                    } else if !self.advance_dropdown_stage() && (!appearance || was_selected) {
                        self.dropdown = None;
                        self.builder_preview_focus_armed = false;
                    }
                }
            } else if active_menu == MENU_SELECT {
                self.apply_custom_choice(&self.select_field.clone(), choice_id);
                self.controller.close_menu();
            }
            return;
        }
        if active_menu == MENU_SESSION {
            if let Some(field) = id.strip_prefix("ui:startup:") {
                if matches!(
                    field,
                    "product"
                        | "mapProduct"
                        | "map"
                        | "enemies"
                        | "character"
                        | "movement"
                        | "weapons"
                        | "rules"
                        | "grappleStyle"
                ) {
                    if self.dropdown.as_ref().is_some_and(|d| d.field == field) {
                        self.dropdown = None;
                        self.builder_preview_focus_armed = false;
                    } else {
                        self.open_builder_dropdown(field);
                    }
                }
            }
        }
    }

    fn handle_toggle(&mut self, id: &str, checked: bool, out: &mut Vec<MenuEffect>) {
        match id {
            "ui:display:fullscreen" => {
                self.settings.borderless_fullscreen = checked;
                out.push(MenuEffect::ApplyFullscreen(checked));
            }
            "ui:display:vsync" => {
                self.settings.vsync = checked;
                out.push(MenuEffect::ApplyVsync(checked));
            }
            "ui:display:render-worker" => self.settings.render_worker = checked,
            "ui:audio:geometry" => self.settings.geometry_acoustics = checked,
            "ui:audio:spatial-hrtf" => {
                self.settings.spatial_hrtf = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:audio:efx-reverb" => {
                self.settings.efx_reverb = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:audio:shuffle" => {
                self.settings.music_shuffle = checked;
                self.settings.music_playback_mode = if checked {
                    "shuffle".to_string()
                } else {
                    "map".to_string()
                };
            }
            "ui:audio:pause-on-menu" => {
                self.settings.pause_music_on_menu = checked;
            }
            "ui:input:invert-mouse" => {
                self.settings.invert_mouse = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:input:mouse-smooth" => self.settings.mouse_smoothing = checked,
            "ui:input:always-run" => {
                self.settings.always_run = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:input:look-spring" => self.settings.look_spring = checked,
            "ui:input:look-strafe" => self.settings.look_strafe = checked,
            "ui:input:free-look" => self.settings.free_look = checked,
            "ui:gp:vibration" => self.settings.controller_vibration = checked,
            "ui:gp:invert" => self.settings.invert_controller = checked,
            "ui:gp:swap-sticks" => self.settings.swap_sticks = checked,
            "ui:joy:enabled" => self.settings.joystick_enabled = checked,
            "ui:midi:enabled" => self.settings.midi_enabled = checked,
            "ui:a11y:high-contrast" => self.settings.appearance.high_contrast = checked,
            "ui:a11y:reduced-flashes" => self.settings.appearance.reduced_flashes = checked,
            "ui:a11y:captions" => {
                self.settings.appearance.captions = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:crosshair" => {
                self.settings.appearance.crosshair = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:msaa" => {
                self.settings.msaa = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:bloom" => {
                self.settings.bloom = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:smooth-anim" => {
                self.settings.smooth_anim = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:dynamic-shadows" => {
                self.settings.dynamic_shadows = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:profiler" => {
                self.settings.profiler_overlay = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:draw-gun" => {
                self.settings.draw_gun = checked;
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:replace-skins" => self.settings.replace_model_skins = checked,
            "ui:video:replace-sprites" => self.settings.replace_sprites = checked,
            "ui:video:replace-walls" => self.settings.replace_wall_textures = checked,
            "ui:video:replace-pics" => self.settings.replace_pictures = checked,
            "ui:video:replace-sky" => self.settings.replace_sky = checked,
            "ui:video:q1-enhanced" => self.settings.q1_enhanced_models = checked,
            "ui:video:q2-md5-load" => self.settings.q2_md5_load = checked,
            "ui:video:q2-md5-use" => self.settings.q2_md5_use = checked,
            "ui:video:simple-items" => self.settings.simple_items = checked,
            "ui:video:wall-marks" => self.settings.wall_marks = checked,
            "ui:video:target-names" => self.settings.target_names = checked,
            "ui:startup:server-hide-empty" => {
                self.browser.hide_empty = checked;
                self.browser.page = 0;
                return;
            }
            "ui:startup:server-hide-full" => {
                self.browser.hide_full = checked;
                self.browser.page = 0;
                return;
            }
            _ => return,
        }
        out.push(MenuEffect::PersistSettings);
    }

    fn handle_slider(&mut self, id: &str, value: f64, out: &mut Vec<MenuEffect>) {
        match id {
            "ui:display:gamma" => {
                self.settings.gamma = value.clamp(0.5, 3.0);
                out.push(MenuEffect::ApplyDisplayGamma(self.settings.gamma));
            }
            "ui:audio:effects" => {
                self.settings.effects_volume = value.clamp(0.0, 1.0);
                out.push(MenuEffect::ApplyAudioEffectsVolume(
                    self.settings.effects_volume,
                ));
            }
            "ui:audio:music" => {
                self.settings.music_volume = value.clamp(0.0, 1.0);
                out.push(MenuEffect::ApplyAudioMusicVolume(
                    self.settings.music_volume,
                ));
            }
            "ui:input:sensitivity" => {
                self.settings.sensitivity = value.clamp(0.1, 20.0);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:input:yaw" => self.settings.yaw_percent = value.clamp(0.0, 200.0),
            "ui:input:pitch" => self.settings.pitch_percent = value.clamp(0.0, 200.0),
            "ui:input:mouse-accel" => self.settings.mouse_acceleration = value.clamp(0.0, 2.0),
            "ui:video:fov" => {
                self.settings.fov = value.clamp(60.0, 130.0);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:hud-scale" => {
                self.settings.appearance.hud_scale = (value as f32).clamp(0.5, 1.5)
            }
            "ui:a11y:text-scale" => {
                self.settings.appearance.text_scale = (value as f32).clamp(0.75, 2.0)
            }
            "ui:a11y:menu-scale" => {
                self.settings.appearance.menu_scale = (value as f32).clamp(0.75, 1.0)
            }
            "ui:a11y:crosshair-size" => {
                self.settings.appearance.crosshair_size = (value as f32).clamp(2.0, 32.0);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:view-bob" => {
                self.settings.view_bob = value.clamp(0.0, 1.5);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:screen-shake" => {
                self.settings.screen_shake = value.clamp(0.0, 1.5);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:gp:vibration-strength" => self.settings.controller_vibration_strength = value,
            "ui:gp:turn-speed" => self.settings.controller_turn_speed = value,
            "ui:gp:look-speed" => self.settings.controller_look_speed = value,
            "ui:gp:move-deadzone" => self.settings.move_deadzone = value,
            "ui:gp:look-deadzone" => self.settings.look_deadzone = value,
            "ui:gp:look-curve" => self.settings.look_curve = value,
            "ui:gp:trigger" => self.settings.trigger_threshold = value,
            "ui:gp:move-curve" => self.settings.move_curve = value,
            "ui:joy:threshold" => self.settings.joystick_threshold = value,
            "ui:midi:channel" => self.settings.midi_channel = value,
            "ui:lobby:capacity" => {
                self.lobby_capacity = (value.round() as usize).clamp(1, 64);
                return;
            }
            _ => return,
        }
        out.push(MenuEffect::PersistSettings);
    }

    fn handle_choice(&mut self, id: &str, value: &str, out: &mut Vec<MenuEffect>) {
        if let Some(field) = id.strip_prefix("ui:startup:") {
            match field {
                "seats" | "mode" | "skill" | "grapple" | "grenades" => {
                    self.apply_custom_choice(field, value);
                    return;
                }
                "balancePreset" => {
                    self.apply_custom_choice(field, value);
                    out.push(MenuEffect::ApplyPlayerSettings);
                    out.push(MenuEffect::PersistSettings);
                    return;
                }
                "host-kind" => {
                    self.host_kind = value.to_string();
                    return;
                }
                "host-q1-protocol" => {
                    self.host_q1_protocol = value.to_string();
                    return;
                }
                "server-protocol" => {
                    self.browser.protocol = value.to_string();
                    self.browser.selected = None;
                    self.browser.page = 0;
                    return;
                }
                "server-sort" => {
                    self.browser.sort_order = value.to_string();
                    self.browser.page = 0;
                    return;
                }
                "launch-mode" => {
                    self.native_launch_mode = value.to_string();
                    if let Some(prod_id) = self
                        .native_preset_id
                        .as_deref()
                        .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
                        .map(|p| p.product_id.clone())
                    {
                        self.native_arena = self.default_map_for_launch(&prod_id, value);
                    }
                    return;
                }
                "launch-map" => {
                    self.native_arena = Some(value.to_string());
                    return;
                }
                "launch-difficulty" => {
                    self.native_skill = value.to_string();
                    return;
                }
                "team:player" => {
                    self.team_arena_player = value.to_string();
                    return;
                }
                "team:opponent" => {
                    self.team_arena_opponent = value.to_string();
                    return;
                }
                _ => {}
            }
        }
        match id {
            "ui:display:resolution" => {
                if let Some((w, h)) = value.split_once('x') {
                    if let (Ok(wi), Ok(hi)) = (w.parse::<usize>(), h.parse::<usize>()) {
                        self.settings.custom_width = wi.to_string();
                        self.settings.custom_height = hi.to_string();
                        out.push(MenuEffect::ApplyWindowSize(wi, hi));
                    }
                }
                return;
            }
            "ui:display:renderer" => {
                self.settings.renderer_draft = value.to_string();
                return;
            }
            "ui:audio:device" => {
                self.settings.audio_device = value.to_string();
                out.push(MenuEffect::ApplyAudioOutput {
                    device: self.settings.audio_device.clone(),
                    sample_rate: self.settings.audio_sample_rate,
                    sample_bits: self.settings.audio_sample_bits,
                    channels: self.settings.audio_channels,
                });
            }
            "ui:audio:rate" => {
                if let Ok(r) = value.parse::<i64>() {
                    self.settings.audio_sample_rate = r;
                    out.push(MenuEffect::ApplyAudioOutput {
                        device: self.settings.audio_device.clone(),
                        sample_rate: self.settings.audio_sample_rate,
                        sample_bits: self.settings.audio_sample_bits,
                        channels: self.settings.audio_channels,
                    });
                }
            }
            "ui:audio:bits" => {
                if let Ok(b) = value.parse::<u8>() {
                    self.settings.audio_sample_bits = b;
                    out.push(MenuEffect::ApplyAudioOutput {
                        device: self.settings.audio_device.clone(),
                        sample_rate: self.settings.audio_sample_rate,
                        sample_bits: self.settings.audio_sample_bits,
                        channels: self.settings.audio_channels,
                    });
                }
            }
            "ui:audio:channels" => {
                if let Ok(c) = value.parse::<u8>() {
                    self.settings.audio_channels = c;
                    out.push(MenuEffect::ApplyAudioOutput {
                        device: self.settings.audio_device.clone(),
                        sample_rate: self.settings.audio_sample_rate,
                        sample_bits: self.settings.audio_sample_bits,
                        channels: self.settings.audio_channels,
                    });
                }
            }
            "ui:audio:playback-mode" => {
                self.settings.music_playback_mode = value.to_string();
                self.settings.music_shuffle = value == "shuffle";
                if value == "shuffle" || value == "map" {
                    self.settings.music_selected_track = "auto".to_string();
                }
            }
            "ui:audio:soundtrack" => {
                self.settings.music_soundtrack_source = value.to_string();
                self.settings.music_selected_track = "auto".to_string();
                self.music_view.cache_key.clear();
            }
            "ui:audio:track" => {
                self.settings.music_selected_track = value.to_string();
            }
            "ui:audio:menu-music" => self.settings.menu_music_track = value.to_string(),
            "ui:a11y:typeface" => self.settings.appearance.typeface = TypefaceMode::from_id(value),
            "ui:a11y:colors" => {
                self.settings.appearance.color_mode = ColorMode::from_id(value);
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:crosshair-style" => {
                self.settings.crosshair_style = value.to_string();
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:crosshair-color" => {
                self.settings.crosshair_color = value.to_string();
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:a11y:console-scale" => self.settings.console_scale = value.to_string(),
            "ui:video:visual-preset" => {
                self.settings.visual_preset = value.to_string();
                if value == "modern" {
                    self.settings.anisotropy = 16.0;
                    self.settings.msaa = true;
                    self.settings.bloom = true;
                    self.settings.smooth_anim = true;
                    self.settings.dynamic_shadows = true;
                    self.settings.q1_enhanced_models = true;
                    self.settings.q2_md5_use = true;
                } else {
                    self.settings.anisotropy = 1.0;
                    self.settings.msaa = false;
                    self.settings.bloom = false;
                    self.settings.smooth_anim = false;
                    self.settings.dynamic_shadows = false;
                    self.settings.q1_enhanced_models = false;
                    self.settings.q2_md5_use = false;
                }
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:anisotropy" => {
                if let Ok(a) = value.parse::<f64>() {
                    self.settings.anisotropy = a.clamp(1.0, 16.0);
                    out.push(MenuEffect::ApplyPlayerSettings);
                }
            }
            "ui:video:hud-style" => {
                self.settings.hud_style = value.to_string();
                out.push(MenuEffect::ApplyPlayerSettings);
            }
            "ui:video:replacement-images" => self.settings.replacement_images = value.to_string(),
            "ui:gp:move-shape" => self.settings.move_deadzone_shape = value.to_string(),
            "ui:gp:look-shape" => self.settings.look_deadzone_shape = value.to_string(),
            "ui:joy:profile" => self.settings.joystick_profile = value.to_string(),
            "ui:assign:kb" => self.settings.keyboard_player = value.to_string(),
            "ui:assign:gp" => self.settings.controller_player = value.to_string(),
            "ui:assign:gp-dev" => self.settings.controller_device = value.to_string(),
            "ui:net:shirt" => self.settings.player_shirt_color = value.to_string(),
            "ui:net:pants" => self.settings.player_pants_color = value.to_string(),
            "ui:net:hand" => self.settings.weapon_hand = value.to_string(),
            "ui:lang:select" => self.settings.language = value.to_string(),
            "ui:llm:provider" => {
                self.settings.llm_provider = value.to_string();
                self.settings.llm_status.clear();
                out.push(MenuEffect::LlmSelectProvider(value.to_string()));
            }
            "ui:llm:effort" => self.settings.llm_reasoning_effort = value.to_string(),
            _ => return,
        }
        out.push(MenuEffect::PersistSettings);
    }

    fn handle_text_change(&mut self, active_menu: &str, id: &str, text: String) {
        match id {
            "ui:startup:host-port" => self.host_port = text,
            "ui:startup:server-address" => self.browser.set_address(text),
            "ui:startup:server-filter" => {
                self.browser.filter = text;
                self.browser.page = 0;
            }
            "ui:startup:server-master" => self.browser.set_master(text),
            "ui:display:custom-width" => self.settings.custom_width = text,
            "ui:display:custom-height" => self.settings.custom_height = text,
            "ui:bindings:search" => {
                self.bindings_query = text;
                self.bindings_selected = None;
            }
            "ui:library:search" => {
                self.library_query.insert(active_menu.to_string(), text);
            }
            "ui:library:name" => {
                self.library_create_name
                    .insert(active_menu.to_string(), text);
            }
            "ui:mods:search" => {
                self.mods_query = text;
                self.mods_selected = None;
            }
            "ui:lobby:name" => self.lobby_name = text,
            "ui:saves:name" => self.save_draft_name = text,
            "ui:net:name" => self.settings.player_name = text,
            "ui:llm:key" => self.settings.llm_api_key = text,
            "ui:llm:base-url" => self.settings.llm_base_url = text,
            _ => {}
        }
    }

    fn handle_text_submit(
        &mut self,
        _active_menu: &str,
        id: &str,
        text: String,
        out: &mut Vec<MenuEffect>,
    ) {
        match id {
            "ui:startup:server-address" => {
                self.browser.set_address(text);
                self.browser.query_current();
            }
            "ui:saves:name" => {
                self.save_draft_name = text;
                out.push(MenuEffect::SaveGame {
                    slot_name: self.save_draft_name.clone(),
                    overwrite_id: None,
                });
                self.controller.close_menu();
            }
            _ => {}
        }
    }

    fn activate_library_item(
        &mut self,
        active_menu: &str,
        item_id: &str,
        out: &mut Vec<MenuEffect>,
    ) {
        if active_menu == MENU_LIB_ADDONS {
            if let Some(p) = self.find_product(item_id).cloned() {
                let mp_only = is_multiplayer_only_product(&p);
                let rules = if p.id == "q1-classic-ctf" {
                    "threewave"
                } else if p.id.ends_with("-ctf") {
                    "ctf"
                } else if p.id.ends_with("-lmctf") {
                    "lmctf"
                } else {
                    "standard"
                };
                out.push(MenuEffect::LaunchGame {
                    product: p.id.clone(),
                    weapons_product: None,
                    map_product: Some(p.id.clone()),
                    enemy_product: Some(p.id),
                    monster_overrides: HashMap::new(),
                    character_product: None,
                    character_model: None,
                    movement_spec: None,
                    map: p.default_map,
                    mode: if mp_only {
                        "deathmatch"
                    } else {
                        "singleplayer"
                    }
                    .into(),
                    rules: rules.into(),
                    skill: 1,
                    grapple: matches!(rules, "ctf" | "threewave" | "lmctf"),
                    seats: 1,
                    title: p.title,
                    hosting_kind: "offline".into(),
                    hosting_port: 26000,
                });
                return;
            }
        }
        self.library_status
            .insert(active_menu.to_string(), format!("Selected: {item_id}"));
    }

    fn toggle_mod(&mut self, id: &str) {
        if let Some(m) = self.mods.iter_mut().find(|m| m.id == id) {
            if m.enabled || m.unavailable.is_none() {
                m.enabled = !m.enabled;
                self.mods_status = format!(
                    "{} {}",
                    m.title,
                    if m.enabled { "enabled" } else { "disabled" }
                );
            }
        }
    }

    // -------------------------------------------------------------------------
    // Pixel-Exact TS Drawing (`draw`)
    // -------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut OverlayBuilder,
        assets: &OverlayAssets,
        width: usize,
        height: usize,
        ctx: &MenuHostContext,
        now_ms: f64,
    ) {
        let Some(active) = self.controller.active_menu().map(str::to_string) else {
            return;
        };
        let viewport = UiRect::new(0.0, 0.0, width as f32, height as f32);
        let appearance = self.settings.appearance;
        let colors = accessible_colors(UiSkinColors::menu_default(), &appearance);
        let transform = UiTransform::fit(viewport, appearance.menu_scale);
        let title_font = assets.fonts.title.as_ref();
        let body_font = match appearance.typeface {
            TypefaceMode::Bold => assets.fonts.title.as_ref().or(assets.fonts.body.as_ref()),
            TypefaceMode::Standard => assets.fonts.body.as_ref(),
        };

        // 1. Backdrop (startup menus ALWAYS draw main-menu-background.png cover-cropped;
        //    in-game menus draw semi-transparent dark backdrop over the live 3D world).
        if !ctx.in_game {
            if let Some(art) = assets.art.as_ref() {
                ui.draw_image_cover(
                    &art.main_bg,
                    art.main_bg_size.0,
                    art.main_bg_size.1,
                    0.0,
                    0.0,
                    viewport.width,
                    viewport.height,
                    [1.0, 1.0, 1.0, 1.0],
                );
            } else {
                ui.fill_rect(
                    0.0,
                    0.0,
                    viewport.width,
                    viewport.height,
                    [0.04, 0.05, 0.06, 1.0],
                );
            }
        } else {
            ui.fill_rect(
                0.0,
                0.0,
                viewport.width,
                viewport.height,
                [
                    0.0,
                    0.0,
                    0.0,
                    if active == MENU_DEATH { 0.45 } else { 0.55 },
                ],
            );
        }

        // 2. Flat glass panel (`menuPanel` — NO 9-slice iron border, matching TS `frames: false`!)
        let narrow = active == MENU_MAIN;
        let panel_rect = transform.rect(menu_panel_rect(narrow));
        let panel_col = if active == MENU_DEATH {
            [0.025, 0.035, 0.045, 0.72]
        } else {
            menu_panel_color(narrow, &appearance)
        };
        ui.fill_rect(
            panel_rect.x,
            panel_rect.y,
            panel_rect.width,
            panel_rect.height,
            panel_col,
        );

        let draw_text_ui = |ui: &mut OverlayBuilder,
                            font: Option<&ProportionalFont>,
                            text: &str,
                            vx: f32,
                            vy: f32,
                            scale: f32,
                            color: [f32; 4],
                            align: TextAlign| {
            if text.is_empty() {
                return;
            }
            let line_px = 8.0 * scale * transform.scale;
            let w_px = OverlayBuilder::measure_text_ts(font, scale * transform.scale, text);
            let px = match align {
                TextAlign::Left => transform.sx(vx),
                TextAlign::Center => transform.sx(vx) - w_px * 0.5,
                TextAlign::Right => transform.sx(vx) - w_px,
            };
            ui.draw_text_ts(font, px, transform.sy(vy), line_px, color, true, text);
        };

        let fit_scale =
            |font: Option<&ProportionalFont>, text: &str, max_w: f32, max_scale: f32| -> f32 {
                if OverlayBuilder::measure_text_ts(font, max_scale, text) <= max_w {
                    return max_scale;
                }
                let mut lo = 1.2f32;
                let mut hi = max_scale;
                for _ in 0..12 {
                    let mid = (lo + hi) * 0.5;
                    if OverlayBuilder::measure_text_ts(font, mid, text) <= max_w {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                lo
            };

        // 3. Startup menu title (drawn by startup menu for startup-owned pages; controller draws title for settings/library/bindings/mods/lobby/saves/pause!)
        let startup_title: Option<&str> = match active.as_str() {
            MENU_MAIN => Some("QUAKE"),
            MENU_NATIVE_FAMILY => Some("Play a game"),
            MENU_NATIVE_CAMPAIGN => Some(if self.native_show_addons {
                "Add-ons"
            } else {
                family_label(self.native_family)
            }),
            MENU_HORDE => Some("Horde mode"),
            MENU_MULTIPLAYER => Some("Multiplayer"),
            MENU_NATIVE_DIFFICULTY => Some("Game setup"),
            MENU_SESSION => Some("Custom game"),
            MENU_ROSTER => Some("Custom roster"),
            MENU_SELECT => Some("Choose"),
            MENU_HOSTING => Some("Host a game"),
            MENU_SERVERS => Some("Find servers"),
            MENU_SERVER_FILTERS => Some("Server filters"),
            MENU_SERVER_DETAILS => Some("Server details"),
            MENU_OPTIONS => Some("Options"),
            MENU_SOUND => Some("Sound"),
            MENU_LIBRARY => Some("Library"),
            MENU_LOAD => Some("Load Game"),
            MENU_SETTINGS_GYRO => Some("Gyro controls"),
            _ => None,
        };
        if let Some(t) = startup_title {
            draw_text_ui(
                ui,
                title_font,
                t,
                64.0,
                44.0,
                if narrow {
                    MENU_TEXT_MAIN_TITLE
                } else {
                    MENU_TEXT_TITLE
                },
                colors.accent,
                TextAlign::Left,
            );
        }

        // Amber divider rule at y=104 on startup screens whose controls start below y=104
        if !ctx.in_game
            && startup_title.is_some()
            && active != MENU_HOSTING
            && active != MENU_SETTINGS_GYRO
        {
            let rule = transform.rect(UiRect::new(
                64.0,
                104.0,
                if narrow { 224.0 } else { 512.0 },
                1.0,
            ));
            ui.fill_rect(rule.x, rule.y, rule.width, rule.height, MENU_RULE_COLOR);
        }

        // Difficulty subtitle (`{label} · {edition}` at (64, 86))
        if active == MENU_NATIVE_DIFFICULTY {
            if let Some(p) = self
                .native_preset_id
                .as_deref()
                .and_then(|pid| self.presets.iter().find(|p| p.id == pid))
            {
                let sub = if p.family == GameFamily::Q3 {
                    p.label.clone()
                } else {
                    format!(
                        "{} · {}",
                        p.label,
                        if p.edition == "rerelease" {
                            "Rerelease"
                        } else {
                            "Classic"
                        }
                    )
                };
                draw_text_ui(
                    ui,
                    body_font,
                    &sub,
                    64.0,
                    86.0,
                    MENU_TEXT_LABEL,
                    colors.text,
                    TextAlign::Left,
                );
            }
        }
        if active == MENU_NATIVE_CAMPAIGN {
            let has_toggle = self.native_pack_has_edition_toggle();
            let per_page = 8 - usize::from(has_toggle);
            let packs = self.native_pack_presets();
            let pages = packs.len().div_ceil(per_page).max(1);
            let page = self.campaign_page.min(pages - 1);
            if let Some(unavail) = packs
                .iter()
                .skip(page * per_page)
                .take(per_page)
                .find_map(|p| p.unavailable.as_deref())
            {
                draw_text_ui(
                    ui,
                    body_font,
                    unavail,
                    64.0,
                    442.0,
                    MENU_TEXT_SMALL,
                    colors.accent,
                    TextAlign::Left,
                );
            }
        }
        if active == MENU_HORDE && self.horde_presets().is_empty() {
            draw_text_ui(
                ui,
                body_font,
                "No installed content for this game.",
                64.0,
                196.0,
                MENU_TEXT_BODY,
                colors.text,
                TextAlign::Left,
            );
        }
        if active == MENU_MULTIPLAYER && self.multiplayer_presets().is_empty() {
            draw_text_ui(
                ui,
                body_font,
                "No installed multiplayer content for this game.",
                64.0,
                196.0,
                MENU_TEXT_BODY,
                colors.text,
                TextAlign::Left,
            );
        }
        if active == MENU_ROSTER {
            draw_text_ui(
                ui,
                body_font,
                "Map counts shown. * Custom override.",
                64.0,
                442.0,
                MENU_TEXT_SMALL,
                colors.text,
                TextAlign::Left,
            );
        }
        if active == MENU_BINDINGS {
            let prod_title = self
                .find_product(&self.custom.product)
                .map(|p| p.title.as_str())
                .unwrap_or("Quake");
            let footer = format!("Player 1 - {prod_title}");
            draw_text_ui(
                ui,
                body_font,
                &footer,
                64.0,
                443.0,
                MENU_TEXT_SMALL,
                colors.text,
                TextAlign::Left,
            );
        }
        if active == MENU_LOAD && self.saves.is_empty() {
            draw_text_ui(
                ui,
                body_font,
                "No saved games",
                64.0,
                138.0,
                MENU_TEXT_BODY,
                colors.text,
                TextAlign::Left,
            );
            draw_text_ui(
                ui,
                body_font,
                "Your saved games will appear here.",
                64.0,
                174.0,
                MENU_TEXT_LABEL,
                colors.text,
                TextAlign::Left,
            );
        }
        if active == MENU_SERVERS && self.status.is_empty() {
            let msg = if self.browser.filtered_rows().is_empty() {
                "No servers yet. Enter an address and press Query, or press Find LAN."
            } else if !self.browser.status.is_empty() {
                self.browser.status.as_str()
            } else {
                ""
            };
            if !msg.is_empty() {
                draw_text_ui(
                    ui,
                    body_font,
                    msg,
                    64.0,
                    432.0,
                    MENU_TEXT_SMALL,
                    colors.text,
                    TextAlign::Left,
                );
            }
        }

        // Custom Game under-control chrome (column divider, dropdown panel box, 3D turntable box, section headers)
        let session_meta = if active == MENU_SESSION {
            Some(self.draw_session_underlay(
                ui,
                assets,
                &transform,
                &colors,
                body_font,
                &fit_scale,
                &draw_text_ui,
            ))
        } else {
            None
        };

        // 4. Controller draws all interactive controls + title (for non-startup menus) + scrollbars!
        let menu = self.build_menu(&active, ctx);
        self.controller.draw(
            ui,
            menu,
            viewport,
            &appearance,
            body_font,
            title_font,
            now_ms,
        );

        // 5. Overlays drawn ON TOP of controls (Custom Game row labels/values, dropdown text/scrollbar, Load Game timestamps, status line)
        if let Some(meta) = session_meta {
            self.draw_session_overlay(
                ui,
                &transform,
                &colors,
                body_font,
                &meta,
                &fit_scale,
                &draw_text_ui,
            );
        }
        if active == MENU_LOAD && !self.saves.is_empty() {
            let pages = self.saves.len().div_ceil(5).max(1);
            let page = self.save_page.min(pages - 1);
            for (idx, save) in self.saves.iter().skip(page * 5).take(5).enumerate() {
                let stamp = format_timestamp(save.saved_ms);
                let line = format!("{}  ·  {}  ·  {stamp}", save.game, save.map);
                draw_text_ui(
                    ui,
                    body_font,
                    &line,
                    74.0,
                    144.0 + idx as f32 * 46.0,
                    MENU_TEXT_SMALL,
                    colors.text,
                    TextAlign::Left,
                );
                if save.has_thumbnail {
                    let badge = match save.thumbnail_dims {
                        Some((tw, th)) => format!("THUMB {tw}x{th}"),
                        None => "THUMB".to_string(),
                    };
                    let br =
                        transform.rect(UiRect::new(484.0, 124.0 + idx as f32 * 46.0, 84.0, 16.0));
                    ui.fill_rect(br.x, br.y, br.width, br.height, [0.18, 0.14, 0.08, 0.90]);
                    draw_text_ui(
                        ui,
                        body_font,
                        &badge,
                        526.0,
                        126.0 + idx as f32 * 46.0,
                        MENU_TEXT_SMALL * 0.82,
                        colors.accent,
                        TextAlign::Center,
                    );
                }
            }
        }
        if !self.status.is_empty() {
            draw_text_ui(
                ui,
                body_font,
                &self.status,
                64.0,
                442.0,
                MENU_TEXT_SMALL,
                colors.accent,
                TextAlign::Left,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_session_underlay<F, G>(
        &mut self,
        ui: &mut OverlayBuilder,
        assets: &OverlayAssets,
        transform: &UiTransform,
        colors: &UiSkinColors,
        body_font: Option<&ProportionalFont>,
        fit_scale: &F,
        draw_text_ui: &G,
    ) -> SessionDrawMeta
    where
        F: Fn(Option<&ProportionalFont>, &str, f32, f32) -> f32,
        G: Fn(
            &mut OverlayBuilder,
            Option<&ProportionalFont>,
            &str,
            f32,
            f32,
            f32,
            [f32; 4],
            TextAlign,
        ),
    {
        let rows = self.custom_rows();
        let by_id: HashMap<String, SelectionRow> =
            rows.into_iter().map(|r| (r.id.clone(), r)).collect();
        let dd = self.dropdown.clone();
        let appearance_dd = dd
            .as_ref()
            .is_some_and(|d| is_turntable_preview_stage(&d.stage));
        let panel_x: f32 = match &dd {
            None => -1.0,
            Some(_) if appearance_dd => 64.0,
            Some(d)
                if matches!(
                    d.field.as_str(),
                    "product"
                        | "mapProduct"
                        | "map"
                        | "enemies"
                        | "character"
                        | "model"
                        | "skin"
                        | "topColor"
                        | "bottomColor"
                        | "movement"
                        | "weapons"
                ) =>
            {
                328.0
            }
            Some(_) => 64.0,
        };

        let draw_bordered_box = |ui: &mut OverlayBuilder, r: UiRect| {
            let p = transform.rect(r);
            ui.fill_rect(p.x, p.y, p.width, p.height, BUILDER_PANEL_BG_COLOR);
            let t = transform.rect(UiRect::new(r.x, r.y, r.width, 1.0));
            let b = transform.rect(UiRect::new(r.x, r.y + r.height - 1.0, r.width, 1.0));
            let l = transform.rect(UiRect::new(r.x, r.y, 1.0, r.height));
            let ri = transform.rect(UiRect::new(r.x + r.width - 1.0, r.y, 1.0, r.height));
            for edge in [t, b, l, ri] {
                ui.fill_rect(
                    edge.x,
                    edge.y,
                    edge.width,
                    edge.height,
                    BUILDER_PANEL_BORDER_COLOR,
                );
            }
        };

        if let Some(d) = &dd {
            draw_bordered_box(ui, UiRect::new(panel_x - 8.0, 110.0, 264.0, 272.0));
            if let Some(row) = by_id.get(&d.stage) {
                let stage_title = if d.stage == "character" {
                    "CHARACTER SOURCE".to_string()
                } else {
                    row.label.to_ascii_uppercase()
                };
                draw_text_ui(
                    ui,
                    body_font,
                    &stage_title,
                    panel_x,
                    116.0,
                    MENU_TEXT_SECTION,
                    colors.accent,
                    TextAlign::Left,
                );
            }
        } else {
            let div = transform.rect(UiRect::new(320.0, 120.0, 1.0, 264.0));
            ui.fill_rect(div.x, div.y, div.width, div.height, BUILDER_DIVIDER_COLOR);
        }

        if appearance_dd {
            let panel = UiRect::new(320.0, 110.0, 264.0, 272.0);
            draw_bordered_box(ui, panel);
            if let Some(tt) = assets.turntable.as_ref() {
                let img_r = transform.rect(UiRect::new(368.0, 118.0, 168.0, 224.0));
                ui.draw_image(
                    &tt.image,
                    img_r.x,
                    img_r.y,
                    img_r.width,
                    img_r.height,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
            let req = self
                .desired_turntable_preview()
                .unwrap_or_else(|| self.character_preview_for(None, None, None, None, None));
            let preview_heading = match req.preview_kind {
                TurntablePreviewKind::Character => "CHARACTER",
                TurntablePreviewKind::Weapon => "WEAPONS",
                TurntablePreviewKind::Monster => "MONSTERS",
            };
            draw_text_ui(
                ui,
                body_font,
                preview_heading,
                panel.x + 8.0,
                panel.y + 6.0,
                MENU_TEXT_SECTION,
                colors.accent,
                TextAlign::Left,
            );
            self.last_turntable_req = Some(req.clone());
            let caption = match req.preview_kind {
                TurntablePreviewKind::Weapon | TurntablePreviewKind::Monster => {
                    let prod_lbl = self
                        .find_product(&req.product)
                        .map(|p| p.title.as_str())
                        .unwrap_or(family_label(req.family));
                    format!("{prod_lbl} · {}", req.model)
                }
                TurntablePreviewKind::Character => {
                    let model_lbl = if req.family == GameFamily::Q1 && req.model == "player" {
                        "Quake player".to_string()
                    } else {
                        req.model.clone()
                    };
                    if req.family == GameFamily::Q1 {
                        let top = Q1_COLOR_NAMES
                            .get(req.top_color as usize)
                            .copied()
                            .unwrap_or("White");
                        let bot = Q1_COLOR_NAMES
                            .get(req.bottom_color as usize)
                            .copied()
                            .unwrap_or("White");
                        format!("{model_lbl} · {top} / {bot}")
                    } else {
                        format!(
                            "{model_lbl} · {}",
                            if req.skin.is_empty() || req.skin.eq_ignore_ascii_case("default") {
                                "Default"
                            } else {
                                &req.skin
                            }
                        )
                    }
                }
            };
            let sc = fit_scale(body_font, &caption, 232.0, MENU_TEXT_SMALL);
            draw_text_ui(
                ui,
                body_font,
                &caption,
                panel.x + panel.width * 0.5,
                344.0,
                sc,
                colors.text,
                TextAlign::Center,
            );
        }

        // Section headers
        type BuilderSection<'a> = (&'a str, f32, &'a [(&'a str, &'a str, bool)]);
        let sections: &[BuilderSection<'_>] = &[
            (
                "WORLD",
                64.0,
                &[
                    ("product", "Game", true),
                    ("mapProduct", "Map set", true),
                    ("map", "Starting map", true),
                    ("enemies", "Monsters", true),
                ],
            ),
            (
                "PLAYER",
                64.0,
                &[
                    ("character", "Character", true),
                    ("movement", "Movement", true),
                    ("weapons", "Weapons", true),
                ],
            ),
            (
                "MATCH",
                328.0,
                &[
                    ("seats", "Players", false),
                    ("mode", "Mode", false),
                    ("rules", "Rules", true),
                    ("skill", "Difficulty", false),
                ],
            ),
            (
                "KIT",
                328.0,
                &[
                    ("grapple", "Hook", false),
                    ("grappleStyle", "Hook style", true),
                    ("grenades", "Grenades", false),
                    ("balancePreset", "Balance", false),
                ],
            ),
        ];
        let mut cursor_y: HashMap<i32, f32> = HashMap::new();
        let mut field_overlays = Vec::new();
        for &(title, sec_x, specs) in sections {
            if appearance_dd || (sec_x - panel_x).abs() < 1.0 {
                continue;
            }
            let present: Vec<&(&str, &str, bool)> = specs
                .iter()
                .filter(|(fid, _, _)| by_id.contains_key(*fid))
                .collect();
            if present.is_empty() {
                continue;
            }
            let start_y = *cursor_y.get(&(sec_x as i32)).unwrap_or(&110.0);
            draw_text_ui(
                ui,
                body_font,
                title,
                sec_x,
                start_y,
                MENU_TEXT_SECTION,
                colors.accent,
                TextAlign::Left,
            );
            for (idx, &&(fid, lbl, is_picker)) in present.iter().enumerate() {
                let row = &by_id[fid];
                let rect = UiRect::new(sec_x, start_y + 15.0 + idx as f32 * 23.0, 248.0, 22.0);
                let sel_lbl = row
                    .choices
                    .iter()
                    .find(|c| c.id == row.value)
                    .map(|c| c.label.clone())
                    .unwrap_or_else(|| row.value.clone());
                let val = if is_picker {
                    let mut disp = match fid {
                        "enemies" => sel_lbl.replace(" authored monsters", ""),
                        "weapons" => sel_lbl
                            .strip_suffix(" weapons")
                            .unwrap_or(&sel_lbl)
                            .to_string(),
                        _ => sel_lbl,
                    };
                    if fid == "character" {
                        if let Some(mr) = by_id.get("model") {
                            let ml = mr
                                .choices
                                .iter()
                                .find(|c| c.id == mr.value)
                                .map(|c| c.label.clone())
                                .unwrap_or_else(|| mr.value.clone());
                            disp = format!("{disp} / {ml}");
                        }
                    }
                    format!("{disp} >")
                } else if fid == "grenades" {
                    if row.value == "enabled" {
                        "On".to_string()
                    } else {
                        "Off".to_string()
                    }
                } else {
                    sel_lbl
                };
                field_overlays.push((format!("ui:startup:{fid}"), rect, lbl.to_string(), val));
            }
            cursor_y.insert(
                sec_x as i32,
                start_y + 15.0 + present.len() as f32 * 23.0 + 8.0,
            );
        }

        SessionDrawMeta {
            by_id,
            dd,
            appearance_dd,
            panel_x,
            field_overlays,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_session_overlay<F, G>(
        &self,
        ui: &mut OverlayBuilder,
        transform: &UiTransform,
        colors: &UiSkinColors,
        body_font: Option<&ProportionalFont>,
        meta: &SessionDrawMeta,
        fit_scale: &F,
        draw_text_ui: &G,
    ) where
        F: Fn(Option<&ProportionalFont>, &str, f32, f32) -> f32,
        G: Fn(
            &mut OverlayBuilder,
            Option<&ProportionalFont>,
            &str,
            f32,
            f32,
            f32,
            [f32; 4],
            TextAlign,
        ),
    {
        let focused = self.controller.focused_control();

        // Fields
        for (cid, rect, lbl, val) in &meta.field_overlays {
            let is_foc = focused == Some(cid.as_str());
            let col = if is_foc { colors.accent } else { colors.text };
            draw_text_ui(
                ui,
                body_font,
                lbl,
                rect.x + 10.0,
                rect.y + 5.0,
                MENU_TEXT_FIELD,
                col,
                TextAlign::Left,
            );
            let lbl_w = OverlayBuilder::measure_text_ts(body_font, MENU_TEXT_FIELD, lbl);
            let avail_w = (rect.width - lbl_w - 34.0).max(20.0);
            let sc = fit_scale(body_font, val, avail_w, MENU_TEXT_FIELD);
            draw_text_ui(
                ui,
                body_font,
                val,
                rect.x + rect.width - 10.0,
                rect.y + 5.0,
                sc,
                col,
                TextAlign::Right,
            );
        }

        // Viewer "Done" label
        if meta.appearance_dd {
            let col = if focused == Some("ui:startup:preview-done") {
                colors.accent
            } else {
                colors.text
            };
            draw_text_ui(
                ui,
                body_font,
                "Done",
                338.0,
                361.0,
                MENU_TEXT_FIELD,
                col,
                TextAlign::Left,
            );
        }

        // Footer labels
        let footer_enabled = !self.busy;
        let hosting_lbl = if self.host_kind == "offline" {
            "Network: local only"
        } else {
            "Network: hosting"
        };
        let play_lbl = if self.host_kind == "offline" {
            "Play"
        } else {
            "Start server"
        };
        let fixed_w = 72.0 + 118.0 + 102.0;
        let hosting_w = 512.0 - fixed_w - 24.0;
        let mut fx = 64.0f32;
        for (cid, lbl, w) in [
            ("ui:startup:hosting", hosting_lbl, hosting_w),
            ("ui:startup:mods", "Mods", 72.0),
            ("ui:startup:browse", "Find servers", 118.0),
            ("ui:startup:local-lobby", "Local lobby", 102.0),
        ] {
            let col = if focused == Some(cid) {
                colors.accent
            } else if footer_enabled {
                colors.text
            } else {
                colors.disabled
            };
            draw_text_ui(
                ui,
                body_font,
                lbl,
                fx + 10.0,
                392.0,
                MENU_TEXT_FIELD,
                col,
                TextAlign::Left,
            );
            fx += w + 8.0;
        }
        for (cid, lbl, x) in [
            ("ui:startup:back", "Back", 64.0),
            ("ui:startup:play", play_lbl, 328.0),
        ] {
            let col = if focused == Some(cid) {
                colors.accent
            } else if footer_enabled {
                colors.text
            } else {
                colors.disabled
            };
            draw_text_ui(
                ui,
                body_font,
                lbl,
                x + 10.0,
                420.0,
                MENU_TEXT_FIELD,
                col,
                TextAlign::Left,
            );
        }

        // Dropdown overlay text + scrollbar
        if let Some(d) = &meta.dd {
            if let Some(row) = meta.by_id.get(&d.stage) {
                if let Some(ed) = &d.edition {
                    for (cid, lbl, rx, sel) in [
                        (
                            "ui:startup:edition-classic",
                            "Classic",
                            meta.panel_x,
                            ed == "classic",
                        ),
                        (
                            "ui:startup:edition-rerelease",
                            "Rerelease",
                            meta.panel_x + 128.0,
                            ed == "rerelease",
                        ),
                    ] {
                        let col = if sel || focused == Some(cid) {
                            colors.accent
                        } else {
                            colors.text
                        };
                        draw_text_ui(
                            ui,
                            body_font,
                            lbl,
                            rx + 10.0,
                            139.0,
                            MENU_TEXT_FIELD,
                            col,
                            TextAlign::Left,
                        );
                    }
                }
                let entries = dropdown_entries(row, d.edition.as_deref(), &d.collapsed);
                let staged = d.stage != d.field;
                let visible_count = if d.edition.is_none() { 8 } else { 7 } - usize::from(staged);
                let items_top = if d.edition.is_none() { 138.0 } else { 164.0 };
                let scroll = d.scroll.min(entries.len().saturating_sub(visible_count));

                let mut item_scale = MENU_TEXT_FIELD;
                for entry in &entries {
                    let lbl = match entry {
                        DropdownEntry::Header { group, .. } => group.as_str(),
                        DropdownEntry::Choice(c) => c.label.as_str(),
                    };
                    item_scale = item_scale.min(fit_scale(body_font, lbl, 216.0, MENU_TEXT_FIELD));
                }

                if staged {
                    let chain = Self::stage_chain(&d.field);
                    let pos = chain.iter().position(|&s| s == d.stage).unwrap_or(1);
                    let prev_lbl = chain[..pos]
                        .iter()
                        .rev()
                        .find_map(|&s| meta.by_id.get(s))
                        .map(|r| {
                            r.choices
                                .iter()
                                .find(|c| c.id == r.value)
                                .map(|c| c.label.clone())
                                .unwrap_or_else(|| r.label.clone())
                        })
                        .unwrap_or_else(|| "Back".into());
                    draw_text_ui(
                        ui,
                        body_font,
                        &format!("< {prev_lbl}"),
                        meta.panel_x + 10.0,
                        items_top + 5.0,
                        item_scale,
                        colors.accent,
                        TextAlign::Left,
                    );
                }

                for (idx, entry) in entries.iter().skip(scroll).take(visible_count).enumerate() {
                    let ry = items_top + (idx + usize::from(staged)) as f32 * 27.0;
                    match entry {
                        DropdownEntry::Header { group, expanded } => {
                            let lbl = format!("{}{group}", if *expanded { "- " } else { "+ " });
                            draw_text_ui(
                                ui,
                                body_font,
                                &lbl,
                                meta.panel_x + 10.0,
                                ry + 5.0,
                                item_scale,
                                colors.accent,
                                TextAlign::Left,
                            );
                        }
                        DropdownEntry::Choice(choice) => {
                            let eff = effective_dropdown_choice(row, choice);
                            let selected = row
                                .choices
                                .iter()
                                .find(|c| c.id == row.value)
                                .is_some_and(|cur| variant_key(cur) == variant_key(eff));
                            let lbl = format!("{}{}", if selected { "> " } else { "" }, eff.label);
                            let indent = if eff.group.is_some() { 16.0 } else { 0.0 };
                            let col = if selected {
                                colors.accent
                            } else if eff.unavailable.is_none() {
                                colors.text
                            } else {
                                colors.disabled
                            };
                            draw_text_ui(
                                ui,
                                body_font,
                                &lbl,
                                meta.panel_x + 10.0 + indent,
                                ry + 5.0,
                                item_scale,
                                col,
                                TextAlign::Left,
                            );
                        }
                    }
                }

                if entries.len() > visible_count {
                    let track_h = visible_count as f32 * 27.0 - 1.0;
                    let thumb_h =
                        ((track_h * visible_count as f32) / entries.len() as f32).max(24.0);
                    let denom = (entries.len() - visible_count).max(1) as f32;
                    let thumb_y = items_top + ((track_h - thumb_h) * scroll as f32) / denom;
                    let track =
                        transform.rect(UiRect::new(meta.panel_x + 240.0, items_top, 6.0, track_h));
                    let thumb =
                        transform.rect(UiRect::new(meta.panel_x + 240.0, thumb_y, 6.0, thumb_h));
                    ui.fill_rect(
                        track.x,
                        track.y,
                        track.width,
                        track.height,
                        BUILDER_SCROLL_TRACK,
                    );
                    ui.fill_rect(
                        thumb.x,
                        thumb.y,
                        thumb.width,
                        thumb.height,
                        BUILDER_SCROLL_THUMB,
                    );
                }
            }
        }
    }
}

struct SessionDrawMeta {
    by_id: HashMap<String, SelectionRow>,
    dd: Option<BuilderDropdownState>,
    appearance_dd: bool,
    panel_x: f32,
    field_overlays: Vec<(String, UiRect, String, String)>,
}

enum DropdownEntry<'a> {
    Header { group: String, expanded: bool },
    Choice(&'a SelectionChoice),
}

fn is_character_appearance_stage(stage: &str) -> bool {
    matches!(
        stage,
        "character" | "model" | "skin" | "topColor" | "bottomColor"
    )
}

fn is_turntable_preview_stage(stage: &str) -> bool {
    is_character_appearance_stage(stage) || matches!(stage, "weapons" | "enemies")
}

/// Parse lightweight PPM (P6/P3) header dimensions for save-slot thumbnail badges.
fn read_ppm_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let bytes = std::fs::read(path).ok()?;
    let header_len = bytes.len().min(128);
    let text = String::from_utf8_lossy(&bytes[..header_len]);
    let mut tokens = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(|l| l.split_whitespace());
    let magic = tokens.next()?;
    if magic != "P6" && magic != "P3" {
        return None;
    }
    let w = tokens.next()?.parse::<u32>().ok()?;
    let h = tokens.next()?.parse::<u32>().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

fn variant_key(c: &SelectionChoice) -> String {
    if c.edition.is_none() {
        c.id.clone()
    } else {
        format!("{}|{}", c.group.as_deref().unwrap_or(""), c.label)
    }
}

fn effective_dropdown_choice<'a>(
    row: &'a SelectionRow,
    choice: &'a SelectionChoice,
) -> &'a SelectionChoice {
    if choice.unavailable.is_none() {
        return choice;
    }
    let key = variant_key(choice);
    row.choices
        .iter()
        .find(|c| variant_key(c) == key && c.unavailable.is_none())
        .unwrap_or(choice)
}

fn dropdown_entries<'a>(
    row: &'a SelectionRow,
    edition: Option<&str>,
    collapsed: &[String],
) -> Vec<DropdownEntry<'a>> {
    let mut visible: Vec<&SelectionChoice> = Vec::new();
    let mut key_pos: HashMap<String, usize> = HashMap::new();
    for ch in &row.choices {
        if ch.edition.is_none() {
            visible.push(ch);
            continue;
        }
        let k = variant_key(ch);
        if let Some(&pos) = key_pos.get(&k) {
            if edition.is_some_and(|ed| ch.edition.as_deref() == Some(ed)) {
                visible[pos] = ch;
            }
        } else {
            key_pos.insert(k, visible.len());
            visible.push(ch);
        }
    }
    let mut out = Vec::new();
    for ch in &visible {
        if ch.group.is_none() {
            out.push(DropdownEntry::Choice(ch));
        }
    }
    let mut groups = Vec::new();
    for ch in &visible {
        if let Some(g) = &ch.group {
            if !groups.contains(g) {
                groups.push(g.clone());
            }
        }
    }
    for g in groups {
        let expanded = !collapsed.contains(&g);
        out.push(DropdownEntry::Header {
            group: g.clone(),
            expanded,
        });
        if expanded {
            for ch in &visible {
                if ch.group.as_deref() == Some(g.as_str()) {
                    out.push(DropdownEntry::Choice(ch));
                }
            }
        }
    }
    out
}

fn dropdown_open_state(row: &SelectionRow) -> (Option<String>, Vec<String>, usize) {
    let current = row.choices.iter().find(|c| c.id == row.value);
    let editions: HashSet<&str> = row
        .choices
        .iter()
        .filter_map(|c| c.edition.as_deref())
        .collect();
    let edition = if editions.len() > 1 {
        Some(
            current
                .and_then(|c| c.edition.clone())
                .unwrap_or_else(|| "classic".to_string()),
        )
    } else {
        None
    };
    let mut groups = Vec::new();
    for ch in &row.choices {
        if let Some(g) = &ch.group {
            if !groups.contains(g) {
                groups.push(g.clone());
            }
        }
    }
    let collapsed: Vec<String> = groups
        .into_iter()
        .filter(|g| Some(g.as_str()) != current.and_then(|c| c.group.as_deref()))
        .collect();
    let entries = dropdown_entries(row, edition.as_deref(), &collapsed);
    let visible = if edition.is_none() { 8 } else { 7 };
    let sel_idx = entries
        .iter()
        .position(|e| matches!(e, DropdownEntry::Choice(c) if c.id == row.value))
        .unwrap_or(0);
    let header_idx = (0..sel_idx)
        .rev()
        .find(|&i| matches!(entries[i], DropdownEntry::Header { .. }));
    let anchored = match header_idx {
        Some(h) if sel_idx - h < visible => h,
        _ => sel_idx,
    };
    let scroll = anchored.min(entries.len().saturating_sub(visible));
    (edition, collapsed, scroll)
}

fn family_label(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "Quake",
        GameFamily::Q2 => "Quake II",
        GameFamily::Q3 => "Quake III Arena",
    }
}

fn family_code(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "q1",
        GameFamily::Q2 => "q2",
        GameFamily::Q3 => "q3",
    }
}

fn difficulties_for_product(product: &str) -> Vec<(&'static str, &'static str)> {
    if product.starts_with("q3-") {
        vec![
            ("1", "I Can Win"),
            ("2", "Bring It On"),
            ("3", "Hurt Me Plenty"),
            ("4", "Hardcore"),
            ("5", "Nightmare"),
        ]
    } else {
        vec![
            ("0", "Easy"),
            ("1", "Normal"),
            ("2", "Hard"),
            ("3", "Nightmare"),
        ]
    }
}

fn is_addon_product_id(id: &str) -> bool {
    id.contains("-addon-") || id.starts_with("addon:")
}

fn launch_mode_choices_for_product(
    prod: Option<&CatalogProductInfo>,
) -> Vec<(&'static str, &'static str)> {
    let mp_only = prod.is_some_and(is_multiplayer_only_product);
    let mut choices = Vec::with_capacity(12);
    if !mp_only {
        choices.push(("campaign", "Campaign"));
    }
    choices.extend_from_slice(&[
        ("horde", "Horde"),
        ("deathmatch", "Deathmatch"),
        ("tdm", "Team Deathmatch"),
        ("ctf", "Capture the Flag"),
        ("tourney", "Tournament (1v1)"),
        ("coop", "Co-op"),
        ("tag", "Tag"),
        ("1fctf", "One Flag CTF"),
        ("obelisk", "Overload"),
        ("harvester", "Harvester"),
        ("deathball", "Deathball"),
    ]);
    choices
}

fn launch_mode_label(launch_mode: &str) -> &'static str {
    match launch_mode {
        "campaign" => "Campaign",
        "horde" => "Horde",
        "deathmatch" => "Deathmatch",
        "tdm" => "Team Deathmatch",
        "ctf" => "Capture the Flag",
        "tourney" => "Tournament (1v1)",
        "coop" => "Co-op",
        "tag" => "Tag",
        "1fctf" => "One Flag CTF",
        "obelisk" => "Overload",
        "harvester" => "Harvester",
        "deathball" => "Deathball",
        _ => "Campaign",
    }
}

fn launch_mode_to_engine_mode_rules(launch_mode: &str) -> (&'static str, &'static str) {
    match launch_mode {
        "horde" => ("singleplayer", "horde"),
        "coop" => ("coop", "standard"),
        "deathmatch" => ("deathmatch", "standard"),
        "tdm" => ("deathmatch", "tdm"),
        "ctf" => ("deathmatch", "ctf"),
        "tourney" => ("deathmatch", "tourney"),
        "tag" => ("deathmatch", "tag"),
        "1fctf" => ("deathmatch", "1fctf"),
        "obelisk" => ("deathmatch", "obelisk"),
        "harvester" => ("deathmatch", "harvester"),
        "deathball" => ("deathmatch", "deathball"),
        _ => ("singleplayer", "standard"),
    }
}

fn preset_to_launch_mode(preset: &NativePreset) -> String {
    match preset.rules.as_str() {
        "horde" => "horde".to_string(),
        "ctf" | "threewave" | "lmctf" => "ctf".to_string(),
        "1fctf" => "1fctf".to_string(),
        "obelisk" => "obelisk".to_string(),
        "harvester" => "harvester".to_string(),
        "tourney" => "tourney".to_string(),
        "tag" => "tag".to_string(),
        "deathball" => "deathball".to_string(),
        "tdm" => "tdm".to_string(),
        _ => match preset.mode.as_str() {
            "coop" => "coop".to_string(),
            "deathmatch" => "deathmatch".to_string(),
            _ => "campaign".to_string(),
        },
    }
}

fn default_map_for_launch_mode(prod: &CatalogProductInfo, launch_mode: &str) -> String {
    let pick_dm_map = || -> Option<String> {
        prod.maps
            .iter()
            .find(|m| {
                let f = m.to_ascii_lowercase();
                let base = f.rsplit('/').next().unwrap_or(&f);
                matches!(
                    base,
                    "dm1.bsp" | "dm2.bsp" | "dm3.bsp" | "dm4.bsp" | "dm5.bsp" | "dm6.bsp"
                ) || base.starts_with("q2dm")
                    || (base.starts_with("q3dm") && base != "q3dm0.bsp")
            })
            .or_else(|| {
                prod.maps.iter().find(|m| {
                    let f = m.to_ascii_lowercase();
                    let base = f.rsplit('/').next().unwrap_or(&f);
                    base.starts_with("dm")
                        || base.starts_with("rdm")
                        || base.starts_with("xdm")
                        || base.starts_with("q3dm")
                })
            })
            .cloned()
    };
    let pick_non_start_map = || -> Option<String> {
        prod.maps
            .iter()
            .find(|m| {
                let f = m.to_ascii_lowercase();
                let base = f.rsplit('/').next().unwrap_or(&f);
                base != "start.bsp" && base != "end.bsp"
            })
            .cloned()
    };
    let mode_map = match launch_mode {
        "horde" => prod
            .maps
            .iter()
            .find(|m| m.to_ascii_lowercase().contains("horde"))
            .cloned()
            .or_else(pick_dm_map)
            .or_else(pick_non_start_map),
        "deathball" => prod
            .maps
            .iter()
            .find(|m| m.to_ascii_lowercase().contains("dball"))
            .cloned()
            .or_else(pick_dm_map)
            .or_else(pick_non_start_map),
        "ctf" | "1fctf" | "obelisk" | "harvester" => prod
            .maps
            .iter()
            .find(|m| {
                let low = m.to_ascii_lowercase();
                low.contains("ctf") || low.contains("mpterra")
            })
            .cloned()
            .or_else(pick_dm_map)
            .or_else(pick_non_start_map),
        "tourney" => prod
            .maps
            .iter()
            .find(|m| m.to_ascii_lowercase().contains("tourney"))
            .cloned()
            .or_else(pick_dm_map)
            .or_else(pick_non_start_map),
        "deathmatch" | "tdm" | "tag" => pick_dm_map().or_else(pick_non_start_map),
        _ => None,
    };
    mode_map.unwrap_or_else(|| prod.default_map.clone())
}

fn is_multiplayer_only_product(p: &CatalogProductInfo) -> bool {
    let title_low = p.title.to_ascii_lowercase();
    p.id.ends_with("-ctf")
        || p.id.ends_with("-lmctf")
        || p.edition == "quakeworld"
        || p.id.contains("-quakeworld")
        || p.id.ends_with("-addon-dmd")
        || title_low.contains("deathmatch")
        || title_low.contains("capture the flag")
}

fn is_deathmatch_rules(rules: &str) -> bool {
    matches!(
        rules,
        "ctf"
            | "threewave"
            | "lmctf"
            | "1fctf"
            | "obelisk"
            | "harvester"
            | "tourney"
            | "tag"
            | "deathball"
    )
}

fn build_native_presets(products: &[CatalogProductInfo]) -> Vec<NativePreset> {
    let is_installed = |id: &str| products.iter().any(|p| p.id == id && p.installed);

    // 1. Unified base pack presets across ALL installed products (Classic, Rerelease, QuakeWorld,
    //    expansions, MP packs, and add-ons) so every installed pack is reachable from Game Setup!
    let mut campaigns = Vec::new();
    for p in products {
        if !p.installed
            || (p.edition != "classic" && p.edition != "rerelease" && p.edition != "quakeworld")
        {
            continue;
        }
        let def_skill = if p.family == GameFamily::Q3 { "2" } else { "1" };
        let mp_only = is_multiplayer_only_product(p);
        let (mode, rules) = if mp_only {
            let r = if p.id.ends_with("-lmctf") {
                "lmctf"
            } else if p.id.ends_with("-ctf")
                || p.title.to_ascii_lowercase().contains("capture the flag")
            {
                "ctf"
            } else {
                "standard"
            };
            ("deathmatch", r)
        } else {
            ("singleplayer", "standard")
        };
        campaigns.push(NativePreset {
            id: p.id.clone(),
            product_id: p.id.clone(),
            label: p.title.clone(),
            family: p.family,
            edition: p.edition.clone(),
            mode: mode.into(),
            rules: rules.into(),
            default_skill: def_skill.into(),
            unavailable: None,
        });
    }

    // 2. Unified Horde Mode presets across Quake, Quake II, AND Quake III (both Classic and Rerelease).
    // Put `Dimension of the Machine` (`-mg1`) first when available on Q1 since it has authored `horde1..4.bsp` maps!
    let mut horde_ordered: Vec<&NativePreset> = Vec::with_capacity(campaigns.len());
    for c in &campaigns {
        if c.family == GameFamily::Q1 && c.product_id.ends_with("-mg1") {
            horde_ordered.push(c);
        }
    }
    for c in &campaigns {
        if !(c.family == GameFamily::Q1 && c.product_id.ends_with("-mg1")) {
            horde_ordered.push(c);
        }
    }
    let mut horde_presets = Vec::with_capacity(horde_ordered.len());
    for c in horde_ordered {
        horde_presets.push(NativePreset {
            id: format!("{}:horde", c.id),
            product_id: c.product_id.clone(),
            label: format!("{} — Horde", c.label),
            family: c.family,
            edition: c.edition.clone(),
            mode: "singleplayer".into(),
            rules: "horde".into(),
            default_skill: c.default_skill.clone(),
            unavailable: None,
        });
    }

    // 3. Dedicated Multiplayer Hub presets across Quake, Quake II, and Quake III (Classic & Rerelease).
    let mut mp_presets = Vec::new();

    // Quake (`GameFamily::Q1`)
    for ed in ["classic", "rerelease"] {
        let id1_id = format!("q1-{ed}-id1");
        if is_installed(&id1_id) {
            mp_presets.push(NativePreset {
                id: format!("{id1_id}:dm"),
                product_id: id1_id.clone(),
                label: "Quake — Deathmatch".into(),
                family: GameFamily::Q1,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "standard".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        if ed == "classic" {
            for p in products {
                if p.installed
                    && p.family == GameFamily::Q1
                    && (p.edition == "quakeworld" || p.id.contains("quakeworld"))
                {
                    let lbl = if p.id == "q1-quakeworld" {
                        "QuakeWorld — Deathmatch".to_string()
                    } else {
                        format!("{} — Deathmatch", p.title)
                    };
                    mp_presets.push(NativePreset {
                        id: format!("{}:dm", p.id),
                        product_id: p.id.clone(),
                        label: lbl,
                        family: GameFamily::Q1,
                        edition: "classic".into(),
                        mode: "deathmatch".into(),
                        rules: "standard".into(),
                        default_skill: "1".into(),
                        unavailable: None,
                    });
                }
            }
        }
        let q1_ctf_id = format!("q1-{ed}-ctf");
        if is_installed(&q1_ctf_id) || is_installed(&id1_id) {
            let prod_id = if is_installed(&q1_ctf_id) {
                q1_ctf_id
            } else {
                id1_id.clone()
            };
            let (lbl, rules) = if ed == "classic" {
                ("Threewave Capture the Flag", "threewave")
            } else {
                ("Capture the Flag", "ctf")
            };
            mp_presets.push(NativePreset {
                id: format!("{prod_id}:{rules}"),
                product_id: prod_id,
                label: lbl.into(),
                family: GameFamily::Q1,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: rules.into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        for p in products {
            if p.installed
                && p.family == GameFamily::Q1
                && p.edition == ed
                && is_multiplayer_only_product(p)
                && !p.id.ends_with("-ctf")
                && !p.id.ends_with("-lmctf")
                && !p.id.contains("quakeworld")
            {
                mp_presets.push(NativePreset {
                    id: format!("{}:dm", p.id),
                    product_id: p.id.clone(),
                    label: p.title.clone(),
                    family: GameFamily::Q1,
                    edition: ed.into(),
                    mode: "deathmatch".into(),
                    rules: "standard".into(),
                    default_skill: "1".into(),
                    unavailable: None,
                });
            }
        }
        if is_installed(&id1_id) {
            mp_presets.push(NativePreset {
                id: format!("{id1_id}:tag"),
                product_id: id1_id.clone(),
                label: "Quake — Tag".into(),
                family: GameFamily::Q1,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "tag".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        let q1_rogue_id = format!("q1-{ed}-rogue");
        if is_installed(&q1_rogue_id) {
            mp_presets.push(NativePreset {
                id: format!("{q1_rogue_id}:tag"),
                product_id: q1_rogue_id,
                label: "Dissolution of Eternity — Tag".into(),
                family: GameFamily::Q1,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "tag".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        if is_installed(&id1_id) {
            mp_presets.push(NativePreset {
                id: format!("{id1_id}:deathball"),
                product_id: id1_id.clone(),
                label: "Quake — DeathBall".into(),
                family: GameFamily::Q1,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "deathball".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        for c in &campaigns {
            if c.family == GameFamily::Q1 && c.edition == ed {
                mp_presets.push(NativePreset {
                    id: format!("{}:coop", c.id),
                    product_id: c.product_id.clone(),
                    label: format!("{} — Co-op", c.label),
                    family: GameFamily::Q1,
                    edition: ed.into(),
                    mode: "coop".into(),
                    rules: "standard".into(),
                    default_skill: "1".into(),
                    unavailable: None,
                });
            }
        }
    }

    // Quake II (`GameFamily::Q2`)
    for ed in ["classic", "rerelease"] {
        let base_id = format!("q2-{ed}-baseq2");
        if is_installed(&base_id) {
            mp_presets.push(NativePreset {
                id: format!("{base_id}:dm"),
                product_id: base_id.clone(),
                label: "Quake II — Deathmatch".into(),
                family: GameFamily::Q2,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "standard".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        let q2_ctf_id = format!("q2-{ed}-ctf");
        if is_installed(&q2_ctf_id) || is_installed(&base_id) {
            let prod_id = if is_installed(&q2_ctf_id) {
                q2_ctf_id
            } else {
                base_id.clone()
            };
            mp_presets.push(NativePreset {
                id: format!("{prod_id}:ctf"),
                product_id: prod_id,
                label: "Quake II — Capture the Flag".into(),
                family: GameFamily::Q2,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "ctf".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        let q2_lmctf_id = format!("q2-{ed}-lmctf");
        if is_installed(&q2_lmctf_id) || is_installed(&base_id) {
            let prod_id = if is_installed(&q2_lmctf_id) {
                q2_lmctf_id
            } else {
                base_id.clone()
            };
            mp_presets.push(NativePreset {
                id: format!("{prod_id}:lmctf"),
                product_id: prod_id,
                label: "Loki's Minions CTF".into(),
                family: GameFamily::Q2,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "lmctf".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        for p in products {
            if p.installed
                && p.family == GameFamily::Q2
                && p.edition == ed
                && is_multiplayer_only_product(p)
                && !p.id.ends_with("-ctf")
                && !p.id.ends_with("-lmctf")
            {
                mp_presets.push(NativePreset {
                    id: format!("{}:dm", p.id),
                    product_id: p.id.clone(),
                    label: p.title.clone(),
                    family: GameFamily::Q2,
                    edition: ed.into(),
                    mode: "deathmatch".into(),
                    rules: "standard".into(),
                    default_skill: "1".into(),
                    unavailable: None,
                });
            }
        }
        let q2_rogue_id = format!("q2-{ed}-rogue");
        if is_installed(&q2_rogue_id) || is_installed(&base_id) {
            let (tag_prod, prefix) = if is_installed(&q2_rogue_id) {
                (q2_rogue_id, "Ground Zero")
            } else {
                (base_id.clone(), "Quake II")
            };
            mp_presets.push(NativePreset {
                id: format!("{tag_prod}:tag"),
                product_id: tag_prod.clone(),
                label: format!("{prefix} — Tag"),
                family: GameFamily::Q2,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "tag".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
            mp_presets.push(NativePreset {
                id: format!("{tag_prod}:deathball"),
                product_id: tag_prod,
                label: format!("{prefix} — DeathBall"),
                family: GameFamily::Q2,
                edition: ed.into(),
                mode: "deathmatch".into(),
                rules: "deathball".into(),
                default_skill: "1".into(),
                unavailable: None,
            });
        }
        for c in &campaigns {
            if c.family == GameFamily::Q2 && c.edition == ed {
                mp_presets.push(NativePreset {
                    id: format!("{}:coop", c.id),
                    product_id: c.product_id.clone(),
                    label: format!("{} — Co-op", c.label),
                    family: GameFamily::Q2,
                    edition: ed.into(),
                    mode: "coop".into(),
                    rules: "standard".into(),
                    default_skill: "1".into(),
                    unavailable: None,
                });
            }
        }
    }

    // Quake III (`GameFamily::Q3`)
    if is_installed("q3-baseq3") {
        for (slug, lbl, rules) in [
            ("ffa", "Quake III Arena — Free For All", "standard"),
            ("tourney", "Quake III Arena — Tournament (1v1)", "tourney"),
            ("ctf", "Quake III Arena — Capture the Flag", "ctf"),
        ] {
            mp_presets.push(NativePreset {
                id: format!("q3-baseq3:{slug}"),
                product_id: "q3-baseq3".into(),
                label: lbl.into(),
                family: GameFamily::Q3,
                edition: "classic".into(),
                mode: "deathmatch".into(),
                rules: rules.into(),
                default_skill: "2".into(),
                unavailable: None,
            });
        }
    }
    if is_installed("q3-missionpack") {
        for (slug, lbl, rules) in [
            ("ctf", "Team Arena — Capture the Flag", "ctf"),
            ("1fctf", "Team Arena — One-Flag CTF", "1fctf"),
            ("obelisk", "Team Arena — Overload", "obelisk"),
            ("harvester", "Team Arena — Harvester", "harvester"),
        ] {
            mp_presets.push(NativePreset {
                id: format!("q3-missionpack:{slug}"),
                product_id: "q3-missionpack".into(),
                label: lbl.into(),
                family: GameFamily::Q3,
                edition: "classic".into(),
                mode: "deathmatch".into(),
                rules: rules.into(),
                default_skill: "2".into(),
                unavailable: None,
            });
        }
    }
    if is_installed("q3-baseq3") {
        for (slug, lbl, rules) in [
            ("tag", "Quake III Arena — Tag", "tag"),
            ("deathball", "Quake III Arena — DeathBall", "deathball"),
        ] {
            mp_presets.push(NativePreset {
                id: format!("q3-baseq3:{slug}"),
                product_id: "q3-baseq3".into(),
                label: lbl.into(),
                family: GameFamily::Q3,
                edition: "classic".into(),
                mode: "deathmatch".into(),
                rules: rules.into(),
                default_skill: "2".into(),
                unavailable: None,
            });
        }
    }

    campaigns.extend(horde_presets);
    campaigns.extend(mp_presets);
    campaigns
}

fn scan_dir_library(dir: &PathBuf, exts: &[&str], kind: &str) -> Vec<LibraryItem> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !exts.is_empty() && !exts.iter().any(|allowed| *allowed == ext) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            out.push(LibraryItem {
                id: name.clone(),
                label: name,
                detail: kind.to_string(),
                unavailable: None,
            });
        }
    }
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

fn format_timestamp(ms: u64) -> String {
    if ms == 0 {
        return "Saved".to_string();
    }
    let secs = ms / 1000;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(secs);
    let age = now.saturating_sub(secs);
    if age < 60 {
        "Just now".to_string()
    } else if age < 3600 {
        format!("{}m ago", age / 60)
    } else if age < 86400 {
        format!("{}h ago", age / 3600)
    } else {
        format!("{}d ago", age / 86400)
    }
}

fn scancode_to_ui_key(scancode: i32) -> Option<UiKey> {
    match scancode {
        4 => Some(UiKey::CharA),
        8 => Some(UiKey::CharE),
        11 => Some(UiKey::CharH),
        24 => Some(UiKey::CharU),
        25 => Some(UiKey::CharV),
        40 => Some(UiKey::Enter),
        41 => Some(UiKey::Escape),
        42 => Some(UiKey::Backspace),
        43 => Some(UiKey::Tab),
        44 => Some(UiKey::Space),
        73 => Some(UiKey::Insert),
        74 => Some(UiKey::Home),
        75 => Some(UiKey::PageUp),
        76 => Some(UiKey::Delete),
        77 => Some(UiKey::End),
        78 => Some(UiKey::PageDown),
        79 => Some(UiKey::Right),
        80 => Some(UiKey::Left),
        81 => Some(UiKey::Down),
        82 => Some(UiKey::Up),
        224 | 228 => Some(UiKey::Control),
        225 | 229 => Some(UiKey::Shift),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_products() -> Vec<CatalogProductInfo> {
        let mut q2_skins = HashMap::new();
        q2_skins.insert("male".into(), vec!["grunt".into(), "cipher".into()]);
        let mut q3_skins = HashMap::new();
        q3_skins.insert("sarge".into(), vec!["default".into(), "krusade".into()]);
        vec![
            CatalogProductInfo {
                id: "q1-classic-id1".into(),
                title: "Quake".into(),
                family: GameFamily::Q1,
                edition: "classic".into(),
                installed: true,
                default_map: "maps/start.bsp".into(),
                maps: vec!["maps/start.bsp".into(), "maps/e1m1.bsp".into()],
                map_labels: HashMap::new(),
                models: vec!["player".into()],
                skins_by_model: HashMap::new(),
            },
            CatalogProductInfo {
                id: "q1-rerelease-id1".into(),
                title: "Quake".into(),
                family: GameFamily::Q1,
                edition: "rerelease".into(),
                installed: true,
                default_map: "maps/start.bsp".into(),
                maps: vec!["maps/start.bsp".into(), "maps/e1m1.bsp".into()],
                map_labels: HashMap::new(),
                models: vec!["player".into()],
                skins_by_model: HashMap::new(),
            },
            CatalogProductInfo {
                id: "q2-classic-baseq2".into(),
                title: "Quake II".into(),
                family: GameFamily::Q2,
                edition: "classic".into(),
                installed: true,
                default_map: "maps/base1.bsp".into(),
                maps: vec!["maps/base1.bsp".into()],
                map_labels: HashMap::new(),
                models: vec!["male".into()],
                skins_by_model: q2_skins,
            },
            CatalogProductInfo {
                id: "q3-baseq3".into(),
                title: "Quake III Arena".into(),
                family: GameFamily::Q3,
                edition: "classic".into(),
                installed: true,
                default_map: "maps/q3dm0.bsp".into(),
                maps: vec!["maps/q3dm0.bsp".into(), "maps/q3dm1.bsp".into()],
                map_labels: HashMap::new(),
                models: vec!["sarge".into()],
                skins_by_model: q3_skins,
            },
        ]
    }

    fn test_ctx(in_game: bool) -> MenuHostContext {
        MenuHostContext {
            in_game,
            active_product: "q1-classic-id1".into(),
            active_map: "maps/e1m1.bsp".into(),
            active_family: GameFamily::Q1,
            renderer_backend: "gl".into(),
            window_width: 960,
            window_height: 600,
            fullscreen: false,
            display_modes: vec![(960, 600), (1920, 1080)],
            audio_devices: vec!["Speakers".into()],
            user_root: None,
            is_hosting: false,
        }
    }

    #[test]
    fn startup_main_flow_to_play_campaigns_difficulty_and_launch() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q1-classic-id1");
        let ctx = test_ctx(false);
        assert_eq!(menus.active_menu_id(), Some(MENU_MAIN));
        // Main menu never pops on Escape.
        menus.handle_key(41, true, false, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_MAIN));

        // Activate "Play a game" (first focused button)
        menus.handle_key(40, true, false, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_FAMILY));

        // Activate "Quake" -> Campaigns
        menus.handle_key(40, true, false, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_CAMPAIGN));

        // Activate first campaign -> Difficulty
        menus.handle_key(40, true, false, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_DIFFICULTY));

        // Activate Play preset button via direct control event
        let mut out = Vec::new();
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { product, .. }) if product == "q1-classic-id1"
        ));
    }

    #[test]
    fn custom_game_character_dropdown_drives_3d_turntable_and_staged_pickers() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q2-classic-baseq2");
        let ctx = test_ctx(false);
        menus.open_for_capture("session", Some("character"), &ctx);
        let req = menus
            .desired_turntable_preview()
            .expect("character picker must supply turntable preview");
        assert_eq!(req.family, GameFamily::Q2);
        assert_eq!(req.model, "male");
        assert_eq!(req.skin, "grunt");

        // Escape closes dropdown without leaving Custom game
        menus.handle_key(41, true, false, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_SESSION));
        assert!(menus.desired_turntable_preview().is_none());
    }

    #[test]
    fn settings_and_bindings_conflict_flow_work_end_to_end() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q1-classic-id1");
        let ctx = test_ctx(false);
        menus.open_for_capture("display", None, &ctx);
        let mut out = Vec::new();
        menus.handle_slider("ui:display:gamma", 1.5, &mut out);
        assert!((menus.settings.gamma - 1.5).abs() < 1e-6);
        assert!(out
            .iter()
            .any(|e| matches!(e, MenuEffect::ApplyDisplayGamma(g) if (*g - 1.5).abs() < 1e-6)));

        // Bindings conflict detection: bind 's' (currently back) onto 'forward' -> conflict dialog!
        menus.open_for_capture("bindings", None, &ctx);
        menus.bindings_capture_target = Some(("forward".into(), None));
        menus.controller.begin_binding_capture();
        let _ = menus.handle_key(22, true, false, &ctx); // SDL scancode 22 = 's'
        assert_eq!(menus.active_menu_id(), Some(MENU_BINDINGS_CONFLICT));

        // Confirm replace
        let mut replace_out = Vec::new();
        menus.handle_button(
            MENU_BINDINGS_CONFLICT,
            "ui:bindings:replace",
            &ctx,
            &mut replace_out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_BINDINGS));
        assert_eq!(menus.settings.action_for_key("s"), Some("forward"));
    }

    #[test]
    fn pause_and_save_menus_cover_ingame_journeys() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q1-classic-id1");
        let ctx = test_ctx(true);
        menus.open_pause_menu();
        assert_eq!(menus.active_menu_id(), Some(MENU_PAUSE));
        let mut out = Vec::new();
        menus.handle_button(MENU_PAUSE, "ui:application:save", &ctx, &mut out);
        assert_eq!(menus.active_menu_id(), Some(MENU_SAVES_SAVE));
        menus.handle_button(MENU_SAVES_SAVE, "ui:saves:new", &ctx, &mut out);
        assert_eq!(menus.active_menu_id(), Some(MENU_SAVES_NAME));
        menus.handle_button(MENU_SAVES_NAME, "ui:saves:write", &ctx, &mut out);
        assert!(matches!(out.first(), Some(MenuEffect::SaveGame { .. })));

        let mut end_out = Vec::new();
        menus.handle_button(MENU_PAUSE, "ui:application:quit", &ctx, &mut end_out);
        assert!(matches!(end_out.first(), Some(MenuEffect::EndGame)));
    }

    #[test]
    fn custom_game_map_set_auto_selects_start_map_without_forcing_map_stage_and_launches_mix() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q2-classic-baseq2");
        let ctx = test_ctx(false);
        menus.open_for_capture("session", Some("mapProduct"), &ctx);
        assert!(menus.dropdown.is_some());

        // Clicking Quake in Map set must select `maps/start.bsp` automatically and close the dropdown!
        let mut out = Vec::new();
        menus.handle_button(
            MENU_SESSION,
            "ui:startup:choice:q1-classic-id1",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.custom.map_product, "q1-classic-id1");
        assert_eq!(menus.custom.map, "maps/start.bsp");
        assert!(
            menus.dropdown.is_none(),
            "selecting Map set must close dropdown instead of forcing a second map stage"
        );

        // Configure Q1 maps + Q2 monsters + Q2 movement + Q2 weapons + Q3 character and press Play
        menus.apply_custom_choice("enemies", "q2-classic-baseq2");
        menus.apply_custom_choice("movement", "q2-classic-baseq2");
        menus.apply_custom_choice("weapons", "q2-classic-baseq2");
        menus.apply_custom_choice("character", "q3-baseq3");
        menus.handle_button(MENU_SESSION, "ui:startup:play", &ctx, &mut out);
        match out.first() {
            Some(MenuEffect::LaunchGame {
                product,
                weapons_product,
                map_product,
                enemy_product,
                character_product,
                movement_spec,
                map,
                mode,
                ..
            }) => {
                assert_eq!(product, "q2-classic-baseq2");
                assert_eq!(weapons_product.as_deref(), Some("q2-classic-baseq2"));
                assert_eq!(map_product.as_deref(), Some("q1-classic-id1"));
                assert_eq!(enemy_product.as_deref(), Some("q2-classic-baseq2"));
                assert_eq!(character_product.as_deref(), Some("q3-baseq3"));
                assert_eq!(movement_spec.as_deref(), Some("q2-classic-baseq2"));
                assert_eq!(map, "maps/start.bsp");
                assert_eq!(mode, "singleplayer");
            }
            other => panic!("expected LaunchGame effect, got {other:?}"),
        }
    }

    #[test]
    fn all_campaigns_appear_in_both_classic_and_rerelease_and_separate_horde_and_multiplayer() {
        let mut prods = test_products();
        let extra_specs = [
            (
                "q1-classic-hipnotic",
                "Scourge of Armagon",
                GameFamily::Q1,
                "classic",
                "maps/start.bsp",
            ),
            (
                "q1-rerelease-hipnotic",
                "Scourge of Armagon",
                GameFamily::Q1,
                "rerelease",
                "maps/start.bsp",
            ),
            (
                "q1-classic-rogue",
                "Dissolution of Eternity",
                GameFamily::Q1,
                "classic",
                "maps/start.bsp",
            ),
            (
                "q1-rerelease-rogue",
                "Dissolution of Eternity",
                GameFamily::Q1,
                "rerelease",
                "maps/start.bsp",
            ),
            (
                "q1-classic-dopa",
                "Dimension of the Past",
                GameFamily::Q1,
                "classic",
                "maps/start.bsp",
            ),
            (
                "q1-rerelease-dopa",
                "Dimension of the Past",
                GameFamily::Q1,
                "rerelease",
                "maps/start.bsp",
            ),
            (
                "q1-classic-mg1",
                "Dimension of the Machine",
                GameFamily::Q1,
                "classic",
                "maps/mg1.bsp",
            ),
            (
                "q1-rerelease-mg1",
                "Dimension of the Machine",
                GameFamily::Q1,
                "rerelease",
                "maps/mg1.bsp",
            ),
            (
                "q1-classic-mg3",
                "Dawn of the Machine",
                GameFamily::Q1,
                "classic",
                "maps/mg3.bsp",
            ),
            (
                "q1-rerelease-mg3",
                "Dawn of the Machine",
                GameFamily::Q1,
                "rerelease",
                "maps/mg3.bsp",
            ),
            (
                "q1-classic-quake64",
                "Quake 64",
                GameFamily::Q1,
                "classic",
                "maps/start.bsp",
            ),
            (
                "q1-rerelease-quake64",
                "Quake 64",
                GameFamily::Q1,
                "rerelease",
                "maps/start.bsp",
            ),
            (
                "q1-classic-ctf",
                "Threewave Capture the Flag",
                GameFamily::Q1,
                "classic",
                "maps/ctfstart.bsp",
            ),
            (
                "q1-rerelease-ctf",
                "Capture the Flag",
                GameFamily::Q1,
                "rerelease",
                "maps/ctf1.bsp",
            ),
            (
                "q1-classic-addon-dmd",
                "Deathmatch Dimension",
                GameFamily::Q1,
                "classic",
                "maps/dmd1.bsp",
            ),
            (
                "q1-quakeworld",
                "QuakeWorld",
                GameFamily::Q1,
                "quakeworld",
                "maps/dm4.bsp",
            ),
            (
                "q2-rerelease-baseq2",
                "Quake II",
                GameFamily::Q2,
                "rerelease",
                "maps/base1.bsp",
            ),
            (
                "q2-classic-xatrix",
                "The Reckoning",
                GameFamily::Q2,
                "classic",
                "maps/xswamp.bsp",
            ),
            (
                "q2-rerelease-xatrix",
                "The Reckoning",
                GameFamily::Q2,
                "rerelease",
                "maps/xswamp.bsp",
            ),
            (
                "q2-classic-rogue",
                "Ground Zero",
                GameFamily::Q2,
                "classic",
                "maps/rmine1.bsp",
            ),
            (
                "q2-rerelease-rogue",
                "Ground Zero",
                GameFamily::Q2,
                "rerelease",
                "maps/rmine1.bsp",
            ),
            (
                "q2-classic-mg2",
                "Call of the Machine",
                GameFamily::Q2,
                "classic",
                "maps/mguhub.bsp",
            ),
            (
                "q2-rerelease-mg2",
                "Call of the Machine",
                GameFamily::Q2,
                "rerelease",
                "maps/mguhub.bsp",
            ),
            (
                "q2-classic-n64",
                "Quake II 64",
                GameFamily::Q2,
                "classic",
                "maps/q64/rtest.bsp",
            ),
            (
                "q2-rerelease-n64",
                "Quake II 64",
                GameFamily::Q2,
                "rerelease",
                "maps/q64/rtest.bsp",
            ),
            (
                "q2-classic-ctf",
                "Capture the Flag",
                GameFamily::Q2,
                "classic",
                "maps/q2ctf1.bsp",
            ),
            (
                "q2-rerelease-ctf",
                "Capture the Flag",
                GameFamily::Q2,
                "rerelease",
                "maps/q2ctf1.bsp",
            ),
            (
                "q2-classic-lmctf",
                "Loki's Minions CTF",
                GameFamily::Q2,
                "classic",
                "maps/lmctf09.bsp",
            ),
            (
                "q2-rerelease-lmctf",
                "Loki's Minions CTF",
                GameFamily::Q2,
                "rerelease",
                "maps/lmctf09.bsp",
            ),
            (
                "q3-missionpack",
                "Team Arena",
                GameFamily::Q3,
                "classic",
                "maps/mpq3ctf1.bsp",
            ),
        ];
        // Add DM maps to `q1-classic-id1` and `q2-classic-baseq2` to verify DM vs Co-op map selection
        prods[0].maps.push("maps/dm3.bsp".into());
        prods[2].maps.push("maps/q2dm1.bsp".into());
        for (id, title, family, edition, def_map) in extra_specs {
            let mut maps = vec![def_map.to_string()];
            if id.ends_with("-mg1") {
                maps.push("maps/horde1.bsp".into());
            }
            let models = match family {
                GameFamily::Q1 => vec!["player".into()],
                GameFamily::Q2 => vec!["male".into()],
                GameFamily::Q3 => vec!["james".into()],
            };
            prods.push(CatalogProductInfo {
                id: id.into(),
                title: title.into(),
                family,
                edition: edition.into(),
                installed: true,
                default_map: def_map.into(),
                maps,
                map_labels: HashMap::new(),
                models,
                skins_by_model: HashMap::new(),
            });
        }

        let mut menus = AnthologyMenus::new(prods, AllSettings::default(), "q2-rerelease-baseq2");
        let ctx = test_ctx(false);

        // 1. ALL Q1 & Q2 campaigns (`dopa`, `mg1`, `mg3`, `quake64`, `mg2`, `n64`) appear in BOTH Classic AND Rerelease,
        //    and ZERO multiplayer/Horde modes clutter `native_campaigns()`!
        menus.native_family = GameFamily::Q1;
        menus.native_edition = "classic".into();
        let q1_classic: Vec<(&str, &str)> = menus
            .native_campaigns()
            .into_iter()
            .map(|p| (p.product_id.as_str(), p.label.as_str()))
            .collect();
        let q1_classic_ids: Vec<&str> = q1_classic.iter().map(|(id, _)| *id).collect();
        for expected in [
            "q1-classic-id1",
            "q1-classic-hipnotic",
            "q1-classic-rogue",
            "q1-classic-dopa",
            "q1-classic-mg1",
            "q1-classic-mg3",
            "q1-classic-quake64",
        ] {
            assert!(
                q1_classic_ids.contains(&expected),
                "missing {expected} from Classic Q1 campaigns: {q1_classic_ids:?}"
            );
        }
        for (pid, lbl) in &q1_classic {
            let low = lbl.to_ascii_lowercase();
            assert!(
                !low.contains("tag")
                    && !low.contains("deathball")
                    && !low.contains("capture the flag")
                    && !low.contains("horde")
                    && !low.contains("deathmatch")
                    && !pid.contains("quakeworld")
                    && !pid.ends_with("-ctf"),
                "unexpected non-campaign entry in Q1 campaigns: {pid} ({lbl})"
            );
        }

        menus.native_edition = "rerelease".into();
        let q1_rr_ids: Vec<&str> = menus
            .native_campaigns()
            .into_iter()
            .map(|p| p.product_id.as_str())
            .collect();
        for expected in [
            "q1-rerelease-id1",
            "q1-rerelease-dopa",
            "q1-rerelease-mg1",
            "q1-rerelease-mg3",
            "q1-rerelease-quake64",
        ] {
            assert!(
                q1_rr_ids.contains(&expected),
                "missing {expected} from Rerelease Q1"
            );
        }

        menus.native_family = GameFamily::Q2;
        menus.native_edition = "classic".into();
        let q2_classic_ids: Vec<&str> = menus
            .native_campaigns()
            .into_iter()
            .map(|p| p.product_id.as_str())
            .collect();
        for expected in [
            "q2-classic-baseq2",
            "q2-classic-xatrix",
            "q2-classic-rogue",
            "q2-classic-mg2",
            "q2-classic-n64",
        ] {
            assert!(
                q2_classic_ids.contains(&expected),
                "missing {expected} from Classic Q2"
            );
        }
        assert!(!q2_classic_ids.contains(&"q2-classic-ctf"));
        assert!(!q2_classic_ids_contains_mp(&q2_classic_ids));

        menus.native_edition = "rerelease".into();
        let q2_rr_ids: Vec<&str> = menus
            .native_campaigns()
            .into_iter()
            .map(|p| p.product_id.as_str())
            .collect();
        for expected in [
            "q2-rerelease-baseq2",
            "q2-rerelease-mg2",
            "q2-rerelease-n64",
        ] {
            assert!(
                q2_rr_ids.contains(&expected),
                "missing {expected} from Rerelease Q2"
            );
        }

        // Launching Classic Dimension of the Past MUST launch `q1-classic-dopa` (never redirected to rerelease)!
        menus.native_family = GameFamily::Q1;
        menus.native_edition = "classic".into();
        let mut out = Vec::new();
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:preset:q1-classic-dopa",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_DIFFICULTY));
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { product, mode, rules, .. })
                if product == "q1-classic-dopa" && mode == "singleplayer" && rules == "standard"
        ));

        // 2. Unified `MENU_HORDE` exposes Horde Mode across Quake, Quake II, AND Quake III in Classic & Rerelease!
        menus.open_for_capture("horde", None, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_HORDE));
        menus.native_edition = "classic".into();
        menus.horde_family = GameFamily::Q1;
        let q1_horde = menus.horde_presets();
        assert_eq!(
            q1_horde.first().map(|p| p.product_id.as_str()),
            Some("q1-classic-mg1"),
            "Dimension of the Machine must appear first in Q1 Horde"
        );
        assert!(q1_horde.iter().any(|p| p.product_id == "q1-classic-id1"));
        menus.native_edition = "rerelease".into();
        assert!(menus
            .horde_presets()
            .iter()
            .any(|p| p.product_id == "q1-rerelease-mg1"));
        menus.horde_family = GameFamily::Q2;
        assert!(menus
            .horde_presets()
            .iter()
            .any(|p| p.product_id == "q2-rerelease-baseq2"));
        menus.horde_family = GameFamily::Q3;
        let q3_horde = menus.horde_presets();
        assert!(q3_horde.iter().any(|p| p.product_id == "q3-baseq3"));
        assert!(q3_horde.iter().any(|p| p.product_id == "q3-missionpack"));

        // Launching Q3 Horde opens `MENU_NATIVE_DIFFICULTY` with `mode == "singleplayer"` and `rules == "horde"`!
        out.clear();
        menus.handle_button(
            MENU_HORDE,
            "ui:startup:preset:q3-baseq3:horde",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_DIFFICULTY));
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { product, mode, rules, .. })
                if product == "q3-baseq3" && mode == "singleplayer" && rules == "horde"
        ));

        // 3. Dedicated `MENU_MULTIPLAYER` exposes all Multiplayer games & modes across Q1, Q2, and Q3!
        menus.open_for_capture("multiplayer", None, &ctx);
        assert_eq!(menus.active_menu_id(), Some(MENU_MULTIPLAYER));
        menus.native_edition = "classic".into();
        menus.mp_family = GameFamily::Q1;
        let q1_mp_labels: Vec<&str> = menus
            .multiplayer_presets()
            .into_iter()
            .map(|p| p.label.as_str())
            .collect();
        for expected_lbl in [
            "Quake — Deathmatch",
            "QuakeWorld — Deathmatch",
            "Threewave Capture the Flag",
            "Deathmatch Dimension",
            "Quake — Tag",
            "Dissolution of Eternity — Tag",
            "Quake — DeathBall",
            "Quake — Co-op",
        ] {
            assert!(
                q1_mp_labels.contains(&expected_lbl),
                "missing {expected_lbl:?} from Q1 Multiplayer: {q1_mp_labels:?}"
            );
        }

        // Verify Q1 Deathmatch picks `maps/dm3.bsp` while Q1 Co-op picks `maps/start.bsp`!
        out.clear();
        menus.handle_button(
            MENU_MULTIPLAYER,
            "ui:startup:preset:q1-classic-id1:dm",
            &ctx,
            &mut out,
        );
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { map, mode, rules, .. })
                if map == "maps/dm3.bsp" && mode == "deathmatch" && rules == "standard"
        ));
        out.clear();
        menus.handle_button(
            MENU_MULTIPLAYER,
            "ui:startup:preset:q1-classic-id1:coop",
            &ctx,
            &mut out,
        );
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { map, mode, rules, .. })
                if map == "maps/start.bsp" && mode == "coop" && rules == "standard"
        ));

        menus.mp_family = GameFamily::Q2;
        let q2_mp_labels: Vec<&str> = menus
            .multiplayer_presets()
            .into_iter()
            .map(|p| p.label.as_str())
            .collect();
        for expected_lbl in [
            "Quake II — Deathmatch",
            "Quake II — Capture the Flag",
            "Loki's Minions CTF",
            "Ground Zero — Tag",
            "Ground Zero — DeathBall",
            "Quake II — Co-op",
        ] {
            assert!(
                q2_mp_labels.contains(&expected_lbl),
                "missing {expected_lbl:?} from Q2 Multiplayer: {q2_mp_labels:?}"
            );
        }

        menus.mp_family = GameFamily::Q3;
        let q3_mp_rules: Vec<&str> = menus
            .multiplayer_presets()
            .into_iter()
            .map(|p| p.rules.as_str())
            .collect();
        for expected_rule in [
            "standard",
            "tourney",
            "ctf",
            "1fctf",
            "obelisk",
            "harvester",
            "tag",
            "deathball",
        ] {
            assert!(
                q3_mp_rules.contains(&expected_rule),
                "missing rule {expected_rule} from Q3 Multiplayer: {q3_mp_rules:?}"
            );
        }

        // 4. Unrestricted Custom Game (`MENU_SESSION`):
        //    - Any monster roster on Q3 maps AND Q3 bots on Q1/Q2 maps (never reset!)
        //    - All 6 movement physics profiles visible at once (including Q2 64 & Q2 Rerelease 40Hz)
        //    - All 11 engine rulesets available and PvP rules imply `"deathmatch"`
        //    - QuakeWorld visible in dropdown under both Classic and Rerelease toggles
        menus.open_for_capture("session", None, &ctx);
        let rows = menus.custom_rows();
        let prod_row = rows.iter().find(|r| r.id == "product").unwrap();
        for ed in [Some("classic"), Some("rerelease")] {
            let entries = dropdown_entries(prod_row, ed, &[]);
            assert!(
                entries
                    .iter()
                    .any(|e| matches!(e, DropdownEntry::Choice(c) if c.id == "q1-quakeworld")),
                "q1-quakeworld must remain visible in Custom Game dropdown when edition={ed:?}"
            );
        }

        let mv_row = rows.iter().find(|r| r.id == "movement").unwrap();
        let char_row = rows.iter().find(|r| r.id == "character").unwrap();
        let char_ids: Vec<&str> = char_row.choices.iter().map(|c| c.id.as_str()).collect();
        for expected_char in [
            "q1-classic-id1",
            "q1-quakeworld",
            "q2-classic-baseq2",
            "q2-classic-xatrix",
            "q2-classic-rogue",
            "q2-classic-ctf",
            "q3-baseq3",
            "q3-missionpack",
        ] {
            assert!(
                char_ids.contains(&expected_char),
                "missing character source {expected_char}: {char_ids:?}"
            );
        }
        let mv_ids: Vec<&str> = mv_row.choices.iter().map(|c| c.id.as_str()).collect();
        for expected_mv in [
            "q1-classic-id1",
            "q1-quakeworld",
            "q2-classic-baseq2",
            "q2-rerelease-baseq2",
            "q2-rerelease-n64",
            "q3-baseq3",
        ] {
            assert!(
                mv_ids.contains(&expected_mv),
                "missing movement profile {expected_mv}: {mv_ids:?}"
            );
        }
        assert!(mv_row.choices.iter().all(|c| c.edition.is_none()));

        let rules_row = rows.iter().find(|r| r.id == "rules").unwrap();
        let rule_ids: Vec<&str> = rules_row.choices.iter().map(|c| c.id.as_str()).collect();
        for expected_rule in [
            "standard",
            "horde",
            "ctf",
            "threewave",
            "lmctf",
            "1fctf",
            "obelisk",
            "harvester",
            "tourney",
            "tag",
            "deathball",
        ] {
            assert!(
                rule_ids.contains(&expected_rule),
                "missing custom game rule {expected_rule}: {rule_ids:?}"
            );
        }

        // Put Hipnotic monsters on a Q3 map -> must NOT be reset or restricted!
        menus.apply_custom_choice("enemies", "q1-classic-hipnotic");
        menus.apply_custom_choice("mapProduct", "q3-baseq3");
        assert_eq!(menus.custom.enemies, "q1-classic-hipnotic");
        let q3_enemy_choices = menus
            .custom_rows()
            .into_iter()
            .find(|r| r.id == "enemies")
            .unwrap()
            .choices;
        assert!(q3_enemy_choices
            .iter()
            .any(|c| c.id == "q1-classic-hipnotic"));
        assert!(q3_enemy_choices.iter().any(|c| c.id == "q3-missionpack"));

        // Put Team Arena bots on a Q1 map -> must NOT be reset!
        menus.apply_custom_choice("enemies", "q3-missionpack");
        menus.apply_custom_choice("mapProduct", "q1-classic-id1");
        assert_eq!(menus.custom.enemies, "q3-missionpack");
        menus.apply_custom_choice("rules", "harvester");
        out.clear();
        menus.handle_button(MENU_SESSION, "ui:startup:play", &ctx, &mut out);
        match out.first() {
            Some(MenuEffect::LaunchGame {
                map_product,
                enemy_product,
                mode,
                rules,
                ..
            }) => {
                assert_eq!(map_product.as_deref(), Some("q1-classic-id1"));
                assert_eq!(enemy_product.as_deref(), Some("q3-missionpack"));
                assert_eq!(mode, "deathmatch");
                assert_eq!(rules, "harvester");
            }
            other => panic!("expected LaunchGame, got {other:?}"),
        }

        // Also verify `enemies == "native"` still matches base product edition across Classic/Rerelease
        menus.apply_custom_choice("product", "q2-rerelease-baseq2");
        menus.apply_custom_choice("mapProduct", "q2-classic-baseq2");
        menus.apply_custom_choice("weapons", "q1-classic-id1");
        menus.apply_custom_choice("enemies", "native");
        menus.apply_custom_choice("rules", "standard");
        menus.apply_custom_choice("mode", "singleplayer");
        menus.apply_custom_choice("grapple", "slot");
        menus.apply_custom_choice("seats", "2");
        out.clear();
        menus.handle_button(MENU_SESSION, "ui:startup:play", &ctx, &mut out);
        match out.first() {
            Some(MenuEffect::LaunchGame {
                product,
                weapons_product,
                map_product,
                enemy_product,
                grapple,
                seats,
                ..
            }) => {
                assert_eq!(product, "q2-rerelease-baseq2");
                assert_eq!(weapons_product.as_deref(), Some("q1-classic-id1"));
                assert_eq!(map_product.as_deref(), Some("q2-classic-baseq2"));
                assert_eq!(enemy_product.as_deref(), Some("q2-rerelease-baseq2"));
                assert!(*grapple);
                assert_eq!(*seats, 2);
            }
            other => panic!("expected LaunchGame, got {other:?}"),
        }
    }

    fn q2_classic_ids_contains_mp(ids: &[&str]) -> bool {
        ids.iter()
            .any(|id| id.ends_with("-ctf") || id.ends_with("-lmctf"))
    }

    #[test]
    fn custom_game_weapon_and_monster_dropdowns_drive_3d_turntable_and_balance_preset() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q2-classic-baseq2");
        let ctx = test_ctx(false);

        // Weapons dropdown -> Weapon 3D turntable preview
        menus.open_for_capture("session", Some("weapons"), &ctx);
        let wreq = menus
            .desired_turntable_preview()
            .expect("weapons picker must supply 3D weapon turntable preview");
        assert_eq!(wreq.preview_kind, TurntablePreviewKind::Weapon);
        assert_eq!(wreq.family, GameFamily::Q2);

        // Monsters dropdown -> Monster 3D turntable preview
        menus.open_for_capture("session", Some("enemies"), &ctx);
        let mreq = menus
            .desired_turntable_preview()
            .expect("monsters picker must supply 3D monster turntable preview");
        assert_eq!(mreq.preview_kind, TurntablePreviewKind::Monster);
        assert_eq!(mreq.family, GameFamily::Q2);

        // Balance preset defaults to authentic and toggles cleanly to normalized
        assert_eq!(menus.settings.balance_preset, "authentic");
        let mut out = Vec::new();
        menus.handle_choice("ui:startup:balancePreset", "normalized", &mut out);
        assert_eq!(menus.settings.balance_preset, "normalized");
        assert!(out
            .iter()
            .any(|e| matches!(e, MenuEffect::ApplyPlayerSettings)));
        assert!(out.iter().any(|e| matches!(e, MenuEffect::PersistSettings)));
    }

    #[test]
    fn video_audio_and_accessibility_part3_and_4_settings_apply_live() {
        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q1-classic-id1");
        let ctx = test_ctx(false);

        // Video preset: classic default -> modern switches on modern toggles
        assert_eq!(menus.settings.visual_preset, "classic");
        assert!(!menus.settings.bloom);
        let mut out = Vec::new();
        menus.handle_choice("ui:video:visual-preset", "modern", &mut out);
        assert_eq!(menus.settings.visual_preset, "modern");
        assert!((menus.settings.anisotropy - 16.0).abs() < 1e-6);
        assert!(menus.settings.msaa);
        assert!(menus.settings.bloom);
        assert!(menus.settings.smooth_anim);
        assert!(menus.settings.dynamic_shadows);
        assert!(out
            .iter()
            .any(|e| matches!(e, MenuEffect::ApplyPlayerSettings)));

        // HUD style + Audio opt-ins + Accessibility controls
        out.clear();
        menus.handle_choice("ui:video:hud-style", "compact", &mut out);
        menus.handle_toggle("ui:audio:spatial-hrtf", true, &mut out);
        menus.handle_toggle("ui:audio:efx-reverb", true, &mut out);
        menus.handle_choice("ui:a11y:crosshair-style", "chevron", &mut out);
        menus.handle_choice("ui:a11y:crosshair-color", "cyan", &mut out);
        menus.handle_slider("ui:a11y:view-bob", 0.5, &mut out);
        menus.handle_slider("ui:a11y:screen-shake", 0.25, &mut out);
        assert_eq!(menus.settings.hud_style, "compact");
        assert!(menus.settings.spatial_hrtf);
        assert!(menus.settings.efx_reverb);
        assert_eq!(menus.settings.crosshair_style, "chevron");
        assert_eq!(menus.settings.crosshair_color, "cyan");
        assert!((menus.settings.view_bob - 0.5).abs() < 1e-6);
        assert!((menus.settings.screen_shake - 0.25).abs() < 1e-6);
        assert!(out
            .iter()
            .any(|e| matches!(e, MenuEffect::ApplyPlayerSettings)));

        // Verify all three menus build cleanly with the new controls present
        let vmenu = menus.build_menu(MENU_SETTINGS_VIDEO, &ctx);
        assert!(vmenu
            .controls
            .iter()
            .any(|c| c.id == "ui:video:visual-preset"));
        assert!(vmenu.controls.iter().any(|c| c.id == "ui:video:hud-style"));
        let smenu = menus.build_menu(MENU_SOUND, &ctx);
        assert!(smenu
            .controls
            .iter()
            .any(|c| c.id == "ui:audio:spatial-hrtf"));
        assert!(smenu.controls.iter().any(|c| c.id == "ui:audio:efx-reverb"));
        let amenu = menus.build_menu(MENU_SETTINGS_ACCESSIBILITY, &ctx);
        assert!(amenu
            .controls
            .iter()
            .any(|c| c.id == "ui:a11y:crosshair-style"));
        assert!(amenu.controls.iter().any(|c| c.id == "ui:a11y:view-bob"));
        assert!(amenu
            .controls
            .iter()
            .any(|c| c.id == "ui:a11y:screen-shake"));
    }

    #[test]
    fn load_game_detects_ppm_save_thumbnails() {
        let tmp =
            std::env::temp_dir().join(format!("quake-anthology-thumb-test-{}", std::process::id()));
        let saves_dir = tmp.join("saves");
        let _ = std::fs::create_dir_all(&saves_dir);
        let _ = std::fs::write(
            saves_dir.join("slot1.json"),
            r#"{"label":"Quick Save","map":"maps/e1m1.bsp","product":"q1-classic-id1"}"#,
        );
        let _ = std::fs::write(saves_dir.join("slot1.ppm"), b"P6\n160 100\n255\n");

        let mut menus =
            AnthologyMenus::new(test_products(), AllSettings::default(), "q1-classic-id1");
        menus.refresh_saves(tmp.to_str());
        assert_eq!(menus.saves.len(), 1);
        assert!(menus.saves[0].has_thumbnail);
        assert_eq!(menus.saves[0].thumbnail_dims, Some((160, 100)));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn unified_game_setup_supports_qdoom_horde_q2_rerelease_horde_and_customize_prefill() {
        let mut prods = test_products();
        prods.push(CatalogProductInfo {
            id: "q1-classic-addon-qdoom".into(),
            title: "QDOOM".into(),
            family: GameFamily::Q1,
            edition: "classic".into(),
            installed: true,
            default_map: "maps/start.bsp".into(),
            maps: vec!["maps/start.bsp".into(), "maps/e1m1_q1.bsp".into()],
            map_labels: HashMap::new(),
            models: vec!["player".into()],
            skins_by_model: HashMap::new(),
        });
        prods.push(CatalogProductInfo {
            id: "q1-rerelease-addon-qdoom".into(),
            title: "QDOOM".into(),
            family: GameFamily::Q1,
            edition: "rerelease".into(),
            installed: true,
            default_map: "maps/start.bsp".into(),
            maps: vec!["maps/start.bsp".into(), "maps/e1m1_q1.bsp".into()],
            map_labels: HashMap::new(),
            models: vec!["player".into()],
            skins_by_model: HashMap::new(),
        });
        prods.push(CatalogProductInfo {
            id: "q2-rerelease-baseq2".into(),
            title: "Quake II".into(),
            family: GameFamily::Q2,
            edition: "rerelease".into(),
            installed: true,
            default_map: "maps/base1.bsp".into(),
            maps: vec!["maps/base1.bsp".into(), "maps/q2dm1.bsp".into()],
            map_labels: HashMap::new(),
            models: vec!["male".into()],
            skins_by_model: HashMap::new(),
        });

        let mut menus = AnthologyMenus::new(prods, AllSettings::default(), "q1-classic-id1");
        let ctx = MenuHostContext {
            in_game: false,
            active_product: "q1-classic-id1".into(),
            active_map: "maps/start.bsp".into(),
            active_family: GameFamily::Q1,
            renderer_backend: "gl".into(),
            window_width: 1280,
            window_height: 720,
            fullscreen: false,
            display_modes: vec![],
            audio_devices: vec![],
            user_root: None,
            is_hosting: false,
        };
        let mut out = Vec::new();

        // 1. Play a game -> Add-ons -> QDOOM -> Game setup -> Mode = Horde -> launches QDOOM Horde on e1m1_q1!
        menus.handle_button(MENU_MAIN, "ui:startup:play-game", &ctx, &mut out);
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_FAMILY));
        let fam_menu = menus.build_menu(MENU_NATIVE_FAMILY, &ctx);
        assert!(
            fam_menu
                .controls
                .iter()
                .any(|c| c.id == "ui:startup:game:addons"),
            "Play a game must expose Add-ons directly"
        );
        assert!(
            !fam_menu.controls.iter().any(|c| c.id == "ui:startup:horde"),
            "Play a game must not duplicate separate Horde preset list"
        );

        menus.handle_button(MENU_NATIVE_FAMILY, "ui:startup:game:addons", &ctx, &mut out);
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_CAMPAIGN));
        // Add-ons with both Classic & Rerelease editions must NEVER duplicate: 1 entry per add-on + edition toggle!
        let classic_addons = menus.native_pack_presets();
        assert_eq!(
            classic_addons.iter().filter(|p| p.label == "QDOOM").count(),
            1,
            "QDOOM must appear exactly once in Classic Add-ons"
        );
        assert!(classic_addons
            .iter()
            .any(|p| p.product_id == "q1-classic-addon-qdoom"));
        let addon_menu = menus.build_menu(MENU_NATIVE_CAMPAIGN, &ctx);
        assert!(addon_menu
            .controls
            .iter()
            .any(|c| c.id == "ui:startup:edition-rerelease"));
        // Switching Add-ons to Rerelease selects `q1-rerelease-addon-qdoom` (still 1 entry, zero duplicates),
        // then switch back to Classic to continue testing Classic QDOOM Horde.
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:edition-rerelease",
            &ctx,
            &mut out,
        );
        let rr_addons = menus.native_pack_presets();
        assert_eq!(
            rr_addons.iter().filter(|p| p.label == "QDOOM").count(),
            1,
            "QDOOM must appear exactly once in Rerelease Add-ons"
        );
        assert!(rr_addons
            .iter()
            .any(|p| p.product_id == "q1-rerelease-addon-qdoom"));
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:edition-classic",
            &ctx,
            &mut out,
        );

        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:preset:q1-classic-addon-qdoom",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_DIFFICULTY));
        // Switch Mode to Horde -> auto-selects non-start map `maps/e1m1_q1.bsp`!
        menus.handle_choice("ui:startup:launch-mode", "horde", &mut out);
        assert_eq!(menus.native_launch_mode, "horde");
        assert_eq!(menus.native_arena.as_deref(), Some("maps/e1m1_q1.bsp"));

        out.clear();
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { product, map, mode, rules, .. })
                if product == "q1-classic-addon-qdoom"
                    && map == "maps/e1m1_q1.bsp"
                    && mode == "singleplayer"
                    && rules == "horde"
        ));

        // 2. Customize (Mix & Match) pre-fills Custom Game with exact QDOOM Horde selections!
        out.clear();
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:customize-preset",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_SESSION));
        assert_eq!(menus.custom.product, "q1-classic-addon-qdoom");
        assert_eq!(menus.custom.map_product, "q1-classic-addon-qdoom");
        assert_eq!(menus.custom.map, "maps/e1m1_q1.bsp");
        assert_eq!(menus.custom.rules, "horde");

        // 3. Play a game -> Quake II -> Rerelease -> Quake II -> Mode = Horde -> launches Q2 Rerelease Horde!
        menus.handle_button(MENU_MAIN, "ui:startup:play-game", &ctx, &mut out);
        menus.handle_button(MENU_NATIVE_FAMILY, "ui:startup:game:q2", &ctx, &mut out);
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:edition-rerelease",
            &ctx,
            &mut out,
        );
        assert!(menus
            .native_pack_presets()
            .iter()
            .any(|p| p.product_id == "q2-rerelease-baseq2"));
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:preset:q2-rerelease-baseq2",
            &ctx,
            &mut out,
        );
        menus.handle_choice("ui:startup:launch-mode", "horde", &mut out);
        out.clear();
        menus.handle_button(
            MENU_NATIVE_DIFFICULTY,
            "ui:startup:play-preset",
            &ctx,
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(MenuEffect::LaunchGame { product, map, mode, rules, .. })
                if product == "q2-rerelease-baseq2"
                    && map == "maps/q2dm1.bsp"
                    && mode == "singleplayer"
                    && rules == "horde"
        ));

        // 4. Multiplayer -> Offline bot match pre-selects Deathmatch in Game setup!
        menus.handle_button(MENU_MAIN, "ui:startup:multiplayer", &ctx, &mut out);
        assert_eq!(menus.active_menu_id(), Some(MENU_MULTIPLAYER));
        menus.handle_button(
            MENU_MULTIPLAYER,
            "ui:startup:quick-skirmish",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_FAMILY));
        menus.handle_button(MENU_NATIVE_FAMILY, "ui:startup:game:q2", &ctx, &mut out);
        menus.handle_button(
            MENU_NATIVE_CAMPAIGN,
            "ui:startup:preset:q2-rerelease-baseq2",
            &ctx,
            &mut out,
        );
        assert_eq!(menus.active_menu_id(), Some(MENU_NATIVE_DIFFICULTY));
        assert_eq!(menus.native_launch_mode, "deathmatch");
        assert_eq!(menus.native_arena.as_deref(), Some("maps/q2dm1.bsp"));
    }
}
