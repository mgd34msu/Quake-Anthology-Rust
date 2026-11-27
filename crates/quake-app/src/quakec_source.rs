// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC source shell.
//! Port of `src/app/bootstrap/simulation/quakec-source.ts`
//! (`PreparedQuakeCSource`, `QuakeCSource` subset).
//! Wires tick to `quake-guest` qc_program/qc_machine/qc_executor.

use std::collections::HashMap;
use std::collections::HashSet;

use quake_contracts::execution::{GuestPrivateState, QuakeCCheckpoint};
use quake_contracts::identity::{ActorId, ClientId, OwnedActor};

use quake_guest::qc_builtins::{create_builtins, QcHostKind};
use quake_guest::qc_entities::{QcEntityLayout as EntityLayout, QcEntityMemory};
use quake_guest::qc_executor::{
    capture_qc_checkpoint, restore_qc_checkpoint, QcExecutorHost, QcHostSavedState,
};
use quake_guest::qc_machine::{QcFault, QcMachine};
use quake_guest::qc_profile::QuakeCApiIdentity;
use quake_guest::qc_program::{load_qc_program, QcProgram};

/// Prepared QuakeC source.
#[derive(Clone, Debug)]
pub struct PreparedQuakeCSource {
    pub program: String,
    pub entity_text: String,
    pub weapon_stage: Option<String>,
    pub weapon_declaration: String,
}

/// `preparedQuakeCWeaponStage`: the prepared stage, or the stage derived
/// from the weapon declaration when none was prepared.
pub fn prepared_quakec_weapon_stage(prepared: &PreparedQuakeCSource) -> &str {
    prepared
        .weapon_stage
        .as_deref()
        .unwrap_or(&prepared.weapon_declaration)
}

/// Host state captured by `captureQcCheckpoint` (tick_count + time).
struct QuakeCSourceHostState {
    module: String,
    tick_count: u64,
    current_time: f64,
}

impl QuakeCSourceHostState {
    fn new(module: String) -> Self {
        Self {
            module,
            tick_count: 0,
            current_time: 0.0,
        }
    }
}

impl QcExecutorHost for QuakeCSourceHostState {
    fn checkpoint(&mut self) -> QcHostSavedState {
        let mut bytes = Vec::with_capacity(16);
        bytes.extend_from_slice(&self.tick_count.to_le_bytes());
        bytes.extend_from_slice(&self.current_time.to_bits().to_le_bytes());
        QcHostSavedState {
            state: GuestPrivateState {
                module: self.module.clone(),
                format: "quakec:host-v1".to_string(),
                bytes,
            },
            random: Vec::new(),
            callbacks: Vec::new(),
        }
    }
    fn restore(&mut self, saved: QcHostSavedState) -> Result<(), QcFault> {
        if saved.state.module != self.module
            || saved.state.format != "quakec:host-v1"
            || saved.state.bytes.len() != 16
        {
            return Err(QcFault {
                message: "incompatible host checkpoint".to_string(),
                statement: 0,
                function_index: 0,
                call_stack: Vec::new(),
            });
        }
        let mut tc = [0u8; 8];
        let mut tm = [0u8; 8];
        tc.copy_from_slice(&saved.state.bytes[0..8]);
        tm.copy_from_slice(&saved.state.bytes[8..16]);
        self.tick_count = u64::from_le_bytes(tc);
        self.current_time = f64::from_bits(u64::from_le_bytes(tm));
        Ok(())
    }
}

/// QuakeC source shell.
pub struct QuakeCSource {
    pub prepared: PreparedQuakeCSource,
    running: bool,
    program: Option<QcProgram>,
    machine: Option<QcMachine>,
    host: QuakeCSourceHostState,
    start_frame_index: Option<usize>,
    first_executable_index: Option<usize>,
    tick_count_val: u64,
    current_time_val: f64,
    entity_stride_bytes: usize,
    variables_offset_bytes: usize,
    module_id: String,
}

impl QuakeCSource {
    /// Original 2-arg prepare for compatibility (weapon stage defaults empty).
    pub fn prepare(program: String, entity_text: String) -> Result<Self, String> {
        Self::prepare_full(program, entity_text, None, String::new())
    }

