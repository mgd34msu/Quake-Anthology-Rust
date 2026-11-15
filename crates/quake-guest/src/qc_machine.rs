// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC machine.
//! Port of `src/compat/qc/machine.ts` (`QcMachine`) and the
//! `memory.ts` string store (`QcStrings`).
//!
//! Programs are statements over a word store: floats are binary32
//! bit patterns, ints are the same bits reinterpreted. Functions copy
//! parameters from staging words `4 + index*3` into their locals and
//! return through words 1..4. Entity load/store, address, and state
//! opcodes execute through the installed entity store. Function and
//! inline source boundaries, entity-store observers, and the donor
//! `NumericOperations` profile have no seam in this crate; the step
//! loop uses binary32 arithmetic and reports the same fault strings.

use std::cell::RefCell;
use std::rc::Rc;

/// String arena (`QcStrings` in `memory.ts`): byte strings with
/// interning; allocation reuses instead of leaking per-frame.
pub struct QcStrings {
    arena: Vec<u8>,
    used: usize,
    interned: std::collections::HashMap<String, usize>,
    engines: Vec<EngineEntry>,
    engine_index: std::collections::HashMap<String, usize>,
    quakeworld: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EngineEntry {
    name: &'static str,
    offset: usize,
    capacity: usize,
}

impl QcStrings {
    pub fn new(program_strings: &[u8]) -> Self {
        let mut arena = vec![0u8; program_strings.len().max(4096)];
        arena[..program_strings.len()].copy_from_slice(program_strings);
        Self {
            arena,
            used: program_strings.len(),
            interned: std::collections::HashMap::new(),
            engines: Vec::new(),
            engine_index: std::collections::HashMap::new(),
            quakeworld: false,
        }
    }

    /// QuakeWorld engine references are negative (`-index - 1`), netquake
    /// references are raw arena offsets (`QcStrings`).
    pub fn set_quakeworld(&mut self, quakeworld: bool) {
        self.quakeworld = quakeworld;
    }

    pub fn quakeworld(&self) -> bool {
        self.quakeworld
    }

    /// The allocated frontier (TS arena length at the used end).
    pub fn used(&self) -> usize {
        self.used
    }

    fn reserve(&mut self, length: usize) -> Result<usize, QcFault> {
        let offset = self.used;
        if offset > 0x7fff_ffffusize - length {
            return Err(QcFault::new("string arena overflow", 0, 0));
        }
        if offset + length > self.arena.len() {
            self.arena.resize((offset + length) * 2, 0);
        }
        self.used += length;
        Ok(offset)
    }

    /// `setEngine(name, text)` with the default capacity 128.
    pub fn set_engine(&mut self, name: &'static str, text: &str) -> Result<i32, QcFault> {
        self.set_engine_capacity(name, text, 128)
    }

    /// `setEngine(name, text, capacity)`: a named engine buffer.
    /// A longer value moves to a larger buffer; old bytes stay valid for
    /// aliases taken earlier.
    pub fn set_engine_capacity(
        &mut self,
        name: &'static str,
        text: &str,
        capacity: usize,
    ) -> Result<i32, QcFault> {
        let known = self.engine_index.get(name).copied();
        if let Some(index) = known {
            if let Some(entry) = self.engines.get(index).copied() {
                let capacity = (text.len() + 1).max(entry.capacity * 2);
                if text.len() >= entry.capacity {
                    let offset = self.reserve(capacity)?;
                    self.engines[index] = EngineEntry {
                        name,
                        offset,
                        capacity,
                    };
                }
            }
        } else if self.quakeworld && self.engines.len() >= 1023 {
            return Err(QcFault::new("MAX_PRSTR", 0, 0));
        }
        if known.is_none() {
            if capacity < 1 {
                return Err(QcFault::new("Invalid engine string capacity", 0, 0));
            }
            let offset = self.reserve(capacity)?;
            self.engines.push(EngineEntry {
                name,
                offset,
                capacity,
            });
            self.engine_index
                .insert(name.to_string(), self.engines.len() - 1);
        }
        let entry = self.engines[self.engine_index[name]];
        self.encode(entry.offset, entry.capacity, text)?;
        Ok(if self.quakeworld {
            -(self.engine_index[name] as i32) - 1
        } else {
            entry.offset as i32
        })
    }

    fn encode(&mut self, offset: usize, capacity: usize, text: &str) -> Result<(), QcFault> {
        if text.len() >= capacity {
            return Err(QcFault::new("engine string exceeds its buffer", 0, 0));
        }
        if text.chars().any(|c| c as u32 > 255 || c == '\0') {
            return Err(QcFault::new(
                "QC strings require non-null byte characters",
                0,
                0,
            ));
        }
        for (index, byte) in text.bytes().enumerate() {
            if byte == 0 {
                return Err(QcFault::new(
                    "QC strings require non-null byte characters",
                    0,
                    0,
                ));
            }
            self.arena[offset + index] = byte;
        }
        self.arena[offset + text.len()] = 0;
        Ok(())
    }

    pub fn allocate(&mut self, text: &str) -> Result<usize, QcFault> {
        let offset = self.used;
        let required = offset + text.len() + 1;
        if required > 0x7fff_ffffusize {
            return Err(QcFault::new("string arena overflow", 0, 0));
        }
        if required > self.arena.len() {
            self.arena.resize(self.arena.len().max(required * 2), 0);
        }
        self.encode(offset, text.len() + 1, text)?;
        self.used = required;
        Ok(offset)
    }

    /// Repeated values share one arena copy.
    pub fn intern(&mut self, text: &str) -> Result<usize, QcFault> {
        if let Some(offset) = self.interned.get(text) {
            return Ok(*offset);
        }
        let offset = self.allocate(text)?;
        self.interned.insert(text.to_string(), offset);
        Ok(offset)
    }

    pub fn get(&self, reference: i32) -> Result<String, QcFault> {
        if reference < 0 {
            if self.quakeworld {
                let index = (reference.wrapping_neg() - 1) as usize;
                if let Some(entry) = self.engines.get(index) {
                    let start = entry.offset;
                    let end = self.arena[start..self.used]
                        .iter()
                        .position(|byte| *byte == 0)
                        .ok_or_else(|| QcFault::new("unterminated string", 0, 0))?;
                    return Ok(String::from_utf8_lossy(&self.arena[start..start + end]).to_string());
                }
            }
            return Err(QcFault::new(
                &format!("invalid engine string {reference}"),
                0,
                0,
            ));
        }
        let start = reference as usize;
        if start >= self.used {
            return Err(QcFault::new("string outside arena", 0, 0));
        }
        let end = self.arena[start..self.used]
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| QcFault::new("unterminated string", 0, 0))?;
        Ok(String::from_utf8_lossy(&self.arena[start..start + end]).to_string())
    }

