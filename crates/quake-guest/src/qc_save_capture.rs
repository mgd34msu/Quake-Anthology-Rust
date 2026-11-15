// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake I QuakeC save capture/restore.
//! Port of `src/compat/qc/q1-save.ts` (`captureQ1QuakeCSave`,
//! `restoreQ1QuakeCSave`, `Q1QuakeCSaveHost`, `Q1SaveHeader`,
//! `Q1UnknownSaveFields`) plus the pair kernels from
//! `src/compat/qc/save.ts` (`saveQcGlobalPairs`, `saveQcEntityPairs`,
//! `applyQcGlobalPairs`, `applyQcEntityPairs`, `parseQcValue`,
//! `savedValue`) that the capture/restore orchestration drives.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qc_save_capture;` to `lib.rs`.

use quake_persistence::q1_save::{Q1SaveData, Q1SaveFormat, QcTextPair};

use crate::qc_machine::{QcFault, QcMachine};
use crate::qc_program::{QcDefinition, QcProgram, QcValueType};

/// `Q1SaveHeader` in `q1-save.ts`: the save minus its record arrays.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SaveHeader {
    pub format: Q1SaveFormat,
    pub comment: String,
    pub spawn_parameters: Vec<f64>,
    pub skill: i64,
    pub map: String,
    pub time: f64,
    pub light_styles: Vec<String>,
    pub extension_text: String,
}

impl From<&Q1SaveData> for Q1SaveHeader {
    fn from(save: &Q1SaveData) -> Self {
        Self {
            format: save.format.clone(),
            comment: save.comment.clone(),
            spawn_parameters: save.spawn_parameters.clone(),
            skill: save.skill,
            map: save.map.clone(),
            time: save.time,
            light_styles: save.light_styles.clone(),
            extension_text: save.extension_text.clone(),
        }
    }
}

/// `Q1QuakeCSaveHost` in `q1-save.ts`: the original host's free-flag and
/// header restoration around the record loading (`Host_Loadgame_f`).
pub trait Q1QuakeCSaveHost {
    /// Unlink old entities and prepare the original host's free flags
    /// before record loading.
    fn begin(&mut self, entity_count: usize);
    /// Update host metadata and link a non-free edict without executing
    /// its spawn function.
    fn entity(&mut self, slot: usize, free: bool);
    /// Restore server time, spawn parameters, light styles and other
    /// header-owned state.
    fn finish(&mut self, header: &Q1SaveHeader);
}

/// `Q1UnknownSaveFields` in `q1-save.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1UnknownSaveFields {
    pub globals: Vec<QcTextPair>,
    pub entities: Vec<(usize, Vec<QcTextPair>)>,
}

/// One parsed text value, ready to apply at a definition offset.
#[derive(Clone, Debug, PartialEq)]
pub enum QcParsedValue {
    Int { offset: usize, value: i32 },
    Float { offset: usize, value: f32 },
    Float3 { offset: usize, value: [f32; 3] },
    None,
}

/// `newString` in `save.ts`: `\n` escapes fold to newlines, other
/// backslashes stay literal.
fn new_string(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character == '\\' {
            match chars.next() {
                Some('n') => result.push('\n'),
                _ => result.push('\\'),
            }
        } else {
            result.push(character);
        }
    }
    result
}

