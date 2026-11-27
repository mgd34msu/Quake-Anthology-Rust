// SPDX-License-Identifier: GPL-2.0-or-later
//! Live multi-language guest mod supervisor bridge (`--mod`, `--progs`,
//! `--q2-game`, `--qvm`, `--vm-game`, `--weapon-behavior`).
//!
//! Wraps [`quake_guest::concurrent_supervisor::ConcurrentGuestSupervisor`] with
//! filesystem / `.pak` / `.pk3` auto-discovery so QuakeC `.dat`, Quake II PE
//! `.dll` (x86 API v3 & x64 API v2023), Quake II LP64 ELF `.so` / C-ABI, and
//! Quake III `.qvm` / native `qagame*.so` mods execute concurrently in
//! deterministic `Observe -> Transform -> Replace` order with authoritative
//! `guest_owned_entity_ids` deduplication against the base simulation.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use quake_content::archive_open::open_archive_file;
use quake_formats::PakReader;
use quake_guest::concurrent_supervisor::{
    ConcurrentGuestRuntime, ConcurrentGuestSupervisor, GuestHostEvent, GuestLanguage,
    ModCompositionMode, OpenSpaceTraceHost, Q2CAbiGuestRuntime, Q2CAbiTickFn, Q3NativeGuestRuntime,
    Q3QvmGuestRuntime, QuakeCGuestRuntime, SharedEntity, SharedTraceHost, SupervisorTickReport,
};
use quake_guest::native_so::{
    detect_guest_module_format, GuestModuleFormat, NativeQ2Library, NativeQ3Library,
    Q2_CLASSIC_API_VERSION, Q2_RERELEASE_API_VERSION,
};
use quake_guest::q2_emulated_dll::EmulatedQ2DllHost;
use quake_guest::qc_builtins::QcHostKind;
use quake_guest::qc_entities::{QcEntityLayout, QcEntityMemory};
use quake_guest::qc_machine::QcMachine;
use quake_guest::qc_program::load_qc_program;
use quake_guest::qvm_module::QvmSemantics;

/// Default instruction budget per emulated Q2 PE `.dll` call.
const DEFAULT_PE_INSTRUCTION_BUDGET: u64 = 1_000_000;
/// Default entity slot capacity allocated for QuakeC `QcMachine` guests.
const DEFAULT_QC_ENTITY_CAPACITY: usize = 600;

/// Per-weapon-slot trajectory/behavior override loaded from `--weapon-behavior`
/// JSON documents or preset strings.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorOverride {
    pub slot: u8,
    pub id: String,
    pub role: String,
    pub damage_scale: f32,
    pub fire_rate_scale: f32,
    pub projectile_speed: Option<f32>,
    pub splash_radius: Option<f32>,
    pub ammo_per_shot: Option<u8>,
}

impl Default for WeaponBehaviorOverride {
    fn default() -> Self {
        Self {
            slot: 0,
            id: String::new(),
            role: "standard".to_string(),
            damage_scale: 1.0,
            fire_rate_scale: 1.0,
            projectile_speed: None,
            splash_radius: None,
            ammo_per_shot: None,
        }
    }
}

/// Host entity state projected into the concurrent supervisor before each tick.
#[derive(Clone, Debug, PartialEq)]
pub struct HostEntitySnapshot {
    pub id: u32,
    pub in_use: bool,
    pub classname: String,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub angles: [f32; 3],
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub health: f32,
    pub max_health: f32,
    pub armor: f32,
    pub solid: u32,
    pub flags: u32,
    pub effects: u32,
    pub model_index: i32,
    pub frame: i32,
    pub skin: i32,
    pub owner_id: Option<u32>,
}

impl HostEntitySnapshot {
    /// Construct a default in-use host entity snapshot.
    pub fn new(id: u32, classname: impl Into<String>) -> Self {
        Self {
            id,
            in_use: true,
            classname: classname.into(),
            origin: [0.0; 3],
            velocity: [0.0; 3],
            angles: [0.0; 3],
            mins: [-16.0, -16.0, -24.0],
            maxs: [16.0, 16.0, 32.0],
            health: 100.0,
            max_health: 100.0,
            armor: 0.0,
            solid: 0,
            flags: 0,
            effects: 0,
            model_index: 0,
            frame: 0,
            skin: 0,
            owner_id: None,
        }
    }
}

/// Per-seat/player user command fed into the supervisor on each tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeUserCmd {
    /// Entity ID representing the player/seat (slot 1 for seat 0 by default).
    pub entity_id: u32,
    pub msec: u8,
    pub angles: [f32; 3],
    pub forward_move: f32,
    pub side_move: f32,
    pub up_move: f32,
    pub buttons: u32,
    pub impulse: u8,
}

/// Post-tick synchronized world output returned to the host simulation/renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeSyncOutput {
    pub entities: Vec<SharedEntity>,
    /// Authoritative set of entity IDs owned/mutated by guest mods. The base
    /// simulation skips stepping and duplicate rendering for every ID in this set.
    pub guest_owned_entity_ids: BTreeSet<u32>,
    pub replaced_base_simulation: bool,
}

