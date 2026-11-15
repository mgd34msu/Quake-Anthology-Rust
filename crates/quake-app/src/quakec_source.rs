// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC source shell.
//! Port of `src/app/bootstrap/simulation/quakec-source.ts`
//! (`PreparedQuakeCSource`, `QuakeCSource` subset).
//! Wires tick to `quake-guest` qc_program/qc_machine/qc_executor.

use std::collections::HashMap;
use std::collections::HashSet;

use quake_contracts::execution::{GuestPrivateState, QuakeCCheckpoint};

use quake_guest::qc_builtins::{create_builtins, QcHostKind};
use quake_guest::qc_entities::{QcEntityLayout as EntityLayout, QcEntityMemory};
use quake_guest::qc_executor::{capture_qc_checkpoint, restore_qc_checkpoint, QcExecutorHost, QcHostSavedState};
use quake_guest::qc_machine::{QcFault, QcMachine};
use quake_guest::qc_program::{load_qc_program, QcProgram};
use quake_guest::qc_profile::QuakeCApiIdentity;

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
    prepared.weapon_stage.as_deref().unwrap_or(&prepared.weapon_declaration)
}

/// Host state captured by `captureQcCheckpoint` (tick_count + time).
struct QuakeCSourceHost {
    module: String,
    tick_count: u64,
    current_time: f64,
}

impl QuakeCSourceHost {
    fn new(module: String) -> Self {
        Self { module, tick_count: 0, current_time: 0.0 }
    }
}