/// `parseQcValue` in `save.ts`, returned as a pending word write so
/// callers can apply it to entity words or global words alike.
pub fn parse_qc_value(
    machine: &mut QcMachine,
    program: &QcProgram,
    definition: &QcDefinition,
    text: &str,
) -> Result<QcParsedValue, String> {
    let offset = definition.offset;
    match definition.value_type {
        QcValueType::String => {
            let string = new_string(text);
            let reference = machine
                .strings_mut()
                .allocate(&string)
                .map_err(|fault| fault_message(&fault))?;
            Ok(QcParsedValue::Int {
                offset,
                value: reference as i32,
            })
        }
        QcValueType::Float => Ok(QcParsedValue::Float {
            offset,
            value: quake_core::cvars::quake_atof(text) as f32,
        }),
        QcValueType::Vector => {
            let mut component = [0f32; 3];
            let mut start = 0usize;
            for index in 0..3 {
                // `indexOf(" ", start)` in TS, with the end of the text
                // when no space remains; `slice(start, end)` is empty
                // once `start` passes the end.
                let end = if start >= text.len() {
                    text.len()
                } else {
                    match text[start..].find(' ') {
                        Some(position) => start + position,
                        None => text.len(),
                    }
                };
                let fragment = if start >= end { "" } else { &text[start..end] };
                component[index] = quake_core::cvars::quake_atof(fragment) as f32;
                start = end + 1;
            }
            Ok(QcParsedValue::Float3 {
                offset,
                value: component,
            })
        }
        QcValueType::Entity => {
            let slot = quake_core::cvars::quake_atof(text);
            let reference = machine
                .entity_reference(slot.trunc() as usize)
                .map_err(|fault| fault_message(&fault))?;
            Ok(QcParsedValue::Int {
                offset,
                value: reference as i32,
            })
        }
        QcValueType::Function => {
            let function = program
                .function_named(text)
                .map_err(|error| error.to_string())?;
            Ok(QcParsedValue::Int {
                offset,
                value: function.index as i32,
            })
        }
        QcValueType::Field => {
            let field = program
                .field_definition(text)
                .ok_or_else(|| format!("cannot find field {text}"))?;
            Ok(QcParsedValue::Int {
                offset,
                value: machine.get_int(field.offset),
            })
        }
        QcValueType::Void => Ok(QcParsedValue::None),
        QcValueType::Pointer | QcValueType::Opaque => Err(format!(
            "text parsing is unavailable for QC type {} ({}); restore raw state instead",
            definition.native_type, definition.name
        )),
    }
}

fn fault_message(fault: &QcFault) -> String {
    fault.message.clone()
}

/// `savedValue` in `save.ts`: the text form of one definition's value.
/// `word` reads the raw word at an offset (entity words or globals).
pub fn saved_value(
    machine: &QcMachine,
    program: &QcProgram,
    definition: &QcDefinition,
    word: impl Fn(usize) -> i32,
) -> Result<String, String> {
    let offset = definition.offset;
    match definition.value_type {
        QcValueType::String => {
            let text = machine
                .strings()
                .get(word(offset))
                .map_err(|fault| fault.message)?;
            Ok(text)
        }
        QcValueType::Float => {
            let value = f32::from_bits(word(offset) as u32);
            Ok(quake_core::cvar_numbers::cvar_value_text(value, false)?)
        }
        QcValueType::Vector => {
            let components = [
                quake_core::cvar_numbers::cvar_value_text(
                    f32::from_bits(word(offset) as u32),
                    false,
                )?,
                quake_core::cvar_numbers::cvar_value_text(
                    f32::from_bits(word(offset + 1) as u32),
                    false,
                )?,
                quake_core::cvar_numbers::cvar_value_text(
                    f32::from_bits(word(offset + 2) as u32),
                    false,
                )?,
            ];
            Ok(components.join(" "))
        }
        QcValueType::Entity => {
            let slot = machine
                .entity_slot(word(offset) as i64)
                .map_err(|fault| fault.message)?;
            Ok(slot.to_string())
        }
        QcValueType::Function => {
            let function = program
                .function_at(word(offset) as usize)
                .map_err(|error| error.to_string())?;
            Ok(function.name.clone())
        }
        QcValueType::Field => {
            let offset = word(offset) as usize;
            program
                .fields
                .iter()
                .find(|candidate| candidate.offset == offset)
                .map(|field| field.name.clone())
                .ok_or_else(|| format!("cannot save field offset {offset}"))
        }
        QcValueType::Void => Ok("void".to_string()),
        QcValueType::Pointer | QcValueType::Opaque => Err(format!(
            "text saving is unavailable for QC type {} ({}); save raw state instead",
            definition.native_type, definition.name
        )),
    }
}

/// `saveQcGlobalPairs` in `save.ts`.
pub fn save_qc_global_pairs(
    machine: &QcMachine,
    program: &QcProgram,
) -> Result<Vec<QcTextPair>, String> {
    let mut pairs = Vec::new();
    for definition in &program.globals {
        if !definition.save {
            continue;
        }
        if !matches!(
            definition.value_type,
            QcValueType::String | QcValueType::Float | QcValueType::Entity
        ) {
            continue;
        }
        let value = saved_value(machine, program, definition, |offset| {
            machine.get_int(offset)
        })?;
        pairs.push(QcTextPair {
            key: definition.name.clone(),
            value,
        });
    }
    Ok(pairs)
}