/// Metadata describing a discovered mod source mounted into the bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedModRecord {
    pub mod_id: String,
    pub source_path: String,
    pub language: GuestLanguage,
    pub composition: ModCompositionMode,
}

/// Launch configuration for [`LiveModSupervisorBridge::from_config`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModBridgeConfig {
    /// Directories, `.pak`, `.pk3`, `.kpf`, or loose guest binary paths from `--mod`.
    pub mod_paths: Vec<String>,
    /// Explicit QuakeC `.dat` paths from `--progs`.
    pub progs_paths: Vec<String>,
    /// Explicit Quake II `.dll`/`.so`/`.dylib` paths from `--q2-game`.
    pub q2_game_paths: Vec<String>,
    /// Explicit Quake III `.qvm` paths from `--qvm`.
    pub qvm_paths: Vec<String>,
    /// id's `vm_game`: `0` = native `qagame*.so`, `1` = interpreted QVM, `2` = compiled QVM.
    pub vm_game: Option<u8>,
    /// `--weapon-behavior` JSON file paths, inline JSON objects, or `PRODUCT/ID` presets.
    pub weapon_behaviors: Vec<String>,
    /// Strict Classic Q1 isolation: defaults to `false` (`QcHostKind::NetQuake` `#1..=#78`).
    /// Only set `true` for Quake Rerelease (`#1..=#92`) or explicit rerelease opt-in.
    pub allow_rerelease_qc: bool,
    /// Use `QcHostKind::QuakeWorld` when launching QuakeWorld (`qwprogs.dat`).
    pub is_quakeworld: bool,
}

impl ModBridgeConfig {
    /// Determine the strict QuakeC builtin host kind for this launch config.
    pub fn resolved_qc_host_kind(&self) -> QcHostKind {
        if self.allow_rerelease_qc {
            QcHostKind::Rerelease
        } else if self.is_quakeworld {
            QcHostKind::QuakeWorld
        } else {
            QcHostKind::NetQuake
        }
    }
}

/// Live bridge orchestrating [`ConcurrentGuestSupervisor`], multi-mod archive
/// discovery, usercmd injection, weapon-behavior slot overrides, and
/// `guest_owned_entity_ids` deduplication.
pub struct LiveModSupervisorBridge {
    supervisor: ConcurrentGuestSupervisor,
    vm_game: u8,
    qc_host_kind: QcHostKind,
    mounted: Vec<MountedModRecord>,
    weapon_overrides: BTreeMap<u8, WeaponBehaviorOverride>,
    guest_owned_entity_ids: BTreeSet<u32>,
    pending_events: Vec<GuestHostEvent>,
    last_replaced_base: bool,
    next_auto_id: usize,
}

impl Default for LiveModSupervisorBridge {
    fn default() -> Self {
        Self::new(Box::new(OpenSpaceTraceHost), 2, QcHostKind::NetQuake)
    }
}

/// Shared entity region descriptor inside Q3 QVM linear data memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmEntityRegion {
    pub base: usize,
    pub count: usize,
    pub stride: usize,
}

impl LiveModSupervisorBridge {
    /// Create a fresh bridge with an explicit trace host, `vm_game` mode (`0|1|2`),
    /// and strict `QcHostKind` (`NetQuake` for Classic Q1, `Rerelease` only when enabled).
    pub fn new(
        trace_host: Box<dyn SharedTraceHost>,
        vm_game: u8,
        qc_host_kind: QcHostKind,
    ) -> Self {
        Self {
            supervisor: ConcurrentGuestSupervisor::new(trace_host),
            vm_game: vm_game.min(2),
            qc_host_kind,
            mounted: Vec::new(),
            weapon_overrides: BTreeMap::new(),
            guest_owned_entity_ids: BTreeSet::new(),
            pending_events: Vec::new(),
            last_replaced_base: false,
            next_auto_id: 1,
        }
    }

    /// Build a bridge and auto-discover/mount every source in `config`
    /// (`--mod`, `--progs`, `--q2-game`, `--qvm`, `--vm-game`, `--weapon-behavior`).
    pub fn from_config(
        config: &ModBridgeConfig,
        trace_host: Box<dyn SharedTraceHost>,
    ) -> Result<Self, String> {
        let vm_game = config.vm_game.unwrap_or(2);
        let qc_host_kind = config.resolved_qc_host_kind();
        let mut bridge = Self::new(trace_host, vm_game, qc_host_kind);

        for raw in &config.mod_paths {
            let path = Path::new(raw);
            if path.exists() {
                bridge.mount_path(path, ModCompositionMode::Transform)?;
            }
        }
        for progs in &config.progs_paths {
            let path = Path::new(progs);
            if path.is_file() {
                let bytes = std::fs::read(path).map_err(|err| {
                    format!("Failed to read QuakeC progs {}: {err}", path.display())
                })?;
                let id = bridge.alloc_mod_id("progs");
                bridge.mount_quakec_bytes(
                    id,
                    &bytes,
                    progs,
                    None,
                    ModCompositionMode::Replace,
                    None,
                )?;
            }
        }
        for q2_lib in &config.q2_game_paths {
            let path = Path::new(q2_lib);
            if path.is_file() {
                bridge.mount_q2_library_file(path, ModCompositionMode::Replace)?;
            }
        }
        for qvm in &config.qvm_paths {
            let path = Path::new(qvm);
            if path.is_file() {
                let bytes = std::fs::read(path)
                    .map_err(|err| format!("Failed to read Q3 QVM {}: {err}", path.display()))?;
                let id = bridge.alloc_mod_id("qvm");
                bridge.mount_q3_qvm_bytes(id, &bytes, qvm, ModCompositionMode::Replace)?;
            }
        }
        for spec in &config.weapon_behaviors {
            let _ = bridge.apply_weapon_behavior_spec(spec)?;
        }
        Ok(bridge)
    }