    pub fn prepare_full(
        program: String,
        entity_text: String,
        weapon_stage: Option<String>,
        weapon_declaration: String,
    ) -> Result<Self, String> {
        if program.is_empty() {
            return Err("QuakeC program is required".to_string());
        }
        let module_id = program.clone();
        Ok(Self {
            host: QuakeCSourceHostState::new(module_id.clone()),
            prepared: PreparedQuakeCSource {
                program,
                entity_text,
                weapon_stage,
                weapon_declaration,
            },
            running: false,
            program: None,
            machine: None,
            start_frame_index: None,
            first_executable_index: None,
            tick_count_val: 0,
            current_time_val: 0.0,
            entity_stride_bytes: 0,
            variables_offset_bytes: 0,
            module_id,
        })
    }

    /// Load a real progs.dat artifact and build the machine.
    pub fn prepare_with_program(
        source_name: &str,
        bytes: Vec<u8>,
        entity_text: String,
        weapon_stage: Option<String>,
        weapon_declaration: String,
    ) -> Result<Self, String> {
        let program = load_qc_program(&bytes, None, source_name).map_err(|e| e.message.clone())?;
        let (variables_offset_bytes, entity_stride_bytes) = if program.api.kind == "q1-quakeworld" {
            let v = 104usize;
            (v, v + program.entity_field_words * 4)
        } else {
            let v = 96usize;
            (v, v + program.entity_field_words * 4)
        };
        let layout = EntityLayout {
            stride_bytes: entity_stride_bytes as u64,
            variables_offset_bytes: variables_offset_bytes as u64,
            field_words: program.entity_field_words as u64,
        };
        let entities = QcEntityMemory::new(layout, 64, 1)
            .map_err(|e| format!("invalid entity memory: {e}"))?;
        let globals = program.initial_globals_words();
        let functions = program.to_machine_functions();
        let statements = program.statements.clone();
        let mut machine = QcMachine::new(globals, functions, statements);
        machine.set_program_strings(&program.strings);
        machine.set_fields(program.to_machine_fields());
        for def in &program.globals {
            machine.set_global_offset(def.name.clone(), def.offset);
        }
        let kind = if program.api.kind == "q1-quakeworld" {
            QcHostKind::QuakeWorld
        } else {
            QcHostKind::NetQuake
        };
        let builtins = create_builtins(
            None,
            HashSet::new(),
            kind,
            None,
            &HashSet::new(),
            HashMap::new(),
        );
        machine.set_builtins(builtins);
        machine.set_entities(entities);
        let start_frame_index = program.function_named("StartFrame").ok().map(|f| f.index);
        let first_executable_index = program
            .functions
            .iter()
            .find(|f| f.first_statement >= 0 && !f.named_builtin)
            .map(|f| f.index);
        let module_id = source_name.to_string();
        let prepared = PreparedQuakeCSource {
            program: source_name.to_string(),
            entity_text,
            weapon_stage,
            weapon_declaration,
        };
        Ok(Self {
            host: QuakeCSourceHostState::new(module_id.clone()),
            prepared,
            running: false,
            program: Some(program),
            machine: Some(machine),
            start_frame_index,
            first_executable_index,
            tick_count_val: 0,
            current_time_val: 0.0,
            entity_stride_bytes,
            variables_offset_bytes,
            module_id,
        })
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.running {
            return Err("QuakeC source is already running".to_string());
        }
        self.running = true;
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running
    }
    pub fn tick_count(&self) -> u64 {
        self.tick_count_val
    }
    pub fn current_time(&self) -> f64 {
        self.current_time_val
    }
    pub fn program(&self) -> Option<&QcProgram> {
        self.program.as_ref()
    }
    pub fn machine(&self) -> Option<&QcMachine> {
        self.machine.as_ref()
    }
    pub fn machine_mut(&mut self) -> Option<&mut QcMachine> {
        self.machine.as_mut()
    }

    /// Tick with explicit delta (seconds). Advances tick_count, time, and executes guest code.
    pub fn tick_with_time(&mut self, delta: f64) -> Result<(), String> {
        if !self.running {
            return Err("QuakeC source is not running".to_string());
        }
        if delta < 0.0 || !delta.is_finite() {
            return Err("QuakeC tick delta is invalid".to_string());
        }
        if self.machine.is_none() {
            return Err("QuakeC program not loaded".to_string());
        }
        self.current_time_val += delta;
        self.tick_count_val = self.tick_count_val.wrapping_add(1);
        let index = self.start_frame_index.or(self.first_executable_index);
        if let Some(idx) = index {
            let machine = self
                .machine
                .as_mut()
                .ok_or_else(|| "QuakeC program not loaded".to_string())?;
            if let Ok(off) = machine.global_offset("frametime") {
                machine.set_float(off, delta as f32);
            }
            if let Ok(off) = machine.global_offset("time") {
                machine.set_float(off, self.current_time_val as f32);
            }
            machine.execute(idx, 0).map_err(|f| f.message.clone())?;
            self.host.tick_count = self.tick_count_val;
            self.host.current_time = self.current_time_val;
            Ok(())
        } else {
            self.host.tick_count = self.tick_count_val;
            self.host.current_time = self.current_time_val;
            Ok(())
        }
    }

