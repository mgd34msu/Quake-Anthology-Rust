// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC machine (subset).
//! Port of `src/compat/qc/machine.ts` (`QcMachine`).
//!
//! Programs are statements over a word store: floats are binary32
//! bit patterns, ints are the same bits reinterpreted. Functions copy
//! parameters from staging words `4 + index*3` into their locals and
//! return through words 1..4. Entity and inline boundary paths are not
//! ported and fault; builtin execution (pure builtins) is implemented.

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

    /// `setEngine(name, text, capacity = 128)`: a named engine buffer.
    /// A longer value moves to a larger buffer; old bytes stay valid for
    /// aliases taken earlier.
    pub fn set_engine(&mut self, name: &'static str, text: &str) -> Result<i32, QcFault> {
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
            let offset = self.reserve(128)?;
            self.engines.push(EngineEntry {
                name,
                offset,
                capacity: 128,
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
    EqS,
    NeS,
    NotS,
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
    StoreF,
    StoreV,
    If,
    IfNot,
    Goto,
    Call,
    Done,
    Return,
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
}

impl QcFault {
    fn new(message: &str, statement: usize, function_index: usize) -> Self {
        Self {
            message: message.to_string(),
            statement,
            function_index,
        }
    }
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
    builtins: crate::qc_builtins::QcBuiltinRegistry,
    globals_by_name: std::collections::HashMap<String, usize>,
    trace_enabled: bool,
    fields: Vec<QcField>,
    entities: Option<Rc<RefCell<crate::qc_entities::QcEntityMemory>>>,
}

impl QcMachine {
    pub fn new(
        globals: Vec<u32>,
        functions: Vec<QcFunction>,
        statements: Vec<QcStatement>,
    ) -> Self {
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
            builtins: crate::qc_builtins::QcBuiltinRegistry::default(),
            globals_by_name: std::collections::HashMap::new(),
            trace_enabled: false,
            fields: Vec::new(),
            entities: None,
        }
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
        QcFault::new(message, self.statement, self.function_index)
    }

    fn copy_words(&mut self, from: usize, to: usize, count: usize) -> Result<(), QcFault> {
        if from + count > self.globals.len() || to + count > self.globals.len() {
            return Err(self.fault("word copy out of bounds"));
        }
        let snapshot: Vec<u32> = self.globals[from..from + count].to_vec();
        self.globals[to..to + count].copy_from_slice(&snapshot);
        Ok(())
    }

    fn enter(&mut self, index: usize) -> Result<usize, QcFault> {
        let function = self
            .functions
            .get(index)
            .ok_or_else(|| self.fault("invalid function index"))?;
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
        let function = self
            .functions
            .get(self.function_index)
            .ok_or_else(|| self.fault("invalid function index"))?;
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
        let function = self
            .functions
            .get(function_index)
            .cloned()
            .ok_or_else(|| self.fault("invalid function index"))?;
        if function.builtin.is_some() {
            return self.call_builtin(&function);
        }
        let exit_depth = self.enter(function_index)?;
        self.run(exit_depth - 1)
    }

    /// Dispatch a builtin call (`callBuiltin`): no frame is entered, the
    /// arguments are read from the shared staging words `4 + 3i`.
    fn call_builtin(&mut self, function: &QcFunction) -> Result<(), QcFault> {
        match function.builtin {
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
        }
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
            self.step(&statement)?;
        }
        Ok(())
    }

    /// `copyReturnWords(g, from, 1, 3)`: copy three words from any
    /// operand; words past the table read as zero.
    fn return_words(&mut self, from: usize) -> Result<(), QcFault> {
        for index in 0..3 {
            if 1 + index >= self.globals.len() {
                return Err(self.fault("word copy out of bounds"));
            }
            let value = self.globals.get(from + index).copied().unwrap_or(0);
            self.globals[1 + index] = value;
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
            QcOpcode::EqI => self.set_float(
                c,
                if self.get_int(a) == self.get_int(b) {
                    1.0
                } else {
                    0.0
                },
            ),
            QcOpcode::NeI => self.set_float(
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
                self.set_float(c, if left != right { 1.0 } else { 0.0 });
            }
            QcOpcode::NotS => {
                let value = self.get_int(a);
                let empty = value == 0
                    || self
                        .strings
                        .get(value)
                        .map(|s| s.is_empty())
                        .unwrap_or(false);
                self.set_float(c, if empty { 1.0 } else { 0.0 });
            }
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
                let value = self.get_int(a) & self.get_int(b);
                self.set_float(c, value as f32);
            }
            QcOpcode::BitOr => {
                let value = self.get_int(a) | self.get_int(b);
                self.set_float(c, value as f32);
            }
            QcOpcode::StoreF => self.copy_words(a, b, 1)?,
            QcOpcode::StoreV => self.copy_words(a, b, 3)?,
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
                let function = self
                    .functions
                    .get(index)
                    .cloned()
                    .ok_or_else(|| self.fault("invalid function index"))?;
                if function.builtin.is_some() {
                    // TS `CallN` sets `argumentCount` from the opcode byte;
                    // the Rust `Call` carries no argument count, so the
                    // current count is kept (documented divergence).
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
        let target = statement as isize + delta - 1;
        if target < 0 {
            return Err(self.fault("branch out of bounds"));
        }
        Ok(target as usize)
    }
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
}