    /// Strict QuakeC builtin host kind (`NetQuake` `#1..=#78` vs `Rerelease` `#1..=#92`).
    pub fn qc_host_kind(&self) -> QcHostKind {
        self.qc_host_kind
    }

    /// Active Q3 `vm_game` mode (`0` native, `1` interpreted QVM, `2` compiled QVM).
    pub fn vm_game(&self) -> u8 {
        self.vm_game
    }

    /// Effective QVM execution semantics derived from `vm_game`.
    pub fn qvm_semantics(&self) -> QvmSemantics {
        if self.vm_game == 1 {
            QvmSemantics::Interpreted
        } else {
            QvmSemantics::Compiled
        }
    }

    /// Borrow the underlying [`ConcurrentGuestSupervisor`].
    pub fn supervisor(&self) -> &ConcurrentGuestSupervisor {
        &self.supervisor
    }

    /// Mutably borrow the underlying [`ConcurrentGuestSupervisor`].
    pub fn supervisor_mut(&mut self) -> &mut ConcurrentGuestSupervisor {
        &mut self.supervisor
    }

    /// Replace the shared world trace host.
    pub fn set_trace_host(&mut self, trace_host: Box<dyn SharedTraceHost>) {
        self.supervisor.set_trace_host(trace_host);
    }

    /// All mounted guest mods in registration order.
    pub fn mounted_mods(&self) -> &[MountedModRecord] {
        &self.mounted
    }

    /// Active `--weapon-behavior` overrides keyed by weapon slot.
    pub fn weapon_overrides(&self) -> &BTreeMap<u8, WeaponBehaviorOverride> {
        &self.weapon_overrides
    }

    /// Look up an active weapon-behavior override for `slot`.
    pub fn weapon_override_for_slot(&self, slot: u8) -> Option<&WeaponBehaviorOverride> {
        self.weapon_overrides.get(&slot)
    }

    /// Register or replace a weapon-behavior override for its slot.
    pub fn apply_weapon_behavior_override(&mut self, override_spec: WeaponBehaviorOverride) {
        self.weapon_overrides
            .insert(override_spec.slot, override_spec);
    }