    /// Tick with default frame delta 16ms.
    pub fn tick(&mut self) -> Result<(), String> {
        self.tick_with_time(0.016)
    }

    pub fn checkpoint(&mut self) -> Result<QuakeCCheckpoint, String> {
        if !self.running {
            return Err("QuakeC source is not running".to_string());
        }
        let program = self
            .program
            .as_ref()
            .ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let machine = self
            .machine
            .as_ref()
            .ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let api: &QuakeCApiIdentity = &program.api;
        let cp = capture_qc_checkpoint(
            machine,
            &self.module_id,
            &mut self.host,
            api,
            self.entity_stride_bytes,
            self.variables_offset_bytes,
        )
        .map_err(|f| f.message.clone())?;
        Ok(cp)
    }

    // -- prepare legs (quakec-source.ts prepareQuakeCSource / prepareQuakeCResources) --

    /// `nativeWeapons(program)`: the digest-gated impulse table.
    /// The hipnotic artifact adds laser/mjolnir/proximity impulses.
    pub fn native_weapons(program_digest: &str) -> Vec<(String, i32)> {
        let mut base = vec![
            ("axe".to_string(), 1),
            ("shotgun".to_string(), 2),
            ("ssg".to_string(), 3),
            ("ng".to_string(), 4),
            ("sng".to_string(), 5),
            ("gl".to_string(), 6),
            ("rl".to_string(), 7),
            ("lg".to_string(), 8),
        ];
        if program_digest
            == "sha256:35a2fdc3acb04bdafe8d0269f5327cd1d5b47971f1ef024429f1572d3201dc82"
        {
            base.push(("hipnotic:laser".to_string(), 225));
            base.push(("hipnotic:mjolnir".to_string(), 226));
            base.push(("hipnotic:proximity".to_string(), 6));
        }
        base
    }

    /// API identity gate: execution and program must agree.
    pub fn validate_quakec_api(
        execution_kind: &str,
        execution_version: &str,
        execution_crc: &str,
        program_kind: &str,
        program_version: &str,
        program_crc: &str,
    ) -> Result<(), String> {
        if execution_kind != program_kind
            || execution_version != program_version
            || execution_crc != program_crc
        {
            return Err(
                "Shared QuakeC artifact API differs from the selected execution".to_string(),
            );
        }
        Ok(())
    }

    /// Private-message gate: QuakeWorld rejects non-retail dialects.
    pub fn check_private_messages(api_kind: &str, dialect: Option<&str>) -> Result<(), String> {
        if api_kind == "q1-quakeworld" && dialect != Some("known-retail") {
            return Err("Private NetQuake messages cannot be selected for QuakeWorld".to_string());
        }
        Ok(())
    }

    /// Scan program strings and entity text for loadable resources:
    /// `.mdl`, `.spr`, `.bsp`, `.wav`. Wav assets live under `sound/`.
    pub fn scan_precache_names(program_strings: &[u8], entity_text: &str) -> Vec<String> {
        let mut names = std::collections::HashSet::new();
        for raw in program_strings.split(|b| *b == 0) {
            if raw.is_empty() || raw == [0] {
                continue;
            }
            if let Ok(name) = std::str::from_utf8(raw) {
                if name.ends_with(".mdl")
                    || name.ends_with(".spr")
                    || name.ends_with(".bsp")
                    || name.ends_with(".wav")
                {
                    names.insert(name.to_string());
                }
            }
        }
        for value in quake_formats::entities::parse_q1_entities(entity_text)
            .ok()
            .unwrap_or_default()
            .iter()
            .flat_map(|e| e.properties.iter().map(|p| p.value.clone()))
        {
            if value.ends_with(".mdl")
                || value.ends_with(".spr")
                || value.ends_with(".bsp")
                || value.ends_with(".wav")
            {
                names.insert(value);
            }
        }
        let mut out: Vec<String> = names.into_iter().collect();
        out.sort();
        out
    }