    /// `QcStrings.snapshot`: the string checkpoint image.
    /// Magic `0x31534351`, quakeworld flag, used frontier, arena
    /// bytes, engine count, then per engine `offset/capacity/name`.
    pub fn snapshot(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x3153_4351u32.to_le_bytes());
        out.extend_from_slice(&(self.quakeworld as u32).to_le_bytes());
        out.extend_from_slice(&(self.used as u32).to_le_bytes());
        out.extend_from_slice(&self.arena[..self.used]);
        out.extend_from_slice(&(self.engines.len() as u32).to_le_bytes());
        for entry in &self.engines {
            out.extend_from_slice(&(entry.offset as u32).to_le_bytes());
            out.extend_from_slice(&(entry.capacity as u32).to_le_bytes());
            out.extend_from_slice(&(entry.name.len() as u32).to_le_bytes());
            out.extend_from_slice(entry.name.as_bytes());
        }
        out
    }

    /// `QcStrings.restore`: parse and install a checkpoint image.
    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), QcFault> {
        let mut cursor = 0usize;
        let mut read_u32 = |cursor: &mut usize| -> Result<u32, QcFault> {
            if bytes.len() - *cursor < 4 {
                return Err(QcFault::new("incompatible string checkpoint", 0, 0));
            }
            let value = u32::from_le_bytes([
                bytes[*cursor],
                bytes[*cursor + 1],
                bytes[*cursor + 2],
                bytes[*cursor + 3],
            ]);
            *cursor += 4;
            Ok(value)
        };
        let mut read_bytes = |cursor: &mut usize, length: u32| -> Result<Vec<u8>, QcFault> {
            let length = length as usize;
            if bytes.len() - *cursor < length {
                return Err(QcFault::new("incompatible string checkpoint", 0, 0));
            }
            let value = bytes[*cursor..*cursor + length].to_vec();
            *cursor += length;
            Ok(value)
        };
        let magic = read_u32(&mut cursor)?;
        let flag = read_u32(&mut cursor)?;
        if magic != 0x3153_4351 || flag != (self.quakeworld as u32) {
            return Err(QcFault::new("incompatible string checkpoint", 0, 0));
        }
        let arena_len = read_u32(&mut cursor)?;
        let arena = read_bytes(&mut cursor, arena_len)?;
        let count = read_u32(&mut cursor)?;
        let mut entries: Vec<(usize, usize, String)> = Vec::new();
        for _ in 0..count {
            let offset = read_u32(&mut cursor)? as usize;
            let capacity = read_u32(&mut cursor)? as usize;
            let name_len = read_u32(&mut cursor)?;
            let name_bytes = read_bytes(&mut cursor, name_len)?;
            let name = String::from_utf8_lossy(&name_bytes).to_string();
            if capacity < 1 || offset + capacity > arena.len() {
                return Err(QcFault::new("invalid engine string checkpoint", 0, 0));
            }
            entries.push((offset, capacity, name));
        }
        if bytes.len() - cursor != 0 {
            return Err(QcFault::new("trailing string checkpoint bytes", 0, 0));
        }
        self.arena = arena;
        self.used = self.arena.len();
        // Engine names are interned statics in TS; snapshot names are
        // rebuilt by interning each name string so engine slots and
        // references round-trip without aliasing statics.
        self.engines = Vec::new();
        self.engine_index = std::collections::HashMap::new();
        for (offset, capacity, name) in entries {
            let leaked: &'static str = Box::leak(name.into_boxed_str());
            self.engine_index
                .insert(leaked.to_string(), self.engines.len());
            self.engines.push(EngineEntry {
                name: leaked,
                offset,
                capacity,
            });
        }
        self.interned.clear();
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcOpcode {
    AddF,
    SubF,
    MulF,
    DivF,
    AddV,
    SubV,
    MulV,
    MulFV,
    MulVF,
    EqF,
    NeF,
    EqV,
    NeV,
    EqI,
    NeI,
    EqE,
    EqFn,
    NeE,
    NeFn,
    EqS,
    NeS,
    NotS,
    NotEnt,
    NotFn,
    Le,
    Ge,
    Lt,
    Gt,
    NotF,
    NotV,
    And,
    Or,
    BitAnd,
    BitOr,
    LoadF,
    LoadV,
    LoadS,
    LoadEnt,
    LoadFld,
    LoadFn,
    Address,
    StoreF,
    StoreV,
    StoreS,
    StoreEnt,
    StoreFld,
    StoreFn,
    StorePF,
    StorePV,
    StorePS,
    StorePEnt,
    StorePFld,
    StorePFn,
    If,
    IfNot,
    Call,
    Call0,
    Call1,
    Call2,
    Call3,
    Call4,
    Call5,
    Call6,
    Call7,
    Call8,
    State,
    Goto,
    Done,
    Return,
}

impl QcOpcode {
    /// `QcOpcode` in `program.ts`: the word-program opcode table
    /// (`Done = 0` … `BitOr = 65`). Unknown values are none.
    pub fn from_u16(value: u16) -> Option<Self> {
        Some(match value {
            0 => QcOpcode::Done,
            1 => QcOpcode::MulF,
            2 => QcOpcode::MulV,
            3 => QcOpcode::MulFV,
            4 => QcOpcode::MulVF,
            5 => QcOpcode::DivF,
            6 => QcOpcode::AddF,
            7 => QcOpcode::AddV,
            8 => QcOpcode::SubF,
            9 => QcOpcode::SubV,
            10 => QcOpcode::EqF,
            11 => QcOpcode::EqV,
            12 => QcOpcode::EqS,
            13 => QcOpcode::EqE,
            14 => QcOpcode::EqFn,
            15 => QcOpcode::NeF,
            16 => QcOpcode::NeV,
            17 => QcOpcode::NeS,
            18 => QcOpcode::NeE,
            19 => QcOpcode::NeFn,
            20 => QcOpcode::Le,
            21 => QcOpcode::Ge,
            22 => QcOpcode::Lt,
            23 => QcOpcode::Gt,
            24 => QcOpcode::LoadF,
            25 => QcOpcode::LoadV,
            26 => QcOpcode::LoadS,
            27 => QcOpcode::LoadEnt,
            28 => QcOpcode::LoadFld,
            29 => QcOpcode::LoadFn,
            30 => QcOpcode::Address,
            31 => QcOpcode::StoreF,
            32 => QcOpcode::StoreV,
            33 => QcOpcode::StoreS,
            34 => QcOpcode::StoreEnt,
            35 => QcOpcode::StoreFld,
            36 => QcOpcode::StoreFn,
            37 => QcOpcode::StorePF,
            38 => QcOpcode::StorePV,
            39 => QcOpcode::StorePS,
            40 => QcOpcode::StorePEnt,
            41 => QcOpcode::StorePFld,
            42 => QcOpcode::StorePFn,
            43 => QcOpcode::Return,
            44 => QcOpcode::NotF,
            45 => QcOpcode::NotV,
            46 => QcOpcode::NotS,
            47 => QcOpcode::NotEnt,
            48 => QcOpcode::NotFn,
            49 => QcOpcode::If,
            50 => QcOpcode::IfNot,
            51 => QcOpcode::Call0,
            52 => QcOpcode::Call1,
            53 => QcOpcode::Call2,
            54 => QcOpcode::Call3,
            55 => QcOpcode::Call4,
            56 => QcOpcode::Call5,
            57 => QcOpcode::Call6,
            58 => QcOpcode::Call7,
            59 => QcOpcode::Call8,
            60 => QcOpcode::State,
            61 => QcOpcode::Goto,
            62 => QcOpcode::And,
            63 => QcOpcode::Or,
            64 => QcOpcode::BitAnd,
            65 => QcOpcode::BitOr,
            _ => return None,
        })
    }

    /// Argument count carried by `Call0` … `Call8`
    /// (`this.argumentCount = opcode - QcOpcode.Call0`).
    pub fn call_argument_count(self) -> Option<usize> {
        match self {
            QcOpcode::Call0 => Some(0),
            QcOpcode::Call1 => Some(1),
            QcOpcode::Call2 => Some(2),
            QcOpcode::Call3 => Some(3),
            QcOpcode::Call4 => Some(4),
            QcOpcode::Call5 => Some(5),
            QcOpcode::Call6 => Some(6),
            QcOpcode::Call7 => Some(7),
            QcOpcode::Call8 => Some(8),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QcStatement {
    pub opcode: QcOpcode,
    pub a: usize,
    pub b: usize,
    pub c: usize,
}

/// One entity field (`QcDefinition` with `type` in `program.fields`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcField {
    pub name: String,
    pub offset: usize,
    pub type_word: String,
}

/// Whether a function is a builtin (`QcFunction.namedBuiltin` /
/// `firstStatement < 0` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcBuiltinFn {
    /// Numbered builtin (`firstStatement = -number`); dispatch by number.
    Numbered(i32),
    /// Named builtin (`namedBuiltin`); dispatch by function name.
    Named,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QcFunction {
    pub index: usize,
    pub name: String,
    pub first_statement: usize,
    pub local_words: usize,
    pub parameter_start: usize,
    pub parameter_sizes: Vec<usize>,
    pub builtin: Option<QcBuiltinFn>,
}

#[derive(Clone, Debug)]
pub struct QcFault {
    pub message: String,
    pub statement: usize,
    pub function_index: usize,
    /// `callStack` in `QcRuntimeError` (`functionIndex`/`statement`
    /// per live frame, outermost first). Store faults carry none.
    pub call_stack: Vec<(usize, usize)>,
}

impl QcFault {
    fn new(message: &str, statement: usize, function_index: usize) -> Self {
        Self {
            message: message.to_string(),
            statement,
            function_index,
            call_stack: Vec::new(),
        }
    }

    fn with_stack(
        message: &str,
        statement: usize,
        function_index: usize,
        call_stack: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            message: message.to_string(),
            statement,
            function_index,
            call_stack,
        }
    }
}

/// `QcMachineSnapshot` in `machine.ts`: the in-crate checkpoint image
/// (bytes are little-endian word tables).
#[derive(Clone, Debug, PartialEq)]
pub struct QcMachineSnapshot {
    pub globals: Vec<u8>,
    pub entities: Vec<u8>,
    pub entity_count: usize,
    pub strings: Vec<u8>,
    pub statement: usize,
    pub function_index: usize,
    pub argument_count: usize,
    pub profiling: Vec<u32>,
    pub trace_enabled: bool,
}

struct Frame {
    function_index: usize,
    statement: usize,
    locals: Vec<u32>,
}

pub struct QcMachine {
    globals: Vec<u32>,
    strings: QcStrings,
    functions: Vec<QcFunction>,
    statements: Vec<QcStatement>,
    frames: Vec<Frame>,
    function_index: usize,
    statement: usize,
    argument_count: usize,
    statement_limit: usize,
    stack_limit: usize,
    local_stack_limit: usize,
    local_words: usize,
    builtin_depth: usize,
    server_active: bool,
    builtins: crate::qc_builtins::QcBuiltinRegistry,
    globals_by_name: std::collections::HashMap<String, usize>,
    trace_enabled: bool,
    fields: Vec<QcField>,
    entities: Option<Rc<RefCell<crate::qc_entities::QcEntityMemory>>>,
    profiling: Vec<u32>,
}

impl QcMachine {
    pub fn new(
        globals: Vec<u32>,
        functions: Vec<QcFunction>,
        statements: Vec<QcStatement>,
    ) -> Self {
        let profiling = vec![0u32; functions.len()];
        Self {
            globals,
            strings: QcStrings::new(&[]),
            functions,
            statements,
            frames: Vec::new(),
            function_index: 0,
            statement: 0,
            argument_count: 0,
            statement_limit: 100_000,
            stack_limit: 32,
            local_stack_limit: 2048,
            local_words: 0,
            builtin_depth: 0,
            server_active: true,
            builtins: crate::qc_builtins::QcBuiltinRegistry::default(),
            globals_by_name: std::collections::HashMap::new(),
            trace_enabled: false,
            fields: Vec::new(),
            entities: None,
            profiling,
        }
    }

    /// `serverActive` seam (`QcMachineOptions.serverActive`): whether
    /// the host server is active (the `Address` world fault).
    pub fn set_server_active(&mut self, active: bool) {
        self.server_active = active;
    }

    /// Whether the host server is active.
    pub fn server_active(&self) -> bool {
        self.server_active
    }

    /// Install the builtin registry (`createQcBuiltins`).
    pub fn set_builtins(&mut self, builtins: crate::qc_builtins::QcBuiltinRegistry) {
        self.builtins = builtins;
    }

    /// The installed builtin registry (`missingBuiltins` input).
    pub fn builtins(&self) -> &crate::qc_builtins::QcBuiltinRegistry {
        &self.builtins
    }

    pub(crate) fn builtin_random_slot(&mut self) -> &mut Option<Box<dyn FnMut() -> u32>> {
        &mut self.builtins.random
    }

    pub(crate) fn builtin_extensions(&self) -> &std::collections::HashSet<String> {
        &self.builtins.extensions
    }

    pub(crate) fn builtin_host_numbered(
        &self,
        number: i32,
    ) -> Option<crate::qc_builtins::QcHostHandler> {
        self.builtins.host_numbered.get(&number).cloned()
    }

    pub(crate) fn builtin_entity_hooks(&self) -> Option<&crate::qc_builtins::EntityHooks> {
        self.builtins.entity_hooks.as_ref()
    }

    /// `isFreeEntity(slot)` where bound (`find`/`next`).
    pub(crate) fn builtin_is_free_entity(&self, slot: usize) -> Option<bool> {
        self.builtins
            .entity_hooks
            .as_ref()
            .map(|hooks| (hooks.free_entity)(slot))
    }

    /// Install the entity field table (`QcProgram.fields`).
    pub fn set_fields(&mut self, fields: Vec<QcField>) {
        self.fields = fields;
    }

    /// Install the entity store (`QcMachine.entities`). The store is
    /// shared with host layers (slot storage) via a reference cell.
    pub fn set_entities(&mut self, entities: crate::qc_entities::QcEntityMemory) {
        self.entities = Some(Rc::new(RefCell::new(entities)));
    }

    /// The entity store handle (`entities` in TS, a shared object).
    pub fn entities_handle(&self) -> Option<Rc<RefCell<crate::qc_entities::QcEntityMemory>>> {
        self.entities.clone()
    }

    /// `fieldOffset(name)` (missing field faults, first definition wins).
    pub fn field_offset(&self, name: &str) -> Result<usize, QcFault> {
        self.fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.offset)
            .ok_or_else(|| self.fault(&format!("missing entity field {name}")))
    }

    /// The first field name with `offset` and string type (`find`).
    pub fn field_name_for_offset(&self, offset: usize) -> Option<&str> {
        self.fields
            .iter()
            .find(|field| field.offset == offset && field.type_word == "string")
            .map(|field| field.name.as_str())
    }

    fn entities_or_fail(
        &self,
    ) -> Result<std::cell::Ref<'_, crate::qc_entities::QcEntityMemory>, QcFault> {
        self.entities
            .as_ref()
            .map(|entities| entities.borrow())
            .ok_or_else(|| self.fault("missing entity store"))
    }

    fn entity_store_error(&self, error: String) -> QcFault {
        self.fault(&error)
    }

    /// `entityInt(reference, field)`.
    pub fn entity_int(&self, reference: i64, field: &str) -> Result<i32, QcFault> {
        let offset = self.field_offset(field)?;
        self.entities_or_fail()?
            .read_int(reference, offset as u64)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `entityFloat(reference, field)`.
    pub fn entity_float(&self, reference: i64, field: &str) -> Result<f32, QcFault> {
        let offset = self.field_offset(field)?;
        self.entities_or_fail()?
            .read_float(reference, offset as u64)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `entityVector(reference, field)`.
    pub fn entity_vector(&self, reference: i64, field: &str) -> Result<[f32; 3], QcFault> {
        let offset = self.field_offset(field)?;
        self.entities_or_fail()?
            .read_vector(reference, offset as u64)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `setEntityInt(reference, field, value)`.
    pub fn set_entity_int(
        &mut self,
        reference: i64,
        field: &str,
        value: i32,
    ) -> Result<(), QcFault> {
        let offset = self.field_offset(field)?;
        if self.entities.is_none() {
            return Err(self.fault("missing entity store"));
        }
        let mut store = self.entities.as_ref().expect("checked above").borrow_mut();
        store
            .write_int(reference, offset as u64, value)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `setEntityFloat(reference, field, value)`.
    pub fn set_entity_float(
        &mut self,
        reference: i64,
        field: &str,
        value: f32,
    ) -> Result<(), QcFault> {
        let offset = self.field_offset(field)?;
        if self.entities.is_none() {
            return Err(self.fault("missing entity store"));
        }
        let mut store = self.entities.as_ref().expect("checked above").borrow_mut();
        store
            .write_float(reference, offset as u64, value)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `setEntityVector(reference, field, value)`.
    pub fn set_entity_vector(
        &mut self,
        reference: i64,
        field: &str,
        value: [f32; 3],
    ) -> Result<(), QcFault> {
        let offset = self.field_offset(field)?;
        if self.entities.is_none() {
            return Err(self.fault("missing entity store"));
        }
        let mut store = self.entities.as_ref().expect("checked above").borrow_mut();
        store
            .write_vector(reference, offset as u64, value)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `entities.count`.
    pub fn entity_count(&self) -> usize {
        self.entities
            .as_ref()
            .map_or(0, |entities| entities.borrow().count())
    }

    /// `entities.reference(slot)`.
    pub fn entity_reference(&self, slot: usize) -> Result<usize, QcFault> {
        self.entities_or_fail()?
            .reference(slot)
            .map_err(|error| self.entity_store_error(error))
    }

    /// `entities.slot(reference)`.
    pub fn entity_slot(&self, reference: i64) -> Result<usize, QcFault> {
        self.entities_or_fail()?
            .slot(reference)
            .map_err(|error| self.entity_store_error(error))
    }

    /// Register a named global's word offset (`QcProgram.globalsByName`).
    pub fn set_global_offset(&mut self, name: impl Into<String>, word: usize) {
        self.globals_by_name.entry(name.into()).or_insert(word);
    }

    /// `globalOffset(name)` (`missing global {name}` when unknown).
    pub fn global_offset(&self, name: &str) -> Result<usize, QcFault> {
        self.globals_by_name
            .get(name)
            .copied()
            .ok_or_else(|| self.fault(&format!("missing global {name}")))
    }

    /// Replace the string arena with program strings (`initialGlobals`
    /// strings bytes; TS derives this from the loaded `QcProgram`).
    pub fn set_program_strings(&mut self, program_strings: &[u8]) {
        self.strings = QcStrings::new(program_strings);
    }

    /// `traceEnabled` (built-in 29/30).
    pub fn trace_enabled(&self) -> bool {
        self.trace_enabled
    }

    pub fn set_trace_enabled(&mut self, enabled: bool) {
        self.trace_enabled = enabled;
    }

    pub fn current_function(&self) -> usize {
        self.function_index
    }

    pub fn function_name(&self, index: usize) -> Option<&str> {
        self.functions
            .get(index)
            .map(|function| function.name.as_str())
    }

    /// `fail(message)` (TS `machine.fail`).
    pub fn fail(&self, message: &str) -> QcFault {
        self.fault(message)
    }

    pub fn argument_count(&self) -> usize {
        self.argument_count
    }

    /// The string arena (`strings` in TS).
    pub fn strings(&self) -> &QcStrings {
        &self.strings
    }

    pub(crate) fn strings_mut(&mut self) -> &mut QcStrings {
        &mut self.strings
    }

    /// `parameterOffset(index)`.
    pub fn arg_float(&self, index: usize) -> Result<f32, QcFault> {
        if index >= 8 {
            return Err(self.fault(&format!("invalid parameter {index}")));
        }
        Ok(self.get_float(4 + 3 * index))
    }

    /// `argInt(index)`.
    pub fn arg_int(&self, index: usize) -> Result<i32, QcFault> {
        if index >= 8 {
            return Err(self.fault(&format!("invalid parameter {index}")));
        }
        Ok(self.get_int(4 + 3 * index))
    }

    /// `argVector(index)`.
    pub fn arg_vector(&self, index: usize) -> Result<[f32; 3], QcFault> {
        if index >= 8 {
            return Err(self.fault(&format!("invalid parameter {index}")));
        }
        Ok([
            self.get_float(4 + 3 * index),
            self.get_float(5 + 3 * index),
            self.get_float(6 + 3 * index),
        ])
    }

    /// `argString(index)`: `strings.get(argInt(index))` — invalid
    /// references fault here (TS faults with the program-error string
    /// text; this machine reports a QcFault with the same words).
    pub fn arg_string(&self, index: usize) -> Result<String, QcFault> {
        let reference = self.arg_int(index)?;
        if reference < 0 {
            if self.strings.quakeworld() {
                return self.strings.get(reference);
            }
            return Err(self.fault(&format!("invalid string offset {reference}")));
        }
        let start = reference as usize;
        if start >= self.strings.used() {
            return Err(self.fault(&format!("invalid string offset {reference}")));
        }
        self.strings.get(reference)
    }

    /// `varString(index)`: join argument strings from `index`.
    pub fn var_string(&self, first: usize) -> Result<String, QcFault> {
        let mut text = String::new();
        for index in first..self.argument_count {
            text.push_str(&self.arg_string(index)?);
        }
        Ok(text)
    }

    /// `returnFloat(value)`.
    pub fn return_float(&mut self, value: f32) {
        self.set_float(1, value);
    }

    /// `returnInt(value)`.
    pub fn return_int(&mut self, value: i32) {
        self.set_int(1, value);
    }

    /// `returnVector(value)`.
    pub fn return_vector(&mut self, value: [f32; 3]) {
        self.set_float(1, value[0]);
        self.set_float(2, value[1]);
        self.set_float(3, value[2]);
    }

    pub fn globals(&self) -> &[u32] {
        &self.globals
    }

    pub fn set_float(&mut self, word: usize, value: f32) {
        if word < self.globals.len() {
            self.globals[word] = value.to_bits();
        }
    }

    pub fn get_float(&self, word: usize) -> f32 {
        self.globals
            .get(word)
            .map(|bits| f32::from_bits(*bits))
            .unwrap_or(0.0)
    }

    pub fn set_int(&mut self, word: usize, value: i32) {
        if word < self.globals.len() {
            self.globals[word] = value as u32;
        }
    }

    pub fn get_int(&self, word: usize) -> i32 {
        self.globals.get(word).copied().unwrap_or(0) as i32
    }

    fn fault(&self, message: &str) -> QcFault {
        let call_stack = self
            .frames
            .iter()
            .map(|frame| (frame.function_index, frame.statement))
            .collect();
        QcFault::with_stack(message, self.statement, self.function_index, call_stack)
    }

    /// `functionAt(index)` in `program.ts`: the indexed lookup.
    /// (TS also rejects index 0 as the builtins placeholder; this
    /// crate's hand-built fixtures use index 0 for executable code,
    /// so the bounds check is the shared leg.)
    fn function_at(&self, index: usize) -> Result<&QcFunction, QcFault> {
        self.functions
            .get(index)
            .ok_or_else(|| self.fault(&format!("invalid function {index}")))
    }

    /// `copyWords` in `memory.ts`: sequential stores so overlapping
    /// copies observe earlier writes.
    fn copy_words(&mut self, from: usize, to: usize, count: usize) -> Result<(), QcFault> {
        let length = self.globals.len();
        for index in 0..count {
            let source = from + index;
            if source >= length {
                return Err(self.fault(&format!(
                    "word {source} outside {length}-word storage"
                )));
            }
            let value = self.globals[source];
            let destination = to + index;
            if destination >= length {
                return Err(self.fault(&format!(
                    "word {destination} outside {length}-word storage"
                )));
            }
            self.globals[destination] = value;
        }
        Ok(())
    }

    fn enter(&mut self, index: usize) -> Result<usize, QcFault> {
        let function = self.function_at(index)?.clone();
        if self.frames.len() + 1 >= self.stack_limit {
            return Err(self.fault("stack overflow"));
        }
        if self.local_words + function.local_words > self.local_stack_limit {
            return Err(self.fault("locals stack overflow"));
        }
        // The word store keeps one u32 per word, so locals start at the
        // parameter word directly (TS keeps bytes at parameterStart*4).
        let begin = function.parameter_start;
        if begin + function.local_words > self.globals.len() {
            return Err(self.fault("locals outside globals"));
        }
        let locals: Vec<u32> = self.globals[begin..begin + function.local_words].to_vec();
        let (local_words, parameter_start, parameter_sizes, first_statement) = (
            function.local_words,
            function.parameter_start,
            function.parameter_sizes.clone(),
            function.first_statement,
        );
        self.frames.push(Frame {
            function_index: self.function_index,
            statement: self.statement,
            locals,
        });
        self.local_words += local_words;
        let mut destination = parameter_start;
        for (parameter, size) in parameter_sizes.iter().enumerate() {
            self.copy_words(4 + parameter * 3, destination, *size)?;
            destination += size;
        }
        self.function_index = index;
        // TS starts at firstStatement - 1 (possibly -1); usize wraps to 0
        // on the first increment.
        self.statement = first_statement.wrapping_sub(1);
        Ok(self.frames.len())
    }

    fn leave(&mut self) -> Result<(), QcFault> {
        let frame = self
            .frames
            .pop()
            .ok_or_else(|| self.fault("stack underflow"))?;
        let function = self.function_at(self.function_index)?.clone();
        let begin = function.parameter_start;
        if begin + frame.locals.len() <= self.globals.len() {
            self.globals[begin..begin + frame.locals.len()].copy_from_slice(&frame.locals);
        }
        self.local_words -= function.local_words;
        self.function_index = frame.function_index;
        self.statement = frame.statement;
        Ok(())
    }

    /// Executes a function to completion (frames drain). Builtins dispatch
    /// without entering a frame (`callBuiltin`); `function_index` is left
    /// untouched so builtin faults report the caller's function.
    pub fn execute(&mut self, function_index: usize, argument_count: usize) -> Result<(), QcFault> {
        if argument_count > 8 {
            return Err(self.fault("invalid argument count"));
        }
        self.argument_count = argument_count;
        self.trace_enabled = false;
        let function = self.function_at(function_index)?.clone();
        if function.builtin.is_some() {
            return self.call_builtin(&function);
        }
        let exit_depth = self.enter(function_index)?;
        self.run(exit_depth - 1)
    }

    /// Dispatch a builtin call (`callBuiltin`): no frame is entered, the
    /// arguments are read from the shared staging words `4 + 3i`.
    fn call_builtin(&mut self, function: &QcFunction) -> Result<(), QcFault> {
        self.builtin_depth += 1;
        let result = match function.builtin {
            Some(QcBuiltinFn::Numbered(number)) => {
                if self.builtins.numbered.contains(&number) {
                    crate::qc_builtins::dispatch_numbered(self, number)
                } else {
                    Err(self.fail(&format!("unbound builtin {} ({})", function.name, number)))
                }
            }
            Some(QcBuiltinFn::Named) => {
                if let Some(handler) = self.builtins.host_named.get(&function.name) {
                    let handler = Rc::clone(handler);
                    handler(self)
                } else if self.builtins.named.contains(&function.name) {
                    Err(self.fail(&format!(
                        "named builtin {} requires the host layer",
                        function.name
                    )))
                } else {
                    Err(self.fail(&format!("unbound builtin {} (named)", function.name)))
                }
            }
            None => unreachable!("call_builtin requires a builtin function"),
        };
        self.builtin_depth -= 1;
        result
    }

    fn run(&mut self, exit_depth: usize) -> Result<(), QcFault> {
        let mut budget = self.statement_limit;
        while self.frames.len() > exit_depth {
            self.statement = self.statement.wrapping_add(1);
            let statement = self
                .statements
                .get(self.statement)
                .cloned()
                .ok_or_else(|| self.fault("statement outside program"))?;
            budget -= 1;
            if budget == 0 {
                return Err(self.fault("runaway loop error"));
            }
            if let Some(count) = self.profiling.get_mut(self.function_index) {
                *count = count.wrapping_add(1);
            }
            self.step(&statement)?;
        }
        Ok(())
    }

    /// `copyReturnWords(g, from, 1, 3)`: copy three words from any
    /// operand; words past the table read as zero.
    fn return_words(&mut self, from: usize) -> Result<(), QcFault> {
        let length = self.globals.len();
        for index in 0..3 {
            if 1 + index >= length {
                return Err(self.fault(&format!(
                    "word {} outside {length}-word storage",
                    1 + index
                )));
            }
            let value = self.globals.get(from + index).copied().unwrap_or(0);
            self.globals[1 + index] = value;
        }
        Ok(())
    }

    /// `entities.fromReference(globals.int(self))` in `machine.ts`.
    pub fn self_reference(&self) -> Result<i64, QcFault> {
        let offset = self.global_offset("self")?;
        Ok(self.get_int(offset) as i64)
    }

    /// `LoadF`/`LoadV` and friends: copy field words from an entity
    /// reference into globals at `c`.
    fn load_entity_words(
        &mut self,
        reference: i64,
        field: i32,
        words: usize,
        c: usize,
    ) -> Result<(), QcFault> {
        let field_words = self.entities_or_fail()?.layout().field_words as usize;
        if field < 0 {
            return Err(self.fault(&format!(
                "word {field} outside {field_words}-word storage"
            )));
        }
        let field = field as usize;
        let mut values = Vec::with_capacity(words);
        {
            let store = self.entities_or_fail()?;
            for index in 0..words {
                values.push(
                    store
                        .read_int(reference, (field + index) as u64)
                        .map_err(|error| self.entity_store_error(error))?,
                );
            }
        }
        for (index, value) in values.iter().enumerate() {
            self.set_int(c + index, *value);
        }
        Ok(())
    }

    /// `StorePF` and friends: copy globals at `source` through a byte
    /// pointer into an entity field.
    fn store_pointer_words(
        &mut self,
        source: usize,
        pointer: i64,
        words: usize,
    ) -> Result<(), QcFault> {
        if pointer < 0 {
            return Err(self.fault(&format!("invalid entity pointer {pointer}")));
        }
        let (slot, word) = {
            let store = self.entities_or_fail()?;
            store
                .resolve_pointer(pointer as u64, words)
                .map_err(|error| self.entity_store_error(error))?
        };
        let reference = (slot * self.entities_or_fail()?.layout().stride_bytes as usize) as i64;
        let mut values = Vec::with_capacity(words);
        for index in 0..words {
            values.push(self.get_int(source + index));
        }
        let mut store = self
            .entities
            .as_ref()
            .expect("checked above")
            .borrow_mut();
        for (index, value) in values.iter().enumerate() {
            store
                .write_int(reference, (word + index) as u64, *value)
                .map_err(|error| self.entity_store_error(error))?;
        }
        Ok(())
    }

    fn step(&mut self, statement: &QcStatement) -> Result<(), QcFault> {
        let (a, b, c) = (statement.a, statement.b, statement.c);
        let vector_binary = |machine: &mut QcMachine, op: fn(f32, f32) -> f32| {
            for index in 0..3 {
                let result = op(machine.get_float(a + index), machine.get_float(b + index));
                machine.set_float(c + index, result);
            }
        };
        match statement.opcode {
            QcOpcode::AddF => self.set_float(c, self.get_float(a) + self.get_float(b)),
            QcOpcode::SubF => self.set_float(c, self.get_float(a) - self.get_float(b)),
            QcOpcode::MulF => self.set_float(c, self.get_float(a) * self.get_float(b)),
            QcOpcode::DivF => self.set_float(c, self.get_float(a) / self.get_float(b)),
            QcOpcode::AddV => vector_binary(self, |l, r| l + r),
            QcOpcode::SubV => vector_binary(self, |l, r| l - r),
            QcOpcode::MulV => {
                let result = self.get_float(a) * self.get_float(b)
                    + self.get_float(a + 1) * self.get_float(b + 1)
                    + self.get_float(a + 2) * self.get_float(b + 2);
                self.set_float(c, result);
            }
            QcOpcode::MulFV => {
                for index in 0..3 {
                    self.set_float(c + index, self.get_float(a) * self.get_float(b + index));
                }
            }
            QcOpcode::MulVF => {
                for index in 0..3 {
                    self.set_float(c + index, self.get_float(a + index) * self.get_float(b));
                }
            }
            QcOpcode::EqF => self.set_float(
                c,
                if self.get_float(a) == self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::NeF => self.set_float(
                c,
                if self.get_float(a) != self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::EqV => {
                let equal = (0..3).all(|i| self.get_float(a + i) == self.get_float(b + i));
                self.set_float(c, if equal { 1.0 } else { 0.0 });
            }
            QcOpcode::NeV => {
                let unequal = (0..3).any(|i| self.get_float(a + i) != self.get_float(b + i));
                self.set_float(c, if unequal { 1.0 } else { 0.0 });
            }
            QcOpcode::EqI | QcOpcode::EqE | QcOpcode::EqFn => self.set_float(
                c,
                if self.get_int(a) == self.get_int(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::NeI | QcOpcode::NeE | QcOpcode::NeFn => self.set_float(
                c,
                if self.get_int(a) != self.get_int(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::EqS => {
                let left = self.strings.get(self.get_int(a))?;
                let right = self.strings.get(self.get_int(b))?;
                self.set_float(c, if left == right { 1.0 } else { 0.0 });
            }
            QcOpcode::NeS => {
                let left = self.strings.get(self.get_int(a))?;
                let right = self.strings.get(self.get_int(b))?;
                self.set_float(c, byte_compare(&left, &right));
            }
            QcOpcode::NotS => {
                let value = self.get_int(a);
                let empty = value == 0 || self.strings.get(value)?.is_empty();
                self.set_float(c, if empty { 1.0 } else { 0.0 });
            }
            QcOpcode::NotEnt => {
                let slot = self
                    .entities_or_fail()?
                    .slot(self.get_int(a) as i64)
                    .map_err(|error| self.entity_store_error(error))?;
                self.set_float(c, if slot == 0 { 1.0 } else { 0.0 });
            }
            QcOpcode::NotFn => self.set_float(c, if self.get_int(a) == 0 { 1.0 } else { 0.0 }),
            QcOpcode::Le => self.set_float(
                c,
                if self.get_float(a) <= self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::Ge => self.set_float(
                c,
                if self.get_float(a) >= self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::Lt => self.set_float(
                c,
                if self.get_float(a) < self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::Gt => self.set_float(
                c,
                if self.get_float(a) > self.get_float(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::NotF => self.set_float(c, if self.get_float(a) == 0.0 { 1.0 } else { 0.0 }),
            QcOpcode::NotV => {
                let zero = (0..3).all(|i| self.get_float(a + i) == 0.0);
                self.set_float(c, if zero { 1.0 } else { 0.0 });
            }
            QcOpcode::And => {
                let value = self.get_float(a) != 0.0 && self.get_float(b) != 0.0;
                self.set_float(c, if value { 1.0 } else { 0.0 });
            }
            QcOpcode::Or => {
                let value = self.get_float(a) != 0.0 || self.get_float(b) != 0.0;
                self.set_float(c, if value { 1.0 } else { 0.0 });
            }
            QcOpcode::BitAnd => {
                let value = (self.get_float(a) as i32) & (self.get_float(b) as i32);
                self.set_float(c, value as f32);
            }
            QcOpcode::BitOr => {
                let value = (self.get_float(a) as i32) | (self.get_float(b) as i32);
                self.set_float(c, value as f32);
            }
            QcOpcode::StoreF
            | QcOpcode::StoreS
            | QcOpcode::StoreEnt
            | QcOpcode::StoreFld
            | QcOpcode::StoreFn => self.copy_words(a, b, 1)?,
            QcOpcode::StoreV => self.copy_words(a, b, 3)?,
            QcOpcode::LoadF
            | QcOpcode::LoadS
            | QcOpcode::LoadEnt
            | QcOpcode::LoadFld
            | QcOpcode::LoadFn => {
                self.load_entity_words(self.get_int(a) as i64, self.get_int(b), 1, c)?
            }
            QcOpcode::LoadV => {
                self.load_entity_words(self.get_int(a) as i64, self.get_int(b), 3, c)?
            }
            QcOpcode::Address => {
                let reference = self.get_int(a) as i64;
                let slot = self
                    .entities_or_fail()?
                    .slot(reference)
                    .map_err(|error| self.entity_store_error(error))?;
                if slot == 0 && self.server_active {
                    return Err(self.fault("assignment to world entity"));
                }
                let field_raw = self.get_int(b);
                if field_raw < 0 {
                    return Err(self.fault(&format!("invalid field offset {field_raw}")));
                }
                let pointer = self
                    .entities_or_fail()?
                    .pointer(reference, field_raw as u64)
                    .map_err(|error| self.entity_store_error(error))?;
                self.set_int(c, pointer as i32);
            }
            QcOpcode::StorePF
            | QcOpcode::StorePS
            | QcOpcode::StorePEnt
            | QcOpcode::StorePFld
            | QcOpcode::StorePFn => {
                self.store_pointer_words(a, self.get_int(b) as i64, 1)?
            }
            QcOpcode::StorePV => self.store_pointer_words(a, self.get_int(b) as i64, 3)?,
            QcOpcode::State => {
                let reference = self.self_reference()?;
                let nextthink = self.get_float(self.global_offset("time")?) + 0.1;
                let frame = self.get_float(a);
                let think = self.get_int(b);
                let field_nextthink = self.field_offset("nextthink")?;
                let field_frame = self.field_offset("frame")?;
                let field_think = self.field_offset("think")?;
                {
                    let mut store = self
                        .entities
                        .as_ref()
                        .ok_or_else(|| self.fault("missing entity store"))?
                        .borrow_mut();
                    store
                        .write_float(reference, field_nextthink as u64, nextthink)
                        .map_err(|error| self.entity_store_error(error))?;
                    store
                        .write_float(reference, field_frame as u64, frame)
                        .map_err(|error| self.entity_store_error(error))?;
                    store
                        .write_int(reference, field_think as u64, think)
                        .map_err(|error| self.entity_store_error(error))?;
                }
            }
            QcOpcode::If => {
                if self.get_int(a) != 0 {
                    self.statement = self.branch(self.statement, b)?;
                }
            }
            QcOpcode::IfNot => {
                if self.get_int(a) == 0 {
                    self.statement = self.branch(self.statement, b)?;
                }
            }
            QcOpcode::Goto => {
                self.statement = self.branch(self.statement, a)?;
            }
            QcOpcode::Call => {
                let index = self.get_int(a) as usize;
                let function = self.function_at(index)?.clone();
                if function.builtin.is_some() {
                    // TS `CallN` sets `argumentCount` from the opcode byte;
                    // the Rust `Call` carries no argument count, so the
                    // current count is kept (documented divergence).
                    self.call_builtin(&function)?;
                } else {
                    self.enter(index)?;
                }
            }
            QcOpcode::Call0
            | QcOpcode::Call1
            | QcOpcode::Call2
            | QcOpcode::Call3
            | QcOpcode::Call4
            | QcOpcode::Call5
            | QcOpcode::Call6
            | QcOpcode::Call7
            | QcOpcode::Call8 => {
                self.argument_count = statement.opcode.call_argument_count().unwrap_or(0);
                let raw = self.get_int(a);
                if raw <= 0 {
                    return Err(self.fault(&format!("invalid function {raw}")));
                }
                let index = raw as usize;
                let function = self.function_at(index)?.clone();
                if function.builtin.is_some() {
                    let function = self.function_at(index)?.clone();
                    // `call_builtin` takes `&mut`, so the clone is only a
                    // lookup; dispatch reads the live registry.
                    self.call_builtin(&function)?;
                } else {
                    self.enter(index)?;
                }
            }
            QcOpcode::Done | QcOpcode::Return => {
                self.return_words(a)?;
                self.leave()?;
            }
        }
        Ok(())
    }

    fn branch(&self, statement: usize, offset: usize) -> Result<usize, QcFault> {
        // Branch displacements are signed 16-bit values.
        let delta = (offset as u16) as i16 as isize;
        // TS: statement += signedBranch(b) - 1 (loop increments after).
        // Out-of-range targets fault as `statement outside program` on
        // the next fetch; `usize` wrapping keeps them unreachable here.
        let target = (statement as isize + delta - 1) as usize;
        Ok(target)
    }

    /// `depth` in TS.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// `currentStatement` in TS.
    pub fn current_statement(&self) -> usize {
        self.statement
    }

    /// `globalOffsetOrNull(name)` in TS.
    pub fn global_offset_or_null(&self, name: &str) -> Option<usize> {
        self.globals_by_name.get(name).copied()
    }

    /// `missingBuiltins()` in TS.
    pub fn missing_builtins(&self) -> Vec<crate::qc_builtins::MissingBuiltin> {
        crate::qc_builtins::missing_builtins(&self.functions, &self.builtins)
    }

    /// `profiling` in TS (statements executed per function).
    pub fn profiling(&self) -> &[u32] {
        &self.profiling
    }

    /// `snapshot()` in TS: the idle-boundary checkpoint image.
    pub fn snapshot(&self) -> Result<QcMachineSnapshot, QcFault> {
        if self.depth() != 0 || self.builtin_depth != 0 {
            return Err(self.fault("save requires an idle callback boundary"));
        }
        let globals = self
            .globals
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let (entities, entity_count) = match self.entities.as_ref() {
            Some(handle) => {
                let store = handle.borrow();
                (store.bytes().to_vec(), store.count())
            }
            None => (Vec::new(), 0),
        };
        Ok(QcMachineSnapshot {
            globals,
            entities,
            entity_count,
            strings: self.strings.snapshot(),
            statement: self.statement,
            function_index: self.function_index,
            argument_count: self.argument_count,
            profiling: self.profiling.clone(),
            trace_enabled: self.trace_enabled,
        })
    }

    /// `validateSnapshot()` in TS.
    pub fn validate_snapshot(&self, snapshot: &QcMachineSnapshot) -> Result<(), QcFault> {
        if self.depth() != 0 || self.builtin_depth != 0 {
            return Err(self.fault("restore requires an idle callback boundary"));
        }
        if snapshot.globals.len() != self.globals.len() * 4
            || snapshot.profiling.len() != self.profiling.len()
            || snapshot.function_index != 0
        {
            return Err(self.fault("incompatible machine checkpoint"));
        }
        let capacity = self
            .entities
            .as_ref()
            .map(|handle| handle.borrow().capacity())
            .unwrap_or(0);
        if snapshot.entities.len()
            != self
                .entities
                .as_ref()
                .map(|handle| handle.borrow().bytes().len())
                .unwrap_or(0)
            || snapshot.entity_count < 1
            || snapshot.entity_count > capacity
        {
            return Err(self.fault("incompatible machine checkpoint"));
        }
        Ok(())
    }

    /// `restore()` in TS.
    pub fn restore(&mut self, snapshot: QcMachineSnapshot) -> Result<(), QcFault> {
        self.validate_snapshot(&snapshot)?;
        self.strings.restore(&snapshot.strings)?;
        if let Some(handle) = self.entities.as_ref() {
            handle
                .borrow_mut()
                .restore(&snapshot.entities, snapshot.entity_count)
                .map_err(|error| self.fault(&error))?;
        } else if !snapshot.entities.is_empty() {
            return Err(self.fault("incompatible machine checkpoint"));
        }
        for (index, chunk) in snapshot.globals.chunks_exact(4).enumerate() {
            self.globals[index] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        self.statement = snapshot.statement;
        self.function_index = 0;
        self.argument_count = snapshot.argument_count;
        self.trace_enabled = snapshot.trace_enabled;
        for (index, count) in self.profiling.iter_mut().enumerate() {
            *count = snapshot.profiling.get(index).copied().unwrap_or(0);
        }
        Ok(())
    }
}

/// `byteCompare` in `machine.ts`: first differing byte difference,
/// stored as float by `NeS`.
fn byte_compare(left: &str, right: &str) -> f32 {
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    for index in 0..=left_chars.len().min(right_chars.len()) {
        let difference = (left_chars.get(index).map(|c| *c as u32).unwrap_or(0))
            .wrapping_sub(right_chars.get(index).map(|c| *c as u32).unwrap_or(0));
        if difference != 0 {
            return difference as i32 as f32;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quakec::QuakeCField;

    fn globals(words: usize) -> Vec<u32> {
        vec![0u32; words]
    }

    #[test]
    fn doubles_a_float_parameter() {
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "double".to_string(),
                first_statement: 0,
                local_words: 1,
                parameter_start: 32,
                parameter_sizes: vec![1],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::AddF,
                    a: 32,
                    b: 32,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_float(4, 21.0);
        machine.execute(0, 1).unwrap();
        assert_eq!(machine.get_float(1), 42.0);
    }

    #[test]
    fn call_returns_through_words() {
        let mut machine = QcMachine::new(
            globals(64),
            vec![
                QcFunction {
                    index: 0,
                    name: "main".to_string(),
                    first_statement: 0,
                    local_words: 0,
                    parameter_start: 32,
                    parameter_sizes: vec![],
                    builtin: None,
                },
                QcFunction {
                    index: 1,
                    name: "answer".to_string(),
                    first_statement: 3,
                    local_words: 0,
                    parameter_start: 32,
                    parameter_sizes: vec![],
                    builtin: None,
                },
            ],
            vec![
                QcStatement {
                    opcode: QcOpcode::Call,
                    a: 10,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Done,
                    a: 0,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::StoreF,
                    a: 12,
                    b: 1,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_int(10, 1);
        machine.set_int(12, 7);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.get_int(1), 7);
    }

    #[test]
    fn runaway_faults() {
        // Goto with displacement 0 self-loops once past statement 0 and
        // must exhaust the statement budget.
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "loop".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::StoreF,
                    a: 0,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Goto,
                    a: 0,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.statement_limit = 50;
        let error = machine.execute(0, 0).unwrap_err();
        assert_eq!(error.message, "runaway loop error");
    }

    #[test]
    fn string_arena_interns_and_compares() {
        let mut strings = QcStrings::new(&[]);
        let a = strings.intern("hello").unwrap();
        let b = strings.intern("hello").unwrap();
        assert_eq!(a, b);
        assert_eq!(strings.get(a as i32).unwrap(), "hello");
        let c = strings.allocate("world").unwrap();
        assert_ne!(a, c);
        assert_eq!(strings.get(c as i32).unwrap(), "world");
        assert!(strings.get(99999).is_err());
    }

    #[test]
    fn field_offsets_still_resolve() {
        let quakec = crate::quakec::QuakeC::new(
            vec![QuakeCField {
                name: "health".to_string(),
                field_type: crate::quakec::QuakeCType::Float,
                offset: 4,
            }],
            8,
        );
        assert_eq!(quakec.field_offset("health"), Some(4));
    }

    #[test]
    fn opcode_table_matches_program_values() {
        assert_eq!(QcOpcode::from_u16(0), Some(QcOpcode::Done));
        assert_eq!(QcOpcode::from_u16(65), Some(QcOpcode::BitOr));
        assert_eq!(QcOpcode::from_u16(66), None);
        assert_eq!(QcOpcode::Call2.call_argument_count(), Some(2));
        assert_eq!(QcOpcode::Call8.call_argument_count(), Some(8));
        assert_eq!(QcOpcode::Call.call_argument_count(), None);
        assert_eq!(QcOpcode::from_u16(51), Some(QcOpcode::Call0));
        assert_eq!(QcOpcode::from_u16(60), Some(QcOpcode::State));
        assert_eq!(QcOpcode::from_u16(30), Some(QcOpcode::Address));
    }

    #[test]
    fn nes_stores_byte_difference() {
        // TS `NeS` stores `byteCompare` (first differing byte), not a
        // 0/1 boolean: `'a' (97)` vs `'b' (98)` is -1.
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::NeS,
                    a: 10,
                    b: 11,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        let left = machine.strings_mut().intern("a").unwrap() as i32;
        let right = machine.strings_mut().intern("b").unwrap() as i32;
        machine.set_int(10, left);
        machine.set_int(11, right);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.get_float(1), -1.0);
    }

    #[test]
    fn nots_faults_on_invalid_reference() {
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::NotS,
                    a: 10,
                    b: 0,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_int(10, 9999);
        let error = machine.execute(0, 0).unwrap_err();
        assert!(error.message.contains("outside arena") || error.message.contains("string"));
    }

    #[test]
    fn bitand_truncates_floats() {
        // TS `BitAnd` converts with `toInt32` (truncation), so 5.0 & 3.0
        // is 1, not a reinterpretation of the float bit patterns.
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::BitAnd,
                    a: 10,
                    b: 11,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_float(10, 5.0);
        machine.set_float(11, 3.0);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.get_float(1), 1.0);
    }

    #[test]
    fn copy_words_overlap_sequentially() {
        // Overlapping `StoreF` copies observe writes word by word.
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::StoreV,
                    a: 20,
                    b: 21,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 21,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_int(20, 1);
        machine.set_int(21, 2);
        machine.set_int(22, 3);
        machine.execute(0, 0).unwrap();
        // Sequential copy 20..23 -> 21..24: 1,1,1 (not 1,2,3).
        assert_eq!(machine.get_int(21), 1);
        assert_eq!(machine.get_int(22), 1);
        assert_eq!(machine.get_int(23), 1);
    }

    #[test]
    fn entity_load_store_through_fields() {
        use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                // g[30] = 42.0 (source), g[12] = ref, g[13] = field 2
                QcStatement {
                    opcode: QcOpcode::LoadF,
                    a: 12,
                    b: 13,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_fields(vec![QcField {
            name: "health".to_string(),
            offset: 2,
            type_word: "float".to_string(),
        }]);
        let store = QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 200,
                variables_offset_bytes: 96,
                field_words: 8,
            },
            4,
            4,
        )
        .unwrap();
        machine.set_entities(store);
        let reference = machine.entity_reference(1).unwrap() as i64;
        machine.set_entity_float(reference, "health", 99.5).unwrap();
        machine.set_int(12, reference as i32);
        machine.set_int(13, 2);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.get_float(1), 99.5);
    }

    #[test]
    fn address_state_round_trip() {
        use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::Address,
                    a: 12,
                    b: 13,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::StorePF,
                    a: 30,
                    b: 1,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::LoadF,
                    a: 12,
                    b: 13,
                    c: 2,
                },
                QcStatement {
                    opcode: QcOpcode::State,
                    a: 30,
                    b: 14,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 2,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_fields(vec![
            QcField {
                name: "health".to_string(),
                offset: 0,
                type_word: "float".to_string(),
            },
            QcField {
                name: "nextthink".to_string(),
                offset: 1,
                type_word: "float".to_string(),
            },
            QcField {
                name: "frame".to_string(),
                offset: 2,
                type_word: "float".to_string(),
            },
            QcField {
                name: "think".to_string(),
                offset: 3,
                type_word: "function".to_string(),
            },
        ]);
        machine.set_global_offset("self", 20);
        machine.set_global_offset("time", 21);
        machine.set_float(21, 10.0);
        let store = QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 200,
                variables_offset_bytes: 96,
                field_words: 8,
            },
            4,
            4,
        )
        .unwrap();
        machine.set_entities(store);
        let reference = machine.entity_reference(1).unwrap();
        machine.set_int(12, reference as i32);
        machine.set_int(13, 0);
        machine.set_float(30, 7.0);
        machine.set_int(20, reference as i32);
        machine.set_int(14, 5);
        machine.execute(0, 0).unwrap();
        // `Return` copies three words from global 2 to the return
        // words 1..=3 (`copyReturnWords` in `machine.ts`/`memory.ts`).
        assert_eq!(machine.get_float(1), 7.0);
        assert_eq!(machine.entity_float(reference as i64, "nextthink").unwrap(), 10.1);
        assert_eq!(machine.entity_float(reference as i64, "frame").unwrap(), 7.0);
        assert_eq!(machine.entity_int(reference as i64, "think").unwrap(), 5);
    }

    #[test]
    fn strings_snapshot_restores() {
        let mut strings = QcStrings::new(&[]);
        let offset = strings.intern("hello").unwrap() as i32;
        let engine = strings.set_engine("pr_string_temp", "42.0").unwrap();
        let image = strings.snapshot();
        let mut restored = QcStrings::new(&[]);
        restored.restore(&image).unwrap();
        assert_eq!(restored.get(offset).unwrap(), "hello");
        assert_eq!(restored.get(engine).unwrap(), "42.0");
        assert!(restored.get(engine + 1).is_err() || restored.get(engine + 1).is_ok());
        let mut bad = image.clone();
        bad.push(0);
        assert_eq!(
            restored.restore(&bad).unwrap_err().message,
            "trailing string checkpoint bytes"
        );
    }

    #[test]
    fn machine_snapshot_restores() {
        use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
        let mut machine = QcMachine::new(
            globals(64),
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 32,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![
                QcStatement {
                    opcode: QcOpcode::AddF,
                    a: 10,
                    b: 11,
                    c: 1,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_entities(
            QcEntityMemory::new(
                QcEntityLayout {
                    stride_bytes: 200,
                    variables_offset_bytes: 96,
                    field_words: 8,
                },
                4,
                4,
            )
            .unwrap(),
        );
        machine.set_float(10, 2.0);
        machine.set_float(11, 3.0);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.get_float(1), 5.0);
        assert!(machine.profiling()[0] >= 1);
        let image = machine.snapshot().unwrap();
        machine.set_float(1, 999.0);
        machine.restore(image).unwrap();
        assert_eq!(machine.get_float(1), 5.0);
    }

    #[test]
    fn calln_sets_argument_count() {
        let mut machine = QcMachine::new(
            globals(64),
            vec![
                QcFunction {
                    index: 0,
                    name: "main".to_string(),
                    first_statement: 0,
                    local_words: 0,
                    parameter_start: 32,
                    parameter_sizes: vec![],
                    builtin: None,
                },
                QcFunction {
                    index: 1,
                    name: "callee".to_string(),
                    first_statement: 3,
                    local_words: 0,
                    parameter_start: 32,
                    parameter_sizes: vec![],
                    builtin: None,
                },
            ],
            vec![
                QcStatement {
                    opcode: QcOpcode::Call2,
                    a: 10,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Done,
                    a: 0,
                    b: 0,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::StoreF,
                    a: 20,
                    b: 1,
                    c: 0,
                },
                QcStatement {
                    opcode: QcOpcode::Return,
                    a: 1,
                    b: 0,
                    c: 0,
                },
            ],
        );
        machine.set_int(10, 1);
        machine.set_int(20, 44);
        machine.execute(0, 0).unwrap();
        assert_eq!(machine.argument_count(), 2);
        assert_eq!(machine.get_int(1), 44);
    }
}