    /// Parse and apply `--weapon-behavior` from a JSON file path, inline JSON,
    /// or `PRODUCT/ID[:SLOT]` preset string. Returns the number of slot overrides applied.
    pub fn apply_weapon_behavior_spec(&mut self, spec: &str) -> Result<usize, String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Ok(0);
        }
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            return self.parse_weapon_behavior_json(trimmed);
        }
        let path = Path::new(trimmed);
        if path.is_file() {
            let text = std::fs::read_to_string(path).map_err(|err| {
                format!(
                    "Failed to read weapon-behavior file {}: {err}",
                    path.display()
                )
            })?;
            return self.parse_weapon_behavior_json(&text);
        }
        // Preset / `PRODUCT/NAMESPACE:ID` shorthand.
        let lower = trimmed.to_ascii_lowercase();
        let (slot, role, speed, splash) = if lower.contains("rocket") {
            (7u8, "rocket", Some(1000.0), Some(120.0))
        } else if lower.contains("grenade") || lower.contains("prox") {
            (6u8, "grenade", Some(600.0), Some(120.0))
        } else if lower.contains("rail") || lower.contains("lightning") {
            (8u8, "bolt", None, None)
        } else if lower.contains("plasma") || lower.contains("bfg") {
            (9u8, "plasma", Some(1200.0), Some(80.0))
        } else if lower.contains("grapple") || lower.contains("hook") {
            (1u8, "grapple", Some(800.0), None)
        } else if lower.contains("nail") || lower.contains("spike") {
            (4u8, "nail", Some(1000.0), None)
        } else {
            (2u8, "energy", Some(1000.0), None)
        };
        self.apply_weapon_behavior_override(WeaponBehaviorOverride {
            slot,
            id: trimmed.to_string(),
            role: role.to_string(),
            damage_scale: 1.0,
            fire_rate_scale: 1.0,
            projectile_speed: speed,
            splash_radius: splash,
            ammo_per_shot: None,
        });
        Ok(1)
    }

    /// Parse weapon-behavior overrides from JSON (single object, array, or `{ "behaviors": [...] }`).
    pub fn parse_weapon_behavior_json(&mut self, json_text: &str) -> Result<usize, String> {
        let root: serde_json::Value = serde_json::from_str(json_text)
            .map_err(|err| format!("Invalid weapon-behavior JSON: {err}"))?;
        let entries: Vec<&serde_json::Value> = if let Some(arr) = root.as_array() {
            arr.iter().collect()
        } else if let Some(arr) = root.get("behaviors").and_then(|v| v.as_array()) {
            arr.iter().collect()
        } else if let Some(arr) = root.get("profiles").and_then(|v| v.as_array()) {
            arr.iter().collect()
        } else if root.is_object() {
            vec![&root]
        } else {
            return Err("Weapon-behavior JSON must be an object or array".to_string());
        };
        let mut applied = 0usize;
        for entry in entries {
            let slot = entry
                .get("slot")
                .and_then(|v| v.as_u64())
                .map(|n| n.min(255) as u8)
                .unwrap_or_else(|| {
                    let role = entry
                        .get("role")
                        .and_then(|v| v.as_str())
                        .unwrap_or("standard");
                    default_slot_for_role(role)
                });
            let id = entry
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("custom:weapon")
                .to_string();
            let role = entry
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("standard")
                .to_string();
            let damage_scale = entry
                .get("damageScale")
                .or_else(|| entry.get("damage_scale"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let fire_rate_scale = entry
                .get("fireRateScale")
                .or_else(|| entry.get("fire_rate_scale"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let projectile_speed = entry
                .get("projectileSpeed")
                .or_else(|| entry.get("projectile_speed"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.0);
            let splash_radius = entry
                .get("splashRadius")
                .or_else(|| entry.get("splash_radius"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v >= 0.0);
            let ammo_per_shot = entry
                .get("ammoPerShot")
                .or_else(|| entry.get("ammo_per_shot"))
                .and_then(|v| v.as_u64())
                .map(|n| n.min(255) as u8);
            self.apply_weapon_behavior_override(WeaponBehaviorOverride {
                slot,
                id,
                role,
                damage_scale,
                fire_rate_scale,
                projectile_speed,
                splash_radius,
                ammo_per_shot,
            });
            applied += 1;
        }
        Ok(applied)
    }

    /// Auto-discover and mount guest mods from a directory, `.pak`, `.pk3`/`.kpf`,
    /// or loose binary artifact (`.dat`, `.dll`, `.so`, `.qvm`).
    pub fn mount_path(
        &mut self,
        path: &Path,
        composition: ModCompositionMode,
    ) -> Result<usize, String> {
        if path.is_dir() {
            return self.mount_directory(path, composition);
        }
        if !path.is_file() {
            return Err(format!("Mod source does not exist: {}", path.display()));
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "pak" => self.mount_pak_archive(path, composition),
            "pk3" | "kpf" | "zip" => self.mount_pk3_archive(path, composition),
            "dat" => {
                let bytes = std::fs::read(path)
                    .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
                let id = self.alloc_mod_id("qc");
                self.mount_quakec_bytes(
                    id,
                    &bytes,
                    &path.to_string_lossy(),
                    None,
                    composition,
                    None,
                )?;
                Ok(1)
            }
            "dll" | "so" | "dylib" => {
                self.mount_q2_or_q3_library_file(path, composition)?;
                Ok(1)
            }
            "qvm" => {
                let bytes = std::fs::read(path)
                    .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
                let id = self.alloc_mod_id("qvm");
                self.mount_q3_qvm_bytes(id, &bytes, &path.to_string_lossy(), composition)?;
                Ok(1)
            }
            "json" => self.apply_weapon_behavior_spec(&path.to_string_lossy()),
            _ => Err(format!("Unsupported mod artifact: {}", path.display())),
        }
    }

    fn mount_directory(
        &mut self,
        dir: &Path,
        composition: ModCompositionMode,
    ) -> Result<usize, String> {
        let mut mounted_count = 0usize;

        // 1. Optional weapon-behaviors.json inside the mod folder.
        let wb_json = dir.join("weapon-behaviors.json");
        if wb_json.is_file() {
            let text = std::fs::read_to_string(&wb_json)
                .map_err(|err| format!("Failed to read {}: {err}", wb_json.display()))?;
            let _ = self.parse_weapon_behavior_json(&text)?;
        }

        // 2. Loose QuakeC progs (`progs.dat` / `qwprogs.dat`).
        for name in ["progs.dat", "qwprogs.dat"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                let bytes = std::fs::read(&candidate)
                    .map_err(|err| format!("Failed to read {}: {err}", candidate.display()))?;
                let host_kind = if name == "qwprogs.dat" && !self.qc_host_kind_is_rerelease() {
                    Some(QcHostKind::QuakeWorld)
                } else {
                    None
                };
                let id = self.alloc_mod_id("qc");
                self.mount_quakec_bytes(
                    id,
                    &bytes,
                    &candidate.to_string_lossy(),
                    None,
                    composition,
                    host_kind,
                )?;
                mounted_count += 1;
            }
        }

        // 3. Loose Quake II DLL / ELF `.so` modules.
        for name in [
            "game_x64.dll",
            "gamex64.dll",
            "gamex86.dll",
            "gamex86_64.so",
            "gamei386.so",
            "game.so",
        ] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                self.mount_q2_library_file(&candidate, composition)?;
                mounted_count += 1;
            }
        }

        // 4. Loose Q3 native `qagame*.so` (when `vm_game == 0`) or QVM (`vm/*.qvm`).
        let mut mounted_native_q3 = false;
        if self.vm_game == 0 {
            for name in ["qagamex86_64.so", "qagamei386.so", "qagame.so"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    let id = self.alloc_mod_id("q3native");
                    self.mount_q3_native_so(id, &candidate, composition)?;
                    mounted_native_q3 = true;
                    mounted_count += 1;
                    break;
                }
            }
        }
        if !mounted_native_q3 {
            for rel in ["vm/qagame.qvm", "vm/cgame.qvm", "vm/ui.qvm"] {
                let candidate = dir.join(rel);
                if candidate.is_file() {
                    let bytes = std::fs::read(&candidate)
                        .map_err(|err| format!("Failed to read {}: {err}", candidate.display()))?;
                    let id = self.alloc_mod_id("qvm");
                    self.mount_q3_qvm_bytes(id, &bytes, &candidate.to_string_lossy(), composition)?;
                    mounted_count += 1;
                }
            }
        }

        // 5. Mounted `.pak` and `.pk3`/`.kpf` archives in sorted load order.
        if let Ok(read_dir) = std::fs::read_dir(dir) {
            let mut archives: Vec<PathBuf> = read_dir
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("pak")
                                || ext.eq_ignore_ascii_case("pk3")
                                || ext.eq_ignore_ascii_case("kpf")
                        })
                })
                .collect();
            archives.sort();
            for archive in archives {
                let ext = archive
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext == "pak" {
                    mounted_count += self.mount_pak_archive(&archive, composition)?;
                } else {
                    mounted_count += self.mount_pk3_archive(&archive, composition)?;
                }
            }
        }
        Ok(mounted_count)
    }

    fn mount_pak_archive(
        &mut self,
        pak_path: &Path,
        composition: ModCompositionMode,
    ) -> Result<usize, String> {
        let bytes = std::fs::read(pak_path)
            .map_err(|err| format!("Failed to read PAK {}: {err}", pak_path.display()))?;
        let pak = PakReader::parse(&bytes)?;
        let mut mounted_count = 0usize;
        if let Some(entry) = pak.find("weapon-behaviors.json") {
            let data = pak.read(&bytes, entry)?;
            let text = String::from_utf8_lossy(&data);
            let _ = self.parse_weapon_behavior_json(&text)?;
        }
        for name in ["progs.dat", "qwprogs.dat"] {
            if let Some(entry) = pak.find(name) {
                let data = pak.read(&bytes, entry)?;
                let host_kind = if name == "qwprogs.dat" && !self.qc_host_kind_is_rerelease() {
                    Some(QcHostKind::QuakeWorld)
                } else {
                    None
                };
                let id = self.alloc_mod_id("qc");
                let label = format!("{}:{}", pak_path.display(), entry.name);
                self.mount_quakec_bytes(id, &data, &label, None, composition, host_kind)?;
                mounted_count += 1;
            }
        }
        for name in ["game_x64.dll", "gamex64.dll", "gamex86.dll"] {
            if let Some(entry) = pak.find(name) {
                let data = pak.read(&bytes, entry)?;
                let id = self.alloc_mod_id("q2pe");
                let label = format!("{}:{}", pak_path.display(), entry.name);
                self.mount_q2_pe_bytes(id, &data, &label, composition)?;
                mounted_count += 1;
            }
        }
        for name in ["vm/qagame.qvm", "vm/cgame.qvm", "vm/ui.qvm"] {
            if let Some(entry) = pak.find(name) {
                let data = pak.read(&bytes, entry)?;
                let id = self.alloc_mod_id("qvm");
                let label = format!("{}:{}", pak_path.display(), entry.name);
                self.mount_q3_qvm_bytes(id, &data, &label, composition)?;
                mounted_count += 1;
            }
        }
        Ok(mounted_count)
    }

    fn mount_pk3_archive(
        &mut self,
        pk3_path: &Path,
        composition: ModCompositionMode,
    ) -> Result<usize, String> {
        let ext = pk3_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("pk3");
        let path_str = pk3_path.to_string_lossy();
        let archive = open_archive_file(&path_str, Some(ext)).map_err(|err| err.message)?;
        let mut mounted_count = 0usize;
        for entry in archive.entries() {
            if entry.is_directory {
                continue;
            }
            let norm = entry.path.replace('\\', "/").to_ascii_lowercase();
            if norm == "weapon-behaviors.json" {
                let data = archive.read_entry(entry.ordinal).map_err(|e| e.message)?;
                let text = String::from_utf8_lossy(&data);
                let _ = self.parse_weapon_behavior_json(&text)?;
            } else if norm == "progs.dat" || norm == "qwprogs.dat" {
                let data = archive.read_entry(entry.ordinal).map_err(|e| e.message)?;
                let host_kind = if norm == "qwprogs.dat" && !self.qc_host_kind_is_rerelease() {
                    Some(QcHostKind::QuakeWorld)
                } else {
                    None
                };
                let id = self.alloc_mod_id("qc");
                let label = format!("{}:{}", pk3_path.display(), entry.path);
                self.mount_quakec_bytes(id, &data, &label, None, composition, host_kind)?;
                mounted_count += 1;
            } else if matches!(
                norm.as_str(),
                "game_x64.dll" | "gamex64.dll" | "gamex86.dll"
            ) {
                let data = archive.read_entry(entry.ordinal).map_err(|e| e.message)?;
                let id = self.alloc_mod_id("q2pe");
                let label = format!("{}:{}", pk3_path.display(), entry.path);
                self.mount_q2_pe_bytes(id, &data, &label, composition)?;
                mounted_count += 1;
            } else if matches!(
                norm.as_str(),
                "vm/qagame.qvm" | "vm/cgame.qvm" | "vm/ui.qvm"
            ) {
                let data = archive.read_entry(entry.ordinal).map_err(|e| e.message)?;
                let id = self.alloc_mod_id("qvm");
                let label = format!("{}:{}", pk3_path.display(), entry.path);
                self.mount_q3_qvm_bytes(id, &data, &label, composition)?;
                mounted_count += 1;
            }
        }
        Ok(mounted_count)
    }

    /// Mount raw QuakeC `.dat` bytecode into the concurrent supervisor.
    /// Defaults strictly to `self.qc_host_kind` (`NetQuake` `#1..=#78` for Classic Q1,
    /// `Rerelease` `#1..=#92` only when Rerelease is enabled).
    pub fn mount_quakec_bytes(
        &mut self,
        mod_id: impl Into<String>,
        dat_bytes: &[u8],
        source_label: &str,
        entry_function_name: Option<&str>,
        composition: ModCompositionMode,
        host_kind_override: Option<QcHostKind>,
    ) -> Result<(), String> {
        let mod_id = mod_id.into();
        let program =
            load_qc_program(dat_bytes, None, source_label).map_err(|err| format!("{err}"))?;
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_fields(program.to_machine_fields());
        machine.set_program_strings(&program.strings);
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        let effective_kind = host_kind_override.unwrap_or(self.qc_host_kind);
        let field_words = program.entity_field_words.max(1) as u64;
        // Authentic WinQuake / QuakeWorld `edict_t` header offset (`qc_profile.rs`: 104 for QW, 96 for NQ/Rerelease).
        let variables_offset_bytes = if matches!(effective_kind, QcHostKind::QuakeWorld) {
            104
        } else {
            96
        };
        let layout = QcEntityLayout {
            stride_bytes: variables_offset_bytes + field_words * 4,
            variables_offset_bytes,
            field_words,
        };
        let entities = QcEntityMemory::new(layout, DEFAULT_QC_ENTITY_CAPACITY, 16)?;
        machine.set_entities(entities);

        let entry_fn = if let Some(name) = entry_function_name {
            program
                .functions
                .iter()
                .find(|f| f.name == name && f.first_statement >= 0)
                .map(|f| f.index)
                .ok_or_else(|| format!("QuakeC entry function '{name}' not found"))?
        } else {
            ["StartFrame", "main", "tick", "worldspawn"]
                .iter()
                .find_map(|candidate| {
                    program
                        .functions
                        .iter()
                        .find(|f| f.name == *candidate && f.first_statement >= 0)
                        .map(|f| f.index)
                })
                .or_else(|| {
                    program
                        .functions
                        .iter()
                        .find(|f| f.index > 0 && f.first_statement >= 0)
                        .map(|f| f.index)
                })
                .ok_or_else(|| {
                    format!("QuakeC program '{source_label}' has no executable function")
                })?
        };

        let host_kind = host_kind_override.unwrap_or(self.qc_host_kind);
        let runtime = QuakeCGuestRuntime::new(machine, entry_fn, host_kind);
        self.register_runtime(mod_id, source_label, composition, Box::new(runtime))
    }

    /// Mount a pre-configured [`QuakeCGuestRuntime`] directly.
    pub fn mount_quakec_runtime(
        &mut self,
        mod_id: impl Into<String>,
        source_label: &str,
        composition: ModCompositionMode,
        runtime: QuakeCGuestRuntime,
    ) -> Result<(), String> {
        self.register_runtime(mod_id.into(), source_label, composition, Box::new(runtime))
    }

    /// Mount an emulated Windows x86/x64 Quake II PE `.dll` (`gamex86.dll` / `game_x64.dll`).
    pub fn mount_q2_pe_bytes(
        &mut self,
        mod_id: impl Into<String>,
        pe_bytes: &[u8],
        source_label: &str,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let host = EmulatedQ2DllHost::load(source_label, pe_bytes, DEFAULT_PE_INSTRUCTION_BUDGET)?;
        let runtime = Q2CAbiGuestRuntime::from_emulated_pe(host);
        self.register_runtime(mod_id.into(), source_label, composition, Box::new(runtime))
    }

    /// Mount a native LP64 ELF `.so` Quake II library via `NativeQ2Library`.
    pub fn mount_q2_native_so(
        &mut self,
        mod_id: impl Into<String>,
        so_path: &Path,
        api_version: i32,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let library = NativeQ2Library::open(so_path)?;
        let runtime = Q2CAbiGuestRuntime::from_native_so(library, api_version);
        self.register_runtime(
            mod_id.into(),
            &so_path.to_string_lossy(),
            composition,
            Box::new(runtime),
        )
    }

    /// Mount an in-process Quake II C-ABI `extern "C"` guest callback directly.
    pub fn mount_q2_c_abi(
        &mut self,
        mod_id: impl Into<String>,
        source_label: &str,
        composition: ModCompositionMode,
        run_frame: Q2CAbiTickFn,
    ) -> Result<(), String> {
        let runtime = Q2CAbiGuestRuntime::from_c_abi(run_frame);
        self.register_runtime(mod_id.into(), source_label, composition, Box::new(runtime))
    }

    /// Mount a Quake III `.qvm` module honoring `self.vm_game` (`1` interpreted, `2` compiled).
    pub fn mount_q3_qvm_bytes(
        &mut self,
        mod_id: impl Into<String>,
        qvm_bytes: &[u8],
        source_label: &str,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let mod_id = mod_id.into();
        let runtime = Q3QvmGuestRuntime::load(mod_id.clone(), qvm_bytes, self.qvm_semantics())?;
        self.register_runtime(mod_id, source_label, composition, Box::new(runtime))
    }

    /// Mount a Quake III `.qvm` module with an explicit shared entity memory region.
    pub fn mount_q3_qvm_bytes_with_region(
        &mut self,
        mod_id: impl Into<String>,
        qvm_bytes: &[u8],
        source_label: &str,
        composition: ModCompositionMode,
        region: QvmEntityRegion,
    ) -> Result<(), String> {
        let mod_id = mod_id.into();
        let runtime = Q3QvmGuestRuntime::load(mod_id.clone(), qvm_bytes, self.qvm_semantics())?
            .with_shared_entity_region(region.base, region.count, region.stride);
        self.register_runtime(mod_id, source_label, composition, Box::new(runtime))
    }

    /// Mount a native Quake III `qagame*.so` library (`--vm-game 0`).
    pub fn mount_q3_native_so(
        &mut self,
        mod_id: impl Into<String>,
        so_path: &Path,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let library = NativeQ3Library::open(so_path)?;
        let runtime = Q3NativeGuestRuntime::from_library(library);
        self.register_runtime(
            mod_id.into(),
            &so_path.to_string_lossy(),
            composition,
            Box::new(runtime),
        )
    }

    fn mount_q2_library_file(
        &mut self,
        path: &Path,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|err| format!("Failed to read Q2 module {}: {err}", path.display()))?;
        match detect_guest_module_format(&bytes) {
            GuestModuleFormat::Pe32 | GuestModuleFormat::Pe64 => {
                let id = self.alloc_mod_id("q2pe");
                self.mount_q2_pe_bytes(id, &bytes, &path.to_string_lossy(), composition)
            }
            GuestModuleFormat::Elf32 | GuestModuleFormat::Elf64 => {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let api_version = if name.contains("rerelease") || name.contains("2023") {
                    Q2_RERELEASE_API_VERSION
                } else {
                    Q2_CLASSIC_API_VERSION
                };
                let id = self.alloc_mod_id("q2so");
                self.mount_q2_native_so(id, path, api_version, composition)
            }
            other => Err(format!(
                "Unsupported Q2 library format {other:?} at {}",
                path.display()
            )),
        }
    }

    fn mount_q2_or_q3_library_file(
        &mut self,
        path: &Path,
        composition: ModCompositionMode,
    ) -> Result<(), String> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if (name.starts_with("qagame") || name.starts_with("cgame") || name.starts_with("ui"))
            && name.ends_with(".so")
        {
            let id = self.alloc_mod_id("q3native");
            return self.mount_q3_native_so(id, path, composition);
        }
        self.mount_q2_library_file(path, composition)
    }

    fn register_runtime(
        &mut self,
        mod_id: String,
        source_path: &str,
        composition: ModCompositionMode,
        runtime: Box<dyn ConcurrentGuestRuntime>,
    ) -> Result<(), String> {
        let language = runtime.language();
        self.supervisor
            .register_guest(mod_id.clone(), composition, runtime)?;
        self.mounted.push(MountedModRecord {
            mod_id,
            source_path: source_path.to_string(),
            language,
            composition,
        });
        Ok(())
    }

    /// Synchronize host entities into the shared entity table before stepping.
    /// Entities already owned by guest mods (`guest_owned_entity_ids`) are NOT
    /// clobbered by host state so guest authority is preserved without drift.
    pub fn sync_entities_in(&mut self, host_entities: &[HostEntitySnapshot]) {
        let table = self.supervisor.entities_mut();
        for snap in host_entities {
            if self.guest_owned_entity_ids.contains(&snap.id) && table.get(snap.id).is_some() {
                continue;
            }
            let mut shared = SharedEntity::new(snap.id, snap.classname.clone());
            shared.in_use = snap.in_use;
            shared.origin = snap.origin;
            shared.velocity = snap.velocity;
            shared.angles = snap.angles;
            shared.mins = snap.mins;
            shared.maxs = snap.maxs;
            shared.health = snap.health;
            shared.max_health = snap.max_health;
            shared.armor = snap.armor;
            shared.solid = snap.solid;
            shared.flags = snap.flags;
            shared.effects = snap.effects;
            shared.model_index = snap.model_index;
            shared.frame = snap.frame;
            shared.skin = snap.skin;
            shared.owner_id = snap.owner_id;
            table.insert(shared);
        }
    }

    /// Apply per-seat usercmds to player entities and execute one concurrent
    /// `Observe -> Transform -> Replace` tick across all registered guest mods.
    pub fn step_tick_with_usercmds(
        &mut self,
        dt_secs: f32,
        usercmds: &[BridgeUserCmd],
    ) -> Result<SupervisorTickReport, String> {
        {
            let table = self.supervisor.entities_mut();
            for cmd in usercmds {
                let ent_id = cmd.entity_id.max(1);
                if table.get(ent_id).is_none() {
                    let mut player = SharedEntity::new(ent_id, "player");
                    player.angles = cmd.angles;
                    table.insert(player);
                }
                if let Some(ent) = table.get_mut(ent_id) {
                    ent.angles = cmd.angles;
                    ent.custom_fields
                        .insert("cmd_msec".to_string(), cmd.msec as f32);
                    ent.custom_fields
                        .insert("cmd_forwardmove".to_string(), cmd.forward_move);
                    ent.custom_fields
                        .insert("cmd_sidemove".to_string(), cmd.side_move);
                    ent.custom_fields
                        .insert("cmd_upmove".to_string(), cmd.up_move);
                    ent.custom_fields
                        .insert("cmd_buttons".to_string(), cmd.buttons as f32);
                    ent.custom_fields
                        .insert("cmd_impulse".to_string(), cmd.impulse as f32);
                }
            }
        }

        let report = self.supervisor.step_tick(dt_secs)?;
        self.last_replaced_base = report.replaced_base_simulation;
        for summary in &report.executed_mods {
            if summary.composition != ModCompositionMode::Observe {
                for &entity_id in &summary.mutated_entities {
                    if entity_id != 0 {
                        self.guest_owned_entity_ids.insert(entity_id);
                    }
                }
            }
        }
        self.pending_events.extend(report.events.iter().cloned());
        Ok(report)
    }

    /// Drain all accumulated host events emitted by supervised guest mods.
    pub fn drain_host_events(&mut self) -> Vec<GuestHostEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Export synchronized entity state plus the authoritative
    /// `guest_owned_entity_ids` deduplication set for the host sim & renderer.
    pub fn sync_entities_out(&self) -> BridgeSyncOutput {
        let entities = self
            .supervisor
            .entities()
            .iter()
            .map(|(_, ent)| ent.clone())
            .collect();
        BridgeSyncOutput {
            entities,
            guest_owned_entity_ids: self.guest_owned_entity_ids.clone(),
            replaced_base_simulation: self.last_replaced_base,
        }
    }

    /// Authoritative set of entity IDs owned by supervised guest mods.
    pub fn guest_owned_entity_ids(&self) -> &BTreeSet<u32> {
        &self.guest_owned_entity_ids
    }

    /// Returns `true` if `entity_id` is owned by a guest mod and must NOT be
    /// double-stepped or double-rendered by the base simulation.
    pub fn is_guest_owned(&self, entity_id: u32) -> bool {
        self.guest_owned_entity_ids.contains(&entity_id)
    }

    fn qc_host_kind_is_rerelease(&self) -> bool {
        matches!(self.qc_host_kind, QcHostKind::Rerelease)
    }

    fn alloc_mod_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_auto_id);
        self.next_auto_id = self.next_auto_id.saturating_add(1);
        id
    }
}

fn default_slot_for_role(role: &str) -> u8 {
    match role.to_ascii_lowercase().as_str() {
        "grapple" => 1,
        "nail" => 4,
        "grenade" => 6,
        "rocket" => 7,
        "bolt" => 8,
        "plasma" => 9,
        "energy" => 2,
        _ => 1,
    }
}