    /// Mount seam for resource preparation: `open` receives the asset
    /// key (`sound/<name>` for wav, `<name>` otherwise) and returns the
    /// bytes, or `None` for an absent asset (skipped, like the TS
    /// conditional precache). Returning `Err` fails preparation; the
    /// real `MountedContent` wiring lives in the host remainder.
    pub fn prepare_resources(
        program_strings: &[u8],
        entity_text: &str,
        mut open: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<HashMap<String, bool>, String> {
        let mut out = HashMap::new();
        for name in Self::scan_precache_names(program_strings, entity_text) {
            let key = if name.ends_with(".wav") {
                format!("sound/{name}")
            } else {
                name.clone()
            };
            let Some(bytes) = open(&key) else {
                continue;
            };
            if name.ends_with(".mdl") || name.ends_with(".spr") {
                let _ = quake_formats::q12_model::parse_q12_model(&bytes, &name)
                    .map_err(|e| e.to_string())?;
            } else if name.ends_with(".bsp") {
                // World-model existence gate; bounds decoding stays with
                // the host scene (quake-world BSP read).
                if bytes.is_empty() {
                    return Err(format!("No world model in {name}"));
                }
            } else if name.ends_with(".wav") {
                // WAV header gate: at least a RIFF/WAVE header.
                if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
                    return Err(format!("Invalid WAV asset: {name}"));
                }
            }
            out.insert(name, true);
        }
        Ok(out)
    }

    pub fn restore_checkpoint(&mut self, checkpoint: &QuakeCCheckpoint) -> Result<(), String> {
        let program = self
            .program
            .as_ref()
            .ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let api = program.api;
        let machine = self
            .machine
            .as_mut()
            .ok_or_else(|| "QuakeC program not loaded".to_string())?;
        restore_qc_checkpoint(
            machine,
            &self.module_id,
            &mut self.host,
            checkpoint,
            &api,
            self.entity_stride_bytes,
            self.variables_offset_bytes,
        )
        .map_err(|f| f.message.clone())?;
        self.tick_count_val = self.host.tick_count;
        self.current_time_val = self.host.current_time;
        Ok(())
    }
}

/// Alias for `Id1PhysicsCallback` (`id1-environment.ts`): blocked/touch
/// physics context for environmental attacks.
pub type QuakeCPhysicsCallback = quake_guest::qc_derivation::Id1PhysicsCallback;

/// Simulation mode for `QuakeCSourceOptions.mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCSourceMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

impl QuakeCSourceMode {
    /// `deathmatch` cvar (`QuakeCSource` ctor): "1" only in deathmatch.
    pub fn deathmatch_cvar(self) -> &'static str {
        if matches!(self, Self::Deathmatch) {
            "1"
        } else {
            "0"
        }
    }

    /// `coop` cvar (`QuakeCSource` ctor): "1" only in coop.
    pub fn coop_cvar(self) -> &'static str {
        if matches!(self, Self::Coop) {
            "1"
        } else {
            "0"
        }
    }
}

/// Restore plan for `QuakeCSourceOptions.restore`.
pub struct QuakeCSourceRestore {
    pub checkpoint: QuakeCCheckpoint,
    pub clients: Vec<ClientId>,
}

/// Live host seam for `QuakeCSourceOptions` (live-host rule: the session
/// host implements these effects; the source never fakes them). Optional
/// hooks mirror the TS `??` fallbacks: a missing primary-weapon selector
/// reads as `true`, a missing give-inventory hook falls back to the
/// native weapon/ammo table, and a missing classifier hook is unbounded.
/// `foreign_classname` has no native fallback (the TS borrowed-actor
/// classifier throws when the metadata hook is absent).
pub trait QuakeCSourceHost {
    fn admit(&self, actor: &OwnedActor, slot: usize, source: &QuakeCSource) -> Result<(), String>;
    fn print(&self, text: &str);
    fn change_level(&self, map: &str);
    fn primary_weapon_selected(&self, actor: &ActorId) -> bool {
        let _ = actor;
        true
    }
    fn give_inventory(&self, actor: &ActorId, args: &[String]) -> bool {
        let _ = actor;
        let _ = args;
        false
    }
    fn client_spawned(&self, actor: &OwnedActor) {
        let _ = actor;
    }
    fn foreign_classname(&self, actor: &ActorId) -> Result<String, String> {
        let _ = actor;
        Err("QC borrowed actor requires source classname metadata".to_string())
    }
    fn owns_weapon(&self, actor: &ActorId, item: &str) -> bool {
        let _ = actor;
        let _ = item;
        false
    }
}