fn entities_handle(
    machine: &QcMachine,
) -> Result<std::rc::Rc<std::cell::RefCell<crate::qc_entities::QcEntityMemory>>, String> {
    machine
        .entities_handle()
        .ok_or_else(|| "QC machine has no entity memory".to_string())
}

/// `saveQcEntityPairs` in `save.ts`.
pub fn save_qc_entity_pairs(
    machine: &QcMachine,
    program: &QcProgram,
    slot: usize,
    free: bool,
) -> Result<Vec<QcTextPair>, String> {
    if free {
        return Ok(Vec::new());
    }
    let handle = entities_handle(machine)?;
    let mut guard = handle.borrow_mut();
    let words = guard.at(slot).map_err(|error| error)?;
    let mut result = Vec::new();
    for definition in program.fields.iter().skip(1) {
        if definition.name.len() >= 2
            && definition.name.as_bytes()[definition.name.len() - 2] == b'_'
        {
            continue;
        }
        let count = if definition.value_type == QcValueType::Vector {
            3
        } else {
            1
        };
        let mut nonzero = false;
        for component in 0..count {
            if words
                .int(definition.offset + component)
                .map_err(|error| error)?
                != 0
            {
                nonzero = true;
            }
        }
        if !nonzero {
            continue;
        }
        let value = saved_value(machine, program, definition, |offset| {
            words.int(offset).unwrap_or(0)
        })?;
        result.push(QcTextPair {
            key: definition.name.clone(),
            value,
        });
    }
    Ok(result)
}

/// `applyQcGlobalPairs` in `save.ts`: returns the unknown pairs.
pub fn apply_qc_global_pairs(
    machine: &mut QcMachine,
    program: &QcProgram,
    pairs: &[QcTextPair],
) -> Result<Vec<QcTextPair>, String> {
    let mut unknown = Vec::new();
    for pair in pairs {
        match program.global_definition(&pair.key) {
            None => unknown.push(pair.clone()),
            Some(definition) => {
                let parsed = parse_qc_value(machine, program, definition, &pair.value)?;
                apply_global_write(machine, parsed);
            }
        }
    }
    Ok(unknown)
}

fn apply_global_write(machine: &mut QcMachine, parsed: QcParsedValue) {
    match parsed {
        QcParsedValue::Int { offset, value } => machine.set_int(offset, value),
        QcParsedValue::Float { offset, value } => machine.set_float(offset, value),
        QcParsedValue::Float3 { offset, value } => {
            for (component, current) in value.iter().enumerate() {
                machine.set_float(offset + component, *current);
            }
        }
        QcParsedValue::None => {}
    }
}

/// `applyQcEntityPairs` in `save.ts`: returns the parse result.
pub fn apply_qc_entity_pairs(
    machine: &mut QcMachine,
    program: &QcProgram,
    slot: usize,
    pairs: &[QcTextPair],
) -> Result<crate::qc_save::QcEntityParseResult, String> {
    let handle = entities_handle(machine)?;
    {
        let mut guard = handle.borrow_mut();
        let mut words = guard.at(slot).map_err(|error| error)?;
        if slot != 0 {
            words.bytes_mut().fill(0);
        }
    }
    let mut unknown = Vec::new();
    let mut retained = Vec::new();
    for pair in pairs {
        let angle = pair.key == "angle";
        let mut key = if angle {
            "angles".to_string()
        } else if pair.key == "light" {
            "light_lev".to_string()
        } else {
            pair.key.clone()
        };
        if program.api.kind == "q1-netquake" {
            key = key.trim_end_matches(' ').to_string();
        }
        if key.starts_with('_') {
            continue;
        }
        retained.push(QcTextPair {
            key: key.clone(),
            value: pair.value.clone(),
        });
        let Some(definition) = program.field_definition(&key) else {
            unknown.push(QcTextPair {
                key,
                value: pair.value.clone(),
            });
            continue;
        };
        let definition = definition.clone();
        let text = if angle {
            format!("0 {} 0", pair.value)
        } else {
            pair.value.clone()
        };
        let parsed = parse_qc_value(machine, program, &definition, &text)?;
        {
            let mut guard = handle.borrow_mut();
            let mut words = guard.at(slot).map_err(|error| error)?;
            match parsed {
            QcParsedValue::Int { offset, value } => {
                words.set_int(offset, value).map_err(|error| error)?;
            }
            QcParsedValue::Float { offset, value } => {
                words.set_float(offset, value).map_err(|error| error)?;
            }
            QcParsedValue::Float3 { offset, value } => {
                for (component, current) in value.iter().enumerate() {
                    words
                        .set_float(offset + component, *current)
                        .map_err(|error| error)?;
                }
            }
            QcParsedValue::None => {}
        }
        }
    }
    Ok(crate::qc_save::QcEntityParseResult {
        empty: pairs.is_empty(),
        unknown,
        retained,
    })
}