impl QcExecutorHost for QuakeCSourceHost {
    fn checkpoint(&mut self) -> QcHostSavedState {
        let mut bytes = Vec::with_capacity(16);
        bytes.extend_from_slice(&self.tick_count.to_le_bytes());
        bytes.extend_from_slice(&self.current_time.to_bits().to_le_bytes());
        QcHostSavedState {
            state: GuestPrivateState { module: self.module.clone(), format: "quakec:host-v1".to_string(), bytes },
            random: Vec::new(),
            callbacks: Vec::new(),
        }
    }
    fn restore(&mut self, saved: QcHostSavedState) -> Result<(), QcFault> {
        if saved.state.module != self.module || saved.state.format != "quakec:host-v1" || saved.state.bytes.len() != 16 {
            return Err(QcFault { message: "incompatible host checkpoint".to_string(), statement: 0, function_index: 0, call_stack: Vec::new() });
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
    host: QuakeCSourceHost,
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

    pub fn prepare_full(program: String, entity_text: String, weapon_stage: Option<String>, weapon_declaration: String) -> Result<Self, String> {
        if program.is_empty() {
            return Err("QuakeC program is required".to_string());
        }
        let module_id = program.clone();
        Ok(Self {
            host: QuakeCSourceHost::new(module_id.clone()),
            prepared: PreparedQuakeCSource { program, entity_text, weapon_stage, weapon_declaration },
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
    pub fn prepare_with_program(source_name: &str, bytes: Vec<u8>, entity_text: String, weapon_stage: Option<String>, weapon_declaration: String) -> Result<Self, String> {
        let program = load_qc_program(&bytes, None, source_name).map_err(|e| e.message.clone())?;
        let (variables_offset_bytes, entity_stride_bytes) = if program.api.kind == "q1-quakeworld" {
            let v = 104usize;
            (v, v + program.entity_field_words * 4)
        } else {
            let v = 96usize;
            (v, v + program.entity_field_words * 4)
        };
        let layout = EntityLayout { stride_bytes: entity_stride_bytes as u64, variables_offset_bytes: variables_offset_bytes as u64, field_words: program.entity_field_words as u64 };
        let entities = QcEntityMemory::new(layout, 64, 1).map_err(|e| format!("invalid entity memory: {e}"))?;
        let globals = program.initial_globals_words();
        let functions = program.to_machine_functions();
        let statements = program.statements.clone();
        let mut machine = QcMachine::new(globals, functions, statements);
        machine.set_program_strings(&program.strings);
        machine.set_fields(program.to_machine_fields());
        for def in &program.globals {
            machine.set_global_offset(def.name.clone(), def.offset);
        }
        let kind = if program.api.kind == "q1-quakeworld" { QcHostKind::QuakeWorld } else { QcHostKind::NetQuake };
        let builtins = create_builtins(None, HashSet::new(), kind, None, &HashSet::new(), HashMap::new());
        machine.set_builtins(builtins);
        machine.set_entities(entities);
        let start_frame_index = program.function_named("StartFrame").ok().map(|f| f.index);
        let first_executable_index = program.functions.iter().find(|f| f.first_statement >= 0 && !f.named_builtin).map(|f| f.index);
        let module_id = source_name.to_string();
        let prepared = PreparedQuakeCSource { program: source_name.to_string(), entity_text, weapon_stage, weapon_declaration };
        Ok(Self {
            host: QuakeCSourceHost::new(module_id.clone()),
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

    pub fn is_running(&self) -> bool { self.running }
    pub fn tick_count(&self) -> u64 { self.tick_count_val }
    pub fn current_time(&self) -> f64 { self.current_time_val }
    pub fn program(&self) -> Option<&QcProgram> { self.program.as_ref() }
    pub fn machine(&self) -> Option<&QcMachine> { self.machine.as_ref() }
    pub fn machine_mut(&mut self) -> Option<&mut QcMachine> { self.machine.as_mut() }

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
            let machine = self.machine.as_mut().ok_or_else(|| "QuakeC program not loaded".to_string())?;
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
        let program = self.program.as_ref().ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let machine = self.machine.as_ref().ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let api: &QuakeCApiIdentity = &program.api;
        let cp = capture_qc_checkpoint(machine, &self.module_id, &mut self.host, api, self.entity_stride_bytes, self.variables_offset_bytes).map_err(|f| f.message.clone())?;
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
        if program_digest == "sha256:35a2fdc3acb04bdafe8d0269f5327cd1d5b47971f1ef024429f1572d3201dc82" {
            base.push(("hipnotic:laser".to_string(), 225));
            base.push(("hipnotic:mjolnir".to_string(), 226));
            base.push(("hipnotic:proximity".to_string(), 6));
        }
        base
    }

    /// API identity gate: execution and program must agree.
    pub fn validate_quakec_api(execution_kind: &str, execution_version: &str, execution_crc: &str, program_kind: &str, program_version: &str, program_crc: &str) -> Result<(), String> {
        if execution_kind != program_kind || execution_version != program_version || execution_crc != program_crc {
            return Err("Shared QuakeC artifact API differs from the selected execution".to_string());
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
                if name.ends_with(".mdl") || name.ends_with(".spr") || name.ends_with(".bsp") || name.ends_with(".wav") {
                    names.insert(name.to_string());
                }
            }
        }
        for value in quake_formats::entities::parse_q1_entities(entity_text).ok().unwrap_or_default().iter().flat_map(|e| e.properties.iter().map(|p| p.value.clone())) {
            if value.ends_with(".mdl") || value.ends_with(".spr") || value.ends_with(".bsp") || value.ends_with(".wav") {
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
    pub fn prepare_resources(program_strings: &[u8], entity_text: &str, mut open: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<HashMap<String, bool>, String> {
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
        let program = self.program.as_ref().ok_or_else(|| "QuakeC program not loaded".to_string())?;
        let api = program.api.clone();
        let machine = self.machine.as_mut().ok_or_else(|| "QuakeC program not loaded".to_string())?;
        restore_qc_checkpoint(machine, &self.module_id, &mut self.host, checkpoint, &api, self.entity_stride_bytes, self.variables_offset_bytes).map_err(|f| f.message.clone())?;
        self.tick_count_val = self.host.tick_count;
        self.current_time_val = self.host.current_time;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minimal program image builder (ported from qc_program tests).
    fn push_u16(out: &mut Vec<u8>, v: u16) { out.extend_from_slice(&v.to_le_bytes()); }
    fn push_i32(out: &mut Vec<u8>, v: i32) { out.extend_from_slice(&v.to_le_bytes()); }

    fn string_table(strings: &[&str]) -> (Vec<u8>, HashMap<String, i32>) {
        let mut out = Vec::new();
        out.push(0);
        let mut map = HashMap::new();
        for s in strings {
            let off = out.len() as i32;
            map.insert((*s).to_string(), off);
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        (out, map)
    }

    fn program_image(
        crc: i32,
        entity_field_words: i32,
        strings: &[u8],
        statements: &[(u16, u16, u16, u16)],
        globals: &[(u16, u16, i32)],
        fields: &[(u16, u16, i32)],
        functions: &[(i32, i32, i32, i32, i32, i32, i32, [u8; 8])],
        values: &[u8],
    ) -> Vec<u8> {
        let mut statements_bytes = Vec::new();
        for (op, a, b, c) in statements { push_u16(&mut statements_bytes, *op); push_u16(&mut statements_bytes, *a); push_u16(&mut statements_bytes, *b); push_u16(&mut statements_bytes, *c); }
        let mut globals_bytes = Vec::new();
        for (t, o, n) in globals { push_u16(&mut globals_bytes, *t); push_u16(&mut globals_bytes, *o); push_i32(&mut globals_bytes, *n); }
        let mut fields_bytes = Vec::new();
        for (t, o, n) in fields { push_u16(&mut fields_bytes, *t); push_u16(&mut fields_bytes, *o); push_i32(&mut fields_bytes, *n); }
        let mut functions_bytes = Vec::new();
        for f in functions {
            push_i32(&mut functions_bytes, f.0); push_i32(&mut functions_bytes, f.1); push_i32(&mut functions_bytes, f.2);
            push_i32(&mut functions_bytes, f.3); push_i32(&mut functions_bytes, f.4); push_i32(&mut functions_bytes, f.5); push_i32(&mut functions_bytes, f.6);
            functions_bytes.extend_from_slice(&f.7);
        }
        let mut out = Vec::new();
        push_i32(&mut out, 6); push_i32(&mut out, crc);
        let mut offset = 60i32;
        let sections: [(i32, i32); 6] = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (offset + statements_bytes.len() as i32 + globals_bytes.len() as i32, fields.len() as i32),
            (offset + statements_bytes.len() as i32 + globals_bytes.len() as i32 + fields_bytes.len() as i32, functions.len() as i32),
            (offset + statements_bytes.len() as i32 + globals_bytes.len() as i32 + fields_bytes.len() as i32 + functions_bytes.len() as i32, strings.len() as i32),
            (offset + statements_bytes.len() as i32 + globals_bytes.len() as i32 + fields_bytes.len() as i32 + functions_bytes.len() as i32 + strings.len() as i32, (values.len() / 4) as i32),
        ];
        for (o, c) in sections { push_i32(&mut out, o); push_i32(&mut out, c); }
        push_i32(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes); out.extend_from_slice(&globals_bytes); out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes); out.extend_from_slice(strings); out.extend_from_slice(values);
        out
    }

    fn synthetic_program() -> Vec<u8> {
        let (strings, offsets) = string_table(&["ga", "gv", "gs", "op", "health", "origin", "builtins0", "StartFrame", "test.qc", "ex_centerprint"]);
        let mut values = vec![0u8; 64 * 4];
        values[10 * 4..10 * 4 + 4].copy_from_slice(&2.0f32.to_le_bytes());
        values[11 * 4..11 * 4 + 4].copy_from_slice(&3.0f32.to_le_bytes());
        program_image(5927, 16, &strings, &[(6, 10, 11, 1), (43, 1, 0, 0)],
            &[(2, 10, offsets["ga"]), (3, 20, offsets["gv"]), (0x8002, 30, offsets["gs"]), (99, 40, offsets["op"])],
            &[(2, 0, offsets["health"]), (3, 1, offsets["origin"])],
            &[(-1, 0, 0, 0, offsets["builtins0"], offsets["test.qc"], 0, [0; 8]),
              (0, 32, 1, 0, offsets["StartFrame"], offsets["test.qc"], 1, [1, 0, 0, 0, 0, 0, 0, 0]),
              (0, 0, 0, 0, offsets["ex_centerprint"], offsets["test.qc"], 0, [0; 8])],
            &values)
    }

    fn synthetic_blank() -> Vec<u8> { vec![0; 60] }

    #[test]
    fn prepare_and_gate() {
        assert!(QuakeCSource::prepare(String::new(), "entities".to_string()).is_err());
        let mut source = QuakeCSource::prepare("prog.qc".to_string(), "entities".to_string()).unwrap();
        assert!(source.start().is_ok());
        assert!(source.start().is_err());
        // Without loaded program tick fails closed
        assert!(source.tick().is_err());
        // With negative delta fails
        let mut src2 = QuakeCSource::prepare_with_program("progs.dat", synthetic_program(), "entities".to_string(), None, String::new()).unwrap();
        src2.start().unwrap();
        assert!(src2.tick_with_time(-1.0).is_err());
    }

    #[test]
    fn prepare_legs() {
        // API gate.
        assert!(QuakeCSource::validate_quakec_api("q1", "v1", "crc", "q1", "v1", "crc").is_ok());
        assert!(QuakeCSource::validate_quakec_api("q1", "v1", "crc", "q2", "v1", "crc").is_err());
        // Private messages.
        assert!(QuakeCSource::check_private_messages("q1-quakeworld", Some("known-retail")).is_ok());
        assert!(QuakeCSource::check_private_messages("q1-quakeworld", Some("q1-rerelease-private")).is_err());
        assert!(QuakeCSource::check_private_messages("q1", Some("q1-rerelease-private")).is_ok());
        // Digest-gated weapons.
        assert_eq!(QuakeCSource::native_weapons("sha256:other").len(), 8);
        let hipnotic = QuakeCSource::native_weapons("sha256:35a2fdc3acb04bdafe8d0269f5327cd1d5b47971f1ef024429f1572d3201dc82");
        assert_eq!(hipnotic.len(), 11);
        assert!(hipnotic.contains(&("hipnotic:laser".to_string(), 225)));
        // Scan finds program + entity resources.
        let strings = b"progs/player.mdl\0sound/missile.wav\0ignored.txt\0";
        let entity = "{\n\"classname\" \"worldspawn\"\n\"model\" \"maps/start.bsp\"\n}\n";
        let scanned = QuakeCSource::scan_precache_names(strings, entity);
        assert!(scanned.contains(&"progs/player.mdl".to_string()));
        assert!(scanned.contains(&"sound/missile.wav".to_string()));
        assert!(scanned.contains(&"maps/start.bsp".to_string()));
        assert!(!scanned.contains(&"ignored.txt".to_string()));
        // Wav under sound/ gate.
        let wav = {
            let mut v = Vec::new();
            v.extend_from_slice(b"RIFF");
            v.extend_from_slice(&[0u8; 4]);
            v.extend_from_slice(b"WAVE");
            v
        };
        let found = QuakeCSource::prepare_resources(strings, "", |key| {
            if key == "sound/sound/missile.wav" {
                Some(wav.clone())
            } else {
                None
            }
        })
        .unwrap();
        assert!(found.contains_key("sound/missile.wav"));
        // Invalid wav fails closed.
        assert!(QuakeCSource::prepare_resources(strings, "", |key| {
            if key == "sound/sound/missile.wav" {
                Some(b"NOPE".to_vec())
            } else {
                None
            }
        })
        .is_err());
    }

    #[test]
    fn weapon_stage_falls_back_to_declaration() {
        let prepared = PreparedQuakeCSource { program: "prologue".to_string(), entity_text: String::new(), weapon_stage: None, weapon_declaration: "declared".to_string() };
        assert_eq!(prepared_quakec_weapon_stage(&prepared), "declared");
        let prepared = PreparedQuakeCSource { weapon_stage: Some("staged".to_string()), ..prepared };
        assert_eq!(prepared_quakec_weapon_stage(&prepared), "staged");
    }

    #[test]
    fn tick_advances_guest_state() {
        let bytes = synthetic_program();
        let mut source = QuakeCSource::prepare_with_program("progs.dat", bytes, "entities".to_string(), None, String::new()).unwrap();
        source.start().unwrap();
        let initial_globals = source.machine().map(|m| m.get_float(1)).unwrap_or(0.0);
        // first tick executes StartFrame (AddF 2+3 -> slot 1)
        source.tick().unwrap();
        assert_eq!(source.tick_count(), 1);
        assert!(source.current_time() > 0.0);
        let after = source.machine().map(|m| m.get_float(1)).unwrap();
        assert_eq!(after, 5.0);
        assert_eq!(initial_globals, 0.0);
        // second tick advances further
        source.tick_with_time(0.016).unwrap();
        assert_eq!(source.tick_count(), 2);
        // checkpoint / restore roundtrip
        let cp = source.checkpoint().unwrap();
        source.tick().unwrap();
        assert_eq!(source.tick_count(), 3);
        source.restore_checkpoint(&cp).unwrap();
        assert_eq!(source.tick_count(), 2);
        // invalid program bytes fail closed
        assert!(QuakeCSource::prepare_with_program("progs.dat", synthetic_blank(), "e".to_string(), None, String::new()).is_err());
    }
}