/// `QuakeCSourceOptions` port: the portable configuration plus the live
/// host seam. Host remainder (no Rust type on this side, supplied by the
/// session host alongside the options): `recipe`/`world` wiring,
/// `scene`/`actors`/`callbacks`/`physics`/`combat`/`inventory`/`pickups`/
/// `events`/`random` services, `sourceRegistry`, `damageRequest`,
/// `damageAllowed`, `bindInventory`, and `pickupPolicy`. The live
/// `QuakeCSource` is constructed from the validated plan; construction
/// wires the host seam.
pub struct QuakeCSourceOptions {
    pub original_save_candidate: Option<bool>,
    pub restore: Option<QuakeCSourceRestore>,
    pub entity_text: Option<String>,
    pub skill: u8,
    pub mode: QuakeCSourceMode,
    pub max_clients: usize,
    pub initial_source_time_seconds: f64,
    pub host: Box<dyn QuakeCSourceHost>,
}

/// Constructor gates from `QuakeCSource` (timing/reserved-client shape
/// and the QuakeWorld client ceiling). `api_kind` is the loaded
/// program's API kind (`id1ProgramBinding(...).kind` in TS).
pub fn validate_quakec_source_options(
    options: &QuakeCSourceOptions,
    api_kind: &str,
) -> Result<(), String> {
    if !options.initial_source_time_seconds.is_finite()
        || options.initial_source_time_seconds < 0.0
        || options.max_clients < 1
        || options.max_clients >= 2048
    {
        return Err("Invalid dedicated QC source timing or reserved clients".to_string());
    }
    if api_kind == "q1-quakeworld" && options.max_clients > 32 {
        return Err("Native QuakeWorld supports at most 32 clients".to_string());
    }
    if options.skill > 3 {
        return Err("QuakeC skill must be 0-3".to_string());
    }
    Ok(())
}

impl QuakeCSource {
    /// `prepareQuakeCSource` (port): load the selected artifact, gate
    /// API identity against the execution, read `quakec-compatibility.json`
    /// declarations, run the id1 binding gate for programs without a
    /// declared combat interface, gate the message dialect, and validate
    /// referenced resources through `open` (`sound/<name>` for wav,
    /// `<name>` otherwise; absent assets are skipped). The artifact bytes
    /// replace `mounts.read(execution.artifact)`; live mount wiring stays
    /// with the session host. Declared-combat validation
    /// (`validateQcModCombat`), declared pickup stages
    /// (`qcDeclaredPickupStages`), and the weapon-stage derivation
    /// (`qcWeaponStage`) remain host remainders: the Rust declaration
    /// (`QcCombat`) does not convert to the guest `ModCallbackCombat`
    /// validator input, and `PreparedQuakeCSource` keeps the weapon-stage
    /// tokens opaque for `prepared_quakec_weapon_stage` to resolve.
    pub fn prepare_quakec_source(
        source_name: &str,
        artifact_bytes: Vec<u8>,
        execution_kind: &str,
        execution_version: i32,
        execution_crc: i32,
        compatibility_bytes: Option<&[u8]>,
        entity_text: &str,
        weapon_stage: Option<String>,
        weapon_declaration: String,
        open: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<PreparedQuakeCSource, String> {
        let program =
            load_qc_program(&artifact_bytes, None, source_name).map_err(|e| e.message.clone())?;
        Self::validate_quakec_api(
            execution_kind,
            &execution_version.to_string(),
            &execution_crc.to_string(),
            program.api.kind,
            &program.api.program_version.to_string(),
            &program.api.system_crc.to_string(),
        )?;
        let compatibility = quake_persistence::qc_compatibility::read_quakec_compatibility(
            compatibility_bytes,
            &program.digest,
        )
        .map_err(|e| e.message.clone())?;
        if compatibility.combat.is_none() {
            quake_guest::qc_derivation::id1_program_binding(&program)?;
        }
        Self::check_private_messages(
            program.api.kind,
            Some(compatibility.message_dialect.as_str()),
        )?;
        Self::prepare_quakec_resources(&program.strings, entity_text, open)?;
        Ok(PreparedQuakeCSource {
            program: source_name.to_string(),
            entity_text: entity_text.to_string(),
            weapon_stage,
            weapon_declaration,
        })
    }

    /// `prepareQuakeCResources` (port): validate precache names
    /// (`scan_precache_names`) through `open`. The Rust port keeps
    /// presence plus decode validation only; `{ resource, modelBounds }`
    /// retention and BSP/WAV decode stay with the host scene and audio
    /// (see `prepare_resources`).
    pub fn prepare_quakec_resources(
        program_strings: &[u8],
        entity_text: &str,
        open: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<HashMap<String, bool>, String> {
        Self::prepare_resources(program_strings, entity_text, open)
    }
}