/// `captureQ1QuakeCSave` in `q1-save.ts`.
pub fn capture_q1_quakec_save(
    machine: &QcMachine,
    program: &QcProgram,
    header: Q1SaveHeader,
    is_free: &dyn Fn(usize) -> bool,
) -> Result<Q1SaveData, String> {
    // The VM checks both interpreted and host-builtin reentry, which
    // depth alone cannot do.
    machine.snapshot().map_err(|fault| fault.message)?;
    let handle = entities_handle(machine)?;
    let count = handle.borrow().count();
    let mut entities = Vec::with_capacity(count);
    for slot in 0..count {
        entities.push(save_qc_entity_pairs(machine, program, slot, is_free(slot))?);
    }
    Ok(Q1SaveData {
        format: header.format,
        comment: header.comment,
        spawn_parameters: header.spawn_parameters,
        skill: header.skill,
        map: header.map,
        time: header.time,
        light_styles: header.light_styles,
        globals: save_qc_global_pairs(machine, program)?,
        entities,
        extension_text: header.extension_text,
    })
}

/// `restoreQ1QuakeCSave` in `q1-save.ts`. Applies after loading the
/// matching progs and map baseline, as `Host_Loadgame_f` does.
pub fn restore_q1_quakec_save(
    machine: &mut QcMachine,
    program: &QcProgram,
    save: &Q1SaveData,
    host: &mut dyn Q1QuakeCSaveHost,
) -> Result<Q1UnknownSaveFields, String> {
    machine.snapshot().map_err(|fault| fault.message)?;
    let handle = entities_handle(machine)?;
    let capacity = handle.borrow().capacity();
    if save.entities.is_empty() || save.entities.len() > capacity {
        return Err(
            "q1.entities: saved edict count exceeds the selected guest capacity".to_string(),
        );
    }
    host.begin(save.entities.len());
    handle
        .borrow_mut()
        .set_count(save.entities.len())
        .map_err(|error| error)?;
    // Saved entity references may point forward, so install the complete
    // source count first.
    let globals = apply_qc_global_pairs(machine, program, &save.globals)?;
    let mut entities = Vec::new();
    for (slot, pairs) in save.entities.iter().enumerate() {
        handle
            .borrow_mut()
            .at(slot)
            .map_err(|error| error)?
            .bytes_mut()
            .fill(0);
        let parsed = apply_qc_entity_pairs(machine, program, slot, pairs)?;
        if !parsed.unknown.is_empty() {
            entities.push((slot, parsed.unknown));
        }
        host.entity(slot, parsed.empty);
    }
    let header = Q1SaveHeader::from(save);
    host.finish(&header);
    Ok(Q1UnknownSaveFields { globals, entities })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
    use crate::qc_program::load_qc_program;

    struct HeaderProbe {
        begun: Option<usize>,
        entities: Vec<(usize, bool)>,
        finished: bool,
    }

    impl Q1QuakeCSaveHost for HeaderProbe {
        fn begin(&mut self, entity_count: usize) {
            self.begun = Some(entity_count);
        }
        fn entity(&mut self, slot: usize, free: bool) {
            self.entities.push((slot, free));
        }
        fn finish(&mut self, _header: &Q1SaveHeader) {
            self.finished = true;
        }
    }

    fn push_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn string_table(names: &[&str]) -> (Vec<u8>, std::collections::HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = std::collections::HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }

    fn program_image(
        strings: &[u8],
        globals: &[(u16, u16, i32)],
        fields: &[(u16, u16, i32)],
        values: &[u8],
    ) -> Vec<u8> {
        let mut globals_bytes = Vec::new();
        for (raw_type, offset, name) in globals {
            push_u16(&mut globals_bytes, *raw_type);
            push_u16(&mut globals_bytes, *offset);
            push_i32(&mut globals_bytes, *name);
        }
        let mut fields_bytes = Vec::new();
        for (raw_type, offset, name) in fields {
            push_u16(&mut fields_bytes, *raw_type);
            push_u16(&mut fields_bytes, *offset);
            push_i32(&mut fields_bytes, *name);
        }
        let functions_bytes = [0u8; 32];
        let statements_bytes = [0u8; 8];
        let mut out = Vec::new();
        push_i32(&mut out, 6);
        push_i32(&mut out, 5927);
        let sections: [(i32, i32); 6] = [
            (60, 1),
            (60 + statements_bytes.len() as i32, globals.len() as i32),
            (60 + globals_bytes.len() as i32, fields.len() as i32),
            (
                60 + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                1,
            ),
            (
                60 + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + 32,
                strings.len() as i32,
            ),
            (
                60 + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + 32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (section_offset, count) in sections {
            push_i32(&mut out, section_offset);
            push_i32(&mut out, count);
        }
        push_i32(&mut out, 16);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }

    fn fixture() -> (QcMachine, QcProgram) {
        let (strings, offsets) = string_table(&[
            "msg", "time", "skip", "gone", "origin", "health", "seed_", "seed", "seed2",
        ]);
        let values = vec![0u8; 64 * 4];
        let image = program_image(
            &strings,
            &[
                (0x8001, 0, offsets["msg"]),
                (0x8002, 1, offsets["time"]),
                (0x8003, 2, offsets["skip"]),
                (2, 5, offsets["gone"]),
            ],
            &[
                (0, 0, offsets["seed"]),
                (3, 1, offsets["origin"]),
                (2, 4, offsets["health"]),
                (2, 5, offsets["seed_"]),
            ],
            &values,
        );
        let program = load_qc_program(&image, None, "fixture.dat").unwrap();
        let entities = QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 64,
                variables_offset_bytes: 0,
                field_words: 16,
            },
            4,
            2,
        )
        .unwrap();
        let mut machine = QcMachine::new(vec![0; 64], Vec::new(), Vec::new());
        // Production installs program strings (qc_mod_provider.rs);
        // without them `save_qc_global_pairs` faults on string globals.
        machine.set_program_strings(&program.strings);
        machine.set_entities(entities);
        (machine, program)
    }

    #[test]
    fn capture_and_restore_round_trip() {
        let (mut machine, program) = fixture();
        let header = Q1SaveHeader {
            format: Q1SaveFormat::V5,
            comment: "fixture".to_string(),
            spawn_parameters: vec![0.0],
            skill: 2,
            map: "start".to_string(),
            time: 3.0,
            light_styles: vec!["m".to_string()],
            extension_text: String::new(),
        };
        let save = capture_q1_quakec_save(&machine, &program, header, &|slot| slot == 1).unwrap();
        assert_eq!(save.entities.len(), 2);
        assert!(save.entities[1].is_empty());
        assert!(save.globals.iter().all(|pair| pair.key != "gone"));
        let mut probe = HeaderProbe {
            begun: None,
            entities: Vec::new(),
            finished: false,
        };
        let unknown = restore_q1_quakec_save(&mut machine, &program, &save, &mut probe).unwrap();
        assert_eq!(probe.begun, Some(2));
        assert_eq!(probe.entities, vec![(0, true), (1, true)]);
        assert!(probe.finished);
        assert!(unknown.entities.is_empty());
    }

    #[test]
    fn apply_splits_unknown_and_angle() {
        let (mut machine, program) = fixture();
        let unknown = apply_qc_global_pairs(
            &mut machine,
            &program,
            &[QcTextPair {
                key: "absent".to_string(),
                value: "7".to_string(),
            }],
        )
        .unwrap();
        assert_eq!(unknown.len(), 1);
        let parsed = apply_qc_entity_pairs(
            &mut machine,
            &program,
            0,
            &[
                QcTextPair {
                    key: "angle".to_string(),
                    value: "90".to_string(),
                },
                QcTextPair {
                    key: "bogus".to_string(),
                    value: "1".to_string(),
                },
            ],
        )
        .unwrap();
        assert_eq!(parsed.retained[0].key, "angles");
        assert_eq!(
            parsed.unknown.len(),
            2,
            "angles has no field, bogus is unknown"
        );
        assert!(!parsed.empty);
    }
}
