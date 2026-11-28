// SPDX-License-Identifier: GPL-2.0-or-later
//! Fast direct-decoded bytecode execution for QuakeC and Q3 QVM.
//!
//! Pre-decodes raw bytecode (`QcStatement` and `QvmImage` / QVM 1.32b) into
//! compact flat instruction arrays (`FastQcOp` / `FastQvmOp`) with resolved
//! branch targets, pre-validated word offsets, and direct jump tables so the
//! inner execution loops avoid per-instruction decode, string dispatch, and
//! dynamic allocation overhead while maintaining exact semantic parity with
//! [`crate::qc_machine::QcMachine`] and [`crate::qvm_module::QvmModule`].

use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{
    QcBuiltinFn, QcFault, QcFunction, QcNumericProfile, QcOpcode, QcStatement, QcStrings,
};
use crate::qc_program::QcProgram;
use crate::qvm_image::{parse_qvm, QvmImage};
use crate::qvm_limits::{QVM_INSTRUCTION_BUDGET, QVM_MAX_RETURN_WORDS};

// ===========================================================================
// Part 1: Fast Direct-Decoded QuakeC VM
// ===========================================================================

/// Sentinel argument count for unsized `QcOpcode::Call` (preserves current
/// `argument_count` just like `QcMachine`).
const QC_CALL_KEEP_ARGC: u8 = u8::MAX;

/// Pre-decoded QuakeC operation with resolved word offsets and absolute jump
/// targets (`usize::MAX` denotes an out-of-range target that faults if taken).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastQcOp {
    AddF { a: u32, b: u32, c: u32 },
    SubF { a: u32, b: u32, c: u32 },
    MulF { a: u32, b: u32, c: u32 },
    DivF { a: u32, b: u32, c: u32 },
    AddV { a: u32, b: u32, c: u32 },
    SubV { a: u32, b: u32, c: u32 },
    MulV { a: u32, b: u32, c: u32 },
    MulFV { a: u32, b: u32, c: u32 },
    MulVF { a: u32, b: u32, c: u32 },
    EqF { a: u32, b: u32, c: u32 },
    NeF { a: u32, b: u32, c: u32 },
    EqV { a: u32, b: u32, c: u32 },
    NeV { a: u32, b: u32, c: u32 },
    EqI { a: u32, b: u32, c: u32 },
    NeI { a: u32, b: u32, c: u32 },
    EqS { a: u32, b: u32, c: u32 },
    NeS { a: u32, b: u32, c: u32 },
    NotS { a: u32, c: u32 },
    NotEnt { a: u32, c: u32 },
    NotFn { a: u32, c: u32 },
    Le { a: u32, b: u32, c: u32 },
    Ge { a: u32, b: u32, c: u32 },
    Lt { a: u32, b: u32, c: u32 },
    Gt { a: u32, b: u32, c: u32 },
    NotF { a: u32, c: u32 },
    NotV { a: u32, c: u32 },
    And { a: u32, b: u32, c: u32 },
    Or { a: u32, b: u32, c: u32 },
    BitAnd { a: u32, b: u32, c: u32 },
    BitOr { a: u32, b: u32, c: u32 },
    Store1 { src: u32, dst: u32 },
    Store3 { src: u32, dst: u32 },
    Load1 { ent: u32, fld: u32, dst: u32 },
    Load3 { ent: u32, fld: u32, dst: u32 },
    Address { ent: u32, fld: u32, dst: u32 },
    StoreP1 { src: u32, ptr: u32 },
    StoreP3 { src: u32, ptr: u32 },
    State { frame: u32, think: u32 },
    If { cond: u32, target: usize },
    IfNot { cond: u32, target: usize },
    Goto { target: usize },
    Call { func_word: u32, argc: u8 },
    Return { src: u32 },
}

/// Compact compiled metadata for one QuakeC function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledQcFunction {
    pub index: usize,
    pub name: String,
    pub first_statement: usize,
    pub local_words: usize,
    pub parameter_start: usize,
    pub parameter_sizes: Vec<usize>,
    pub builtin: Option<QcBuiltinFn>,
}

impl From<&QcFunction> for CompiledQcFunction {
    fn from(f: &QcFunction) -> Self {
        Self {
            index: f.index,
            name: f.name.clone(),
            first_statement: f.first_statement,
            local_words: f.local_words,
            parameter_start: f.parameter_start,
            parameter_sizes: f.parameter_sizes.clone(),
            builtin: f.builtin,
        }
    }
}

/// Pre-decoded QuakeC program ready for direct execution by [`execute_fast_qc`].
#[derive(Clone, Debug)]
pub struct CompiledQcProgram {
    pub ops: Vec<FastQcOp>,
    pub functions: Vec<CompiledQcFunction>,
    /// Minimum `globals.len()` for which every static operand word offset
    /// (including 3-word vector operands) is guaranteed in bounds.
    pub required_globals_len: usize,
}

fn resolve_qc_branch(statement: usize, offset: usize, statement_count: usize) -> usize {
    let delta = (offset as u16) as i16 as isize;
    let target = statement as isize + delta;
    if target < 0 || (target as usize) >= statement_count {
        usize::MAX
    } else {
        target as usize
    }
}

fn track_max_word(max_len: &mut usize, word: usize, width: usize) {
    if let Some(end) = word.checked_add(width) {
        if end > *max_len {
            *max_len = end;
        }
    }
}

impl CompiledQcProgram {
    /// Pre-decode a slice of `QcStatement`s and `QcFunction`s into a flat
    /// [`FastQcOp`] array with resolved absolute branch targets.
    pub fn compile(statements: &[QcStatement], functions: &[QcFunction]) -> Result<Self, String> {
        let count = statements.len();
        let mut ops = Vec::with_capacity(count);
        let mut required_globals_len = 4usize; // return words 1..4

        for (index, stmt) in statements.iter().enumerate() {
            let a = u32::try_from(stmt.a)
                .map_err(|_| format!("QuakeC operand a={} exceeds u32 at stmt {index}", stmt.a))?;
            let b = u32::try_from(stmt.b)
                .map_err(|_| format!("QuakeC operand b={} exceeds u32 at stmt {index}", stmt.b))?;
            let c = u32::try_from(stmt.c)
                .map_err(|_| format!("QuakeC operand c={} exceeds u32 at stmt {index}", stmt.c))?;

            let op = match stmt.opcode {
                QcOpcode::AddF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::AddF { a, b, c }
                }
                QcOpcode::SubF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::SubF { a, b, c }
                }
                QcOpcode::MulF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::MulF { a, b, c }
                }
                QcOpcode::DivF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::DivF { a, b, c }
                }
                QcOpcode::AddV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 3);
                    FastQcOp::AddV { a, b, c }
                }
                QcOpcode::SubV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 3);
                    FastQcOp::SubV { a, b, c }
                }
                QcOpcode::MulV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::MulV { a, b, c }
                }
                QcOpcode::MulFV => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 3);
                    FastQcOp::MulFV { a, b, c }
                }
                QcOpcode::MulVF => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 3);
                    FastQcOp::MulVF { a, b, c }
                }
                QcOpcode::EqF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::EqF { a, b, c }
                }
                QcOpcode::NeF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NeF { a, b, c }
                }
                QcOpcode::EqV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::EqV { a, b, c }
                }
                QcOpcode::NeV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NeV { a, b, c }
                }
                QcOpcode::EqI | QcOpcode::EqE | QcOpcode::EqFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::EqI { a, b, c }
                }
                QcOpcode::NeI | QcOpcode::NeE | QcOpcode::NeFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NeI { a, b, c }
                }
                QcOpcode::EqS => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::EqS { a, b, c }
                }
                QcOpcode::NeS => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NeS { a, b, c }
                }
                QcOpcode::NotS => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NotS { a, c }
                }
                QcOpcode::NotEnt => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NotEnt { a, c }
                }
                QcOpcode::NotFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NotFn { a, c }
                }
                QcOpcode::Le => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Le { a, b, c }
                }
                QcOpcode::Ge => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Ge { a, b, c }
                }
                QcOpcode::Lt => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Lt { a, b, c }
                }
                QcOpcode::Gt => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Gt { a, b, c }
                }
                QcOpcode::NotF => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NotF { a, c }
                }
                QcOpcode::NotV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::NotV { a, c }
                }
                QcOpcode::And => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::And { a, b, c }
                }
                QcOpcode::Or => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Or { a, b, c }
                }
                QcOpcode::BitAnd => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::BitAnd { a, b, c }
                }
                QcOpcode::BitOr => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::BitOr { a, b, c }
                }
                QcOpcode::StoreF
                | QcOpcode::StoreS
                | QcOpcode::StoreEnt
                | QcOpcode::StoreFld
                | QcOpcode::StoreFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    FastQcOp::Store1 { src: a, dst: b }
                }
                QcOpcode::StoreV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 3);
                    FastQcOp::Store3 { src: a, dst: b }
                }
                QcOpcode::LoadF
                | QcOpcode::LoadS
                | QcOpcode::LoadEnt
                | QcOpcode::LoadFld
                | QcOpcode::LoadFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Load1 {
                        ent: a,
                        fld: b,
                        dst: c,
                    }
                }
                QcOpcode::LoadV => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 3);
                    FastQcOp::Load3 {
                        ent: a,
                        fld: b,
                        dst: c,
                    }
                }
                QcOpcode::Address => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    track_max_word(&mut required_globals_len, stmt.c, 1);
                    FastQcOp::Address {
                        ent: a,
                        fld: b,
                        dst: c,
                    }
                }
                QcOpcode::StorePF
                | QcOpcode::StorePS
                | QcOpcode::StorePEnt
                | QcOpcode::StorePFld
                | QcOpcode::StorePFn => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    FastQcOp::StoreP1 { src: a, ptr: b }
                }
                QcOpcode::StorePV => {
                    track_max_word(&mut required_globals_len, stmt.a, 3);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    FastQcOp::StoreP3 { src: a, ptr: b }
                }
                QcOpcode::State => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    track_max_word(&mut required_globals_len, stmt.b, 1);
                    FastQcOp::State { frame: a, think: b }
                }
                QcOpcode::If => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    FastQcOp::If {
                        cond: a,
                        target: resolve_qc_branch(index, stmt.b, count),
                    }
                }
                QcOpcode::IfNot => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    FastQcOp::IfNot {
                        cond: a,
                        target: resolve_qc_branch(index, stmt.b, count),
                    }
                }
                QcOpcode::Goto => FastQcOp::Goto {
                    target: resolve_qc_branch(index, stmt.a, count),
                },
                QcOpcode::Call => {
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    FastQcOp::Call {
                        func_word: a,
                        argc: QC_CALL_KEEP_ARGC,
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
                    track_max_word(&mut required_globals_len, stmt.a, 1);
                    FastQcOp::Call {
                        func_word: a,
                        argc: stmt.opcode.call_argument_count().unwrap_or(0) as u8,
                    }
                }
                QcOpcode::Done | QcOpcode::Return => FastQcOp::Return { src: a },
            };
            ops.push(op);
        }

        let compiled_fns = functions.iter().map(CompiledQcFunction::from).collect();
        Ok(Self {
            ops,
            functions: compiled_fns,
            required_globals_len,
        })
    }

    /// Compile directly from a parsed [`QcProgram`].
    pub fn from_qc_program(program: &QcProgram) -> Result<Self, String> {
        let funcs = program.to_machine_functions();
        Self::compile(&program.statements, &funcs)
    }
}

/// Mutable execution state for [`execute_fast_qc`].
pub struct FastQcState {
    pub globals: Vec<u32>,
    pub strings: QcStrings,
    pub entities: Option<QcEntityMemory>,
    pub server_active: bool,
    pub numeric: QcNumericProfile,
    pub self_global: Option<usize>,
    pub time_global: Option<usize>,
    pub field_nextthink: Option<usize>,
    pub field_frame: Option<usize>,
    pub field_think: Option<usize>,
    pub argument_count: usize,
    pub statement_limit: usize,
    pub stack_limit: usize,
    pub local_stack_limit: usize,
    pub steps_executed: u64,
}

impl FastQcState {
    pub fn new(globals: Vec<u32>) -> Self {
        Self {
            globals,
            strings: QcStrings::new(&[]),
            entities: None,
            server_active: true,
            numeric: QcNumericProfile::binary32(),
            self_global: None,
            time_global: None,
            field_nextthink: None,
            field_frame: None,
            field_think: None,
            argument_count: 0,
            statement_limit: 100_000,
            stack_limit: 64,
            local_stack_limit: 2048,
            steps_executed: 0,
        }
    }

    pub fn from_qc_program(program: &QcProgram) -> Self {
        let mut state = Self::new(program.initial_globals_words());
        state.strings = QcStrings::new(&program.strings);
        state.self_global = program.global_definition("self").map(|d| d.offset);
        state.time_global = program.global_definition("time").map(|d| d.offset);
        state.field_nextthink = program.field_definition("nextthink").map(|d| d.offset);
        state.field_frame = program.field_definition("frame").map(|d| d.offset);
        state.field_think = program.field_definition("think").map(|d| d.offset);
        state
    }

    #[inline(always)]
    pub fn get_float(&self, word: usize) -> f32 {
        self.globals
            .get(word)
            .map(|bits| f32::from_bits(*bits))
            .unwrap_or(0.0)
    }

    #[inline(always)]
    pub fn set_float(&mut self, word: usize, value: f32) {
        if let Some(slot) = self.globals.get_mut(word) {
            *slot = value.to_bits();
        }
    }

    #[inline(always)]
    pub fn get_int(&self, word: usize) -> i32 {
        self.globals.get(word).copied().unwrap_or(0) as i32
    }

    #[inline(always)]
    pub fn set_int(&mut self, word: usize, value: i32) {
        if let Some(slot) = self.globals.get_mut(word) {
            *slot = value as u32;
        }
    }

    #[inline(always)]
    pub fn get_vector(&self, word: usize) -> [f32; 3] {
        [
            self.get_float(word),
            self.get_float(word + 1),
            self.get_float(word + 2),
        ]
    }

    #[inline(always)]
    pub fn set_vector(&mut self, word: usize, v: [f32; 3]) {
        self.set_float(word, v[0]);
        self.set_float(word + 1, v[1]);
        self.set_float(word + 2, v[2]);
    }

    #[inline(always)]
    pub fn return_float(&mut self, value: f32) {
        self.set_float(1, value);
    }

    #[inline(always)]
    pub fn return_int(&mut self, value: i32) {
        self.set_int(1, value);
    }

    #[inline(always)]
    pub fn return_vector(&mut self, value: [f32; 3]) {
        self.set_vector(1, value);
    }

    #[inline(always)]
    pub fn arg_float(&self, index: usize) -> f32 {
        self.get_float(4 + 3 * index)
    }

    #[inline(always)]
    pub fn arg_int(&self, index: usize) -> i32 {
        self.get_int(4 + 3 * index)
    }

    #[inline(always)]
    pub fn arg_vector(&self, index: usize) -> [f32; 3] {
        self.get_vector(4 + 3 * index)
    }

    pub fn arg_string(&self, index: usize) -> Result<String, QcFault> {
        self.strings.get(self.arg_int(index))
    }
}

struct FastQcFrame {
    caller_fn: usize,
    return_pc: usize,
    local_start: usize,
    local_len: usize,
    saved_offset: usize,
}

fn qc_fault(
    message: &str,
    statement: usize,
    function_index: usize,
    frames: &[FastQcFrame],
) -> QcFault {
    QcFault {
        message: message.to_string(),
        statement,
        function_index,
        call_stack: frames
            .iter()
            .map(|f| (f.caller_fn, f.return_pc.saturating_sub(1)))
            .collect(),
    }
}

fn qc_byte_compare(left: &str, right: &str) -> f32 {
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

/// Execute a pre-decoded [`CompiledQcProgram`] starting at `function_index`.
///
/// Builtin function calls (functions with `builtin.is_some()`) are dispatched
/// to `host_call`, which receives mutable access to [`FastQcState`] and the
/// called [`CompiledQcFunction`].
pub fn execute_fast_qc<H>(
    program: &CompiledQcProgram,
    state: &mut FastQcState,
    function_index: usize,
    argument_count: usize,
    host_call: &mut H,
) -> Result<(), QcFault>
where
    H: FnMut(&mut FastQcState, &CompiledQcFunction) -> Result<(), QcFault>,
{
    if argument_count > 8 {
        return Err(qc_fault("invalid argument count", 0, function_index, &[]));
    }
    state.argument_count = argument_count;

    let entry_fn = program
        .functions
        .get(function_index)
        .ok_or_else(|| qc_fault(&format!("invalid function {function_index}"), 0, 0, &[]))?;
    if entry_fn.builtin.is_some() {
        return host_call(state, entry_fn);
    }

    let mut frames: Vec<FastQcFrame> = Vec::with_capacity(state.stack_limit.min(32));
    let mut saved_locals: Vec<u32> = Vec::with_capacity(256);

    // Enter initial function frame.
    let mut current_fn = function_index;
    let mut pc: usize;
    {
        let begin = entry_fn.parameter_start;
        let len = entry_fn.local_words;
        if len > state.local_stack_limit {
            return Err(qc_fault("locals stack overflow", 0, 0, &[]));
        }
        if begin + len > state.globals.len() {
            return Err(qc_fault("locals outside globals", 0, 0, &[]));
        }
        let saved_offset = saved_locals.len();
        saved_locals.extend_from_slice(&state.globals[begin..begin + len]);
        let mut dst = begin;
        for (param_idx, &size) in entry_fn.parameter_sizes.iter().enumerate() {
            let src = 4 + param_idx * 3;
            for i in 0..size {
                if src + i >= state.globals.len() || dst + i >= state.globals.len() {
                    return Err(qc_fault("word outside storage", 0, function_index, &[]));
                }
                state.globals[dst + i] = state.globals[src + i];
            }
            dst += size;
        }
        frames.push(FastQcFrame {
            caller_fn: 0,
            return_pc: 0,
            local_start: begin,
            local_len: len,
            saved_offset,
        });
        pc = entry_fn.first_statement;
    }

    let ops = program.ops.as_slice();
    let ops_len = ops.len();
    let binary32 = state.numeric.is_binary32();
    let mut budget = state.statement_limit;
    let mut steps = 0u64;

    // Fast word readers/writers: when globals covers all statically encoded
    // offsets, we index directly without redundant length checks.
    let static_bounds_ok = state.globals.len() >= program.required_globals_len;

    macro_rules! rf {
        ($idx:expr) => {{
            let i = $idx as usize;
            if static_bounds_ok {
                f32::from_bits(state.globals[i])
            } else {
                state.get_float(i)
            }
        }};
    }
    macro_rules! wf {
        ($idx:expr, $val:expr) => {{
            let i = $idx as usize;
            let bits = ($val as f32).to_bits();
            if static_bounds_ok {
                state.globals[i] = bits;
            } else if let Some(slot) = state.globals.get_mut(i) {
                *slot = bits;
            }
        }};
    }
    macro_rules! ri {
        ($idx:expr) => {{
            let i = $idx as usize;
            if static_bounds_ok {
                state.globals[i] as i32
            } else {
                state.get_int(i)
            }
        }};
    }
    macro_rules! wi {
        ($idx:expr, $val:expr) => {{
            let i = $idx as usize;
            let bits = ($val as i32) as u32;
            if static_bounds_ok {
                state.globals[i] = bits;
            } else if let Some(slot) = state.globals.get_mut(i) {
                *slot = bits;
            }
        }};
    }

    while !frames.is_empty() {
        if pc >= ops_len {
            state.steps_executed += steps;
            return Err(qc_fault(
                "statement outside program",
                pc,
                current_fn,
                &frames,
            ));
        }
        if budget == 0 {
            state.steps_executed += steps;
            return Err(qc_fault("runaway loop error", pc, current_fn, &frames));
        }
        budget -= 1;
        steps += 1;

        let op = ops[pc];
        let cur_pc = pc;
        pc += 1;

        match op {
            FastQcOp::AddF { a, b, c } => {
                let res = if binary32 {
                    rf!(a) + rf!(b)
                } else {
                    state.numeric.add(rf!(a), rf!(b))
                };
                wf!(c, res);
            }
            FastQcOp::SubF { a, b, c } => {
                let res = if binary32 {
                    rf!(a) - rf!(b)
                } else {
                    state.numeric.subtract(rf!(a), rf!(b))
                };
                wf!(c, res);
            }
            FastQcOp::MulF { a, b, c } => {
                let res = if binary32 {
                    rf!(a) * rf!(b)
                } else {
                    state.numeric.multiply(rf!(a), rf!(b))
                };
                wf!(c, res);
            }
            FastQcOp::DivF { a, b, c } => {
                let res = if binary32 {
                    rf!(a) / rf!(b)
                } else {
                    state.numeric.divide(rf!(a), rf!(b))
                };
                wf!(c, res);
            }
            FastQcOp::AddV { a, b, c } => {
                if binary32 {
                    wf!(c, rf!(a) + rf!(b));
                    wf!(c + 1, rf!(a + 1) + rf!(b + 1));
                    wf!(c + 2, rf!(a + 2) + rf!(b + 2));
                } else {
                    for i in 0..3 {
                        let r = state.numeric.add(rf!(a + i), rf!(b + i));
                        wf!(c + i, r);
                    }
                }
            }
            FastQcOp::SubV { a, b, c } => {
                if binary32 {
                    wf!(c, rf!(a) - rf!(b));
                    wf!(c + 1, rf!(a + 1) - rf!(b + 1));
                    wf!(c + 2, rf!(a + 2) - rf!(b + 2));
                } else {
                    for i in 0..3 {
                        let r = state.numeric.subtract(rf!(a + i), rf!(b + i));
                        wf!(c + i, r);
                    }
                }
            }
            FastQcOp::MulV { a, b, c } => {
                let res = if binary32 {
                    (rf!(a) * rf!(b) + rf!(a + 1) * rf!(b + 1)) + rf!(a + 2) * rf!(b + 2)
                } else {
                    let p0 = state.numeric.multiply(rf!(a), rf!(b));
                    let p1 = state.numeric.multiply(rf!(a + 1), rf!(b + 1));
                    let p2 = state.numeric.multiply(rf!(a + 2), rf!(b + 2));
                    state.numeric.add(state.numeric.add(p0, p1), p2)
                };
                wf!(c, res);
            }
            FastQcOp::MulFV { a, b, c } => {
                let s = rf!(a);
                if binary32 {
                    wf!(c, s * rf!(b));
                    wf!(c + 1, s * rf!(b + 1));
                    wf!(c + 2, s * rf!(b + 2));
                } else {
                    for i in 0..3 {
                        let r = state.numeric.multiply(s, rf!(b + i));
                        wf!(c + i, r);
                    }
                }
            }
            FastQcOp::MulVF { a, b, c } => {
                let s = rf!(b);
                if binary32 {
                    wf!(c, rf!(a) * s);
                    wf!(c + 1, rf!(a + 1) * s);
                    wf!(c + 2, rf!(a + 2) * s);
                } else {
                    for i in 0..3 {
                        let r = state.numeric.multiply(rf!(a + i), s);
                        wf!(c + i, r);
                    }
                }
            }
            FastQcOp::EqF { a, b, c } => wf!(c, if rf!(a) == rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::NeF { a, b, c } => wf!(c, if rf!(a) != rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::EqV { a, b, c } => {
                let eq = rf!(a) == rf!(b) && rf!(a + 1) == rf!(b + 1) && rf!(a + 2) == rf!(b + 2);
                wf!(c, if eq { 1.0 } else { 0.0 });
            }
            FastQcOp::NeV { a, b, c } => {
                let ne = rf!(a) != rf!(b) || rf!(a + 1) != rf!(b + 1) || rf!(a + 2) != rf!(b + 2);
                wf!(c, if ne { 1.0 } else { 0.0 });
            }
            FastQcOp::EqI { a, b, c } => wf!(c, if ri!(a) == ri!(b) { 1.0 } else { 0.0 }),
            FastQcOp::NeI { a, b, c } => wf!(c, if ri!(a) != ri!(b) { 1.0 } else { 0.0 }),
            FastQcOp::EqS { a, b, c } => {
                let left = state.strings.get(ri!(a))?;
                let right = state.strings.get(ri!(b))?;
                wf!(c, if left == right { 1.0 } else { 0.0 });
            }
            FastQcOp::NeS { a, b, c } => {
                let left = state.strings.get(ri!(a))?;
                let right = state.strings.get(ri!(b))?;
                wf!(c, qc_byte_compare(&left, &right));
            }
            FastQcOp::NotS { a, c } => {
                let val = ri!(a);
                let empty = val == 0 || state.strings.get(val)?.is_empty();
                wf!(c, if empty { 1.0 } else { 0.0 });
            }
            FastQcOp::NotEnt { a, c } => {
                let ent_ref = ri!(a) as i64;
                let store = state
                    .entities
                    .as_ref()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                let slot = store
                    .slot(ent_ref)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wf!(c, if slot == 0 { 1.0 } else { 0.0 });
            }
            FastQcOp::NotFn { a, c } => wf!(c, if ri!(a) == 0 { 1.0 } else { 0.0 }),
            FastQcOp::Le { a, b, c } => wf!(c, if rf!(a) <= rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::Ge { a, b, c } => wf!(c, if rf!(a) >= rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::Lt { a, b, c } => wf!(c, if rf!(a) < rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::Gt { a, b, c } => wf!(c, if rf!(a) > rf!(b) { 1.0 } else { 0.0 }),
            FastQcOp::NotF { a, c } => wf!(c, if rf!(a) == 0.0 { 1.0 } else { 0.0 }),
            FastQcOp::NotV { a, c } => {
                let zero = rf!(a) == 0.0 && rf!(a + 1) == 0.0 && rf!(a + 2) == 0.0;
                wf!(c, if zero { 1.0 } else { 0.0 });
            }
            FastQcOp::And { a, b, c } => {
                wf!(
                    c,
                    if rf!(a) != 0.0 && rf!(b) != 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                );
            }
            FastQcOp::Or { a, b, c } => {
                wf!(
                    c,
                    if rf!(a) != 0.0 || rf!(b) != 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                );
            }
            FastQcOp::BitAnd { a, b, c } => {
                let left = state
                    .numeric
                    .to_int32(rf!(a))
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let right = state
                    .numeric
                    .to_int32(rf!(b))
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wf!(c, (left & right) as f32);
            }
            FastQcOp::BitOr { a, b, c } => {
                let left = state
                    .numeric
                    .to_int32(rf!(a))
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let right = state
                    .numeric
                    .to_int32(rf!(b))
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wf!(c, (left | right) as f32);
            }
            FastQcOp::Store1 { src, dst } => {
                let s = src as usize;
                let d = dst as usize;
                if static_bounds_ok {
                    state.globals[d] = state.globals[s];
                } else {
                    let len = state.globals.len();
                    if s >= len {
                        return Err(qc_fault(
                            &format!("word {s} outside {len}-word storage"),
                            cur_pc,
                            current_fn,
                            &frames,
                        ));
                    }
                    if d >= len {
                        return Err(qc_fault(
                            &format!("word {d} outside {len}-word storage"),
                            cur_pc,
                            current_fn,
                            &frames,
                        ));
                    }
                    state.globals[d] = state.globals[s];
                }
            }
            FastQcOp::Store3 { src, dst } => {
                let s = src as usize;
                let d = dst as usize;
                if static_bounds_ok {
                    state.globals[d] = state.globals[s];
                    state.globals[d + 1] = state.globals[s + 1];
                    state.globals[d + 2] = state.globals[s + 2];
                } else {
                    let len = state.globals.len();
                    for i in 0..3 {
                        if s + i >= len {
                            return Err(qc_fault(
                                &format!("word {} outside {len}-word storage", s + i),
                                cur_pc,
                                current_fn,
                                &frames,
                            ));
                        }
                        if d + i >= len {
                            return Err(qc_fault(
                                &format!("word {} outside {len}-word storage", d + i),
                                cur_pc,
                                current_fn,
                                &frames,
                            ));
                        }
                        state.globals[d + i] = state.globals[s + i];
                    }
                }
            }
            FastQcOp::Load1 { ent, fld, dst } => {
                let ent_ref = ri!(ent) as i64;
                let field = ri!(fld);
                let store = state
                    .entities
                    .as_ref()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                if field < 0 {
                    let fw = store.layout().field_words;
                    return Err(qc_fault(
                        &format!("word {field} outside {fw}-word storage"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let val = store
                    .read_int(ent_ref, field as u64)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wi!(dst, val);
            }
            FastQcOp::Load3 { ent, fld, dst } => {
                let ent_ref = ri!(ent) as i64;
                let field = ri!(fld);
                let store = state
                    .entities
                    .as_ref()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                if field < 0 {
                    let fw = store.layout().field_words;
                    return Err(qc_fault(
                        &format!("word {field} outside {fw}-word storage"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let f = field as u64;
                let v0 = store
                    .read_int(ent_ref, f)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let v1 = store
                    .read_int(ent_ref, f + 1)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let v2 = store
                    .read_int(ent_ref, f + 2)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wi!(dst, v0);
                wi!(dst + 1, v1);
                wi!(dst + 2, v2);
            }
            FastQcOp::Address { ent, fld, dst } => {
                let ent_ref = ri!(ent) as i64;
                let field_raw = ri!(fld);
                let store = state
                    .entities
                    .as_ref()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                let slot = store
                    .slot(ent_ref)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                if slot == 0 && state.server_active {
                    return Err(qc_fault(
                        "assignment to world entity",
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                if field_raw < 0 {
                    return Err(qc_fault(
                        &format!("invalid field offset {field_raw}"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let ptr = store
                    .pointer(ent_ref, field_raw as u64)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                wi!(dst, ptr as i32);
            }
            FastQcOp::StoreP1 { src, ptr } => {
                let pointer = ri!(ptr) as i64;
                if pointer < 0 {
                    return Err(qc_fault(
                        &format!("invalid entity pointer {pointer}"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let val = ri!(src);
                let store = state
                    .entities
                    .as_mut()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                let (slot, word) = store
                    .resolve_pointer(pointer as u64, 1)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let reference = (slot * store.layout().stride_bytes as usize) as i64;
                store
                    .write_int(reference, word as u64, val)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
            }
            FastQcOp::StoreP3 { src, ptr } => {
                let pointer = ri!(ptr) as i64;
                if pointer < 0 {
                    return Err(qc_fault(
                        &format!("invalid entity pointer {pointer}"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let v0 = ri!(src);
                let v1 = ri!(src + 1);
                let v2 = ri!(src + 2);
                let store = state
                    .entities
                    .as_mut()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                let (slot, word) = store
                    .resolve_pointer(pointer as u64, 3)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                let reference = (slot * store.layout().stride_bytes as usize) as i64;
                store
                    .write_int(reference, word as u64, v0)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                store
                    .write_int(reference, (word + 1) as u64, v1)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                store
                    .write_int(reference, (word + 2) as u64, v2)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
            }
            FastQcOp::State { frame, think } => {
                let self_word = state
                    .self_global
                    .ok_or_else(|| qc_fault("missing global self", cur_pc, current_fn, &frames))?;
                let time_word = state
                    .time_global
                    .ok_or_else(|| qc_fault("missing global time", cur_pc, current_fn, &frames))?;
                let f_nt = state.field_nextthink.ok_or_else(|| {
                    qc_fault(
                        "missing entity field nextthink",
                        cur_pc,
                        current_fn,
                        &frames,
                    )
                })?;
                let f_fr = state.field_frame.ok_or_else(|| {
                    qc_fault("missing entity field frame", cur_pc, current_fn, &frames)
                })?;
                let f_th = state.field_think.ok_or_else(|| {
                    qc_fault("missing entity field think", cur_pc, current_fn, &frames)
                })?;
                let reference = state.get_int(self_word) as i64;
                let nextthink = state.numeric.add(state.get_float(time_word), 0.1);
                let fr = rf!(frame);
                let th = ri!(think);
                let store = state
                    .entities
                    .as_mut()
                    .ok_or_else(|| qc_fault("missing entity store", cur_pc, current_fn, &frames))?;
                store
                    .write_float(reference, f_nt as u64, nextthink)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                store
                    .write_float(reference, f_fr as u64, fr)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
                store
                    .write_int(reference, f_th as u64, th)
                    .map_err(|e| qc_fault(&e, cur_pc, current_fn, &frames))?;
            }
            FastQcOp::If { cond, target } => {
                if ri!(cond) != 0 {
                    pc = target;
                }
            }
            FastQcOp::IfNot { cond, target } => {
                if ri!(cond) == 0 {
                    pc = target;
                }
            }
            FastQcOp::Goto { target } => {
                pc = target;
            }
            FastQcOp::Call { func_word, argc } => {
                let raw = ri!(func_word);
                if argc != QC_CALL_KEEP_ARGC {
                    state.argument_count = argc as usize;
                    if raw <= 0 {
                        return Err(qc_fault(
                            &format!("invalid function {raw}"),
                            cur_pc,
                            current_fn,
                            &frames,
                        ));
                    }
                } else if raw < 0 {
                    return Err(qc_fault(
                        &format!("invalid function {raw}"),
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let callee_idx = raw as usize;
                let callee = program.functions.get(callee_idx).ok_or_else(|| {
                    qc_fault(
                        &format!("invalid function {callee_idx}"),
                        cur_pc,
                        current_fn,
                        &frames,
                    )
                })?;
                if callee.builtin.is_some() {
                    host_call(state, callee)?;
                } else {
                    if frames.len() + 1 >= state.stack_limit {
                        return Err(qc_fault("stack overflow", cur_pc, current_fn, &frames));
                    }
                    let begin = callee.parameter_start;
                    let len = callee.local_words;
                    if saved_locals.len() + len > state.local_stack_limit {
                        return Err(qc_fault(
                            "locals stack overflow",
                            cur_pc,
                            current_fn,
                            &frames,
                        ));
                    }
                    if begin + len > state.globals.len() {
                        return Err(qc_fault(
                            "locals outside globals",
                            cur_pc,
                            current_fn,
                            &frames,
                        ));
                    }
                    let saved_offset = saved_locals.len();
                    saved_locals.extend_from_slice(&state.globals[begin..begin + len]);
                    let mut dst = begin;
                    for (param_idx, &size) in callee.parameter_sizes.iter().enumerate() {
                        let src = 4 + param_idx * 3;
                        for i in 0..size {
                            if src + i >= state.globals.len() || dst + i >= state.globals.len() {
                                return Err(qc_fault(
                                    "word outside storage",
                                    cur_pc,
                                    current_fn,
                                    &frames,
                                ));
                            }
                            state.globals[dst + i] = state.globals[src + i];
                        }
                        dst += size;
                    }
                    frames.push(FastQcFrame {
                        caller_fn: current_fn,
                        return_pc: pc,
                        local_start: begin,
                        local_len: len,
                        saved_offset,
                    });
                    current_fn = callee_idx;
                    pc = callee.first_statement;
                }
            }
            FastQcOp::Return { src } => {
                let s = src as usize;
                if state.globals.len() < 4 {
                    return Err(qc_fault(
                        "word outside storage",
                        cur_pc,
                        current_fn,
                        &frames,
                    ));
                }
                let r0 = state.globals.get(s).copied().unwrap_or(0);
                let r1 = state.globals.get(s + 1).copied().unwrap_or(0);
                let r2 = state.globals.get(s + 2).copied().unwrap_or(0);
                state.globals[1] = r0;
                state.globals[2] = r1;
                state.globals[3] = r2;

                let frame = frames
                    .pop()
                    .ok_or_else(|| qc_fault("stack underflow", cur_pc, current_fn, &frames))?;
                if frame.local_len > 0 {
                    state.globals[frame.local_start..frame.local_start + frame.local_len]
                        .copy_from_slice(
                            &saved_locals[frame.saved_offset..frame.saved_offset + frame.local_len],
                        );
                    saved_locals.truncate(frame.saved_offset);
                }
                current_fn = frame.caller_fn;
                pc = frame.return_pc;
            }
        }
    }

    state.steps_executed += steps;
    Ok(())
}

// ===========================================================================
// Part 2: Fast Direct-Decoded Q3 QVM Bytecode VM
// ===========================================================================

/// Pre-decoded Q3 QVM 1.32b instruction with resolved instruction-index branch
/// targets and inline operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastQvmOp {
    Undef,
    Ignore,
    Break,
    Enter(u32),
    Leave(u32),
    Call,
    Push,
    Pop,
    Const(i32),
    Local(i32),
    Jump,
    Eq(usize),
    Ne(usize),
    Lti(usize),
    Lei(usize),
    Gti(usize),
    Gei(usize),
    Ltu(usize),
    Leu(usize),
    Gtu(usize),
    Geu(usize),
    Eqf(usize),
    Nef(usize),
    Ltf(usize),
    Lef(usize),
    Gtf(usize),
    Gef(usize),
    Load1,
    Load2,
    Load4,
    Store1,
    Store2,
    Store4,
    Arg(u8),
    BlockCopy(u32),
    Sex8,
    Sex16,
    NegI,
    Add,
    Sub,
    DivI,
    DivU,
    ModI,
    ModU,
    MulI,
    MulU,
    Band,
    Bor,
    Bxor,
    Bcom,
    Lsh,
    Rshi,
    Rshu,
    NegF,
    AddF,
    SubF,
    DivF,
    MulF,
    CvIf,
    CvFi,
}

/// Pre-decoded QVM program with flat instruction array and direct jump table.
#[derive(Clone, Debug)]
pub struct CompiledQvmProgram {
    pub ops: Vec<FastQvmOp>,
    /// Direct instruction-index jump table (`jump_table[instr_idx] == ops index`).
    pub jump_table: Vec<usize>,
    pub initialized_data: Vec<u8>,
    pub data_length: usize,
    pub literal_length: usize,
    pub bss_length: usize,
    pub allocated_data_length: usize,
    pub data_mask: usize,
}

impl CompiledQvmProgram {
    /// Compile from a decoded [`QvmImage`].
    pub fn from_image(image: &QvmImage) -> Result<Self, String> {
        let count = image.instructions.len();
        let mut ops = Vec::with_capacity(count);
        let mut jump_table = Vec::with_capacity(count);

        for (idx, ins) in image.instructions.iter().enumerate() {
            jump_table.push(idx);
            let target = |op_val: i32| -> Result<usize, String> {
                if op_val < 0 || (op_val as usize) >= count {
                    return Err(format!(
                        "QVM branch target {op_val} outside instruction table ({count})"
                    ));
                }
                Ok(op_val as usize)
            };

            let fast_op = match ins.opcode {
                0 => FastQvmOp::Undef,
                1 => FastQvmOp::Ignore,
                2 => FastQvmOp::Break,
                3 => {
                    if ins.operand < 0 || ins.operand % 4 != 0 {
                        return Err(format!("QVM OP_ENTER invalid frame size {}", ins.operand));
                    }
                    FastQvmOp::Enter(ins.operand as u32)
                }
                4 => {
                    if ins.operand < 0 || ins.operand % 4 != 0 {
                        return Err(format!("QVM OP_LEAVE invalid frame size {}", ins.operand));
                    }
                    FastQvmOp::Leave(ins.operand as u32)
                }
                5 => FastQvmOp::Call,
                6 => FastQvmOp::Push,
                7 => FastQvmOp::Pop,
                8 => FastQvmOp::Const(ins.operand),
                9 => FastQvmOp::Local(ins.operand),
                10 => FastQvmOp::Jump,
                11 => FastQvmOp::Eq(target(ins.operand)?),
                12 => FastQvmOp::Ne(target(ins.operand)?),
                13 => FastQvmOp::Lti(target(ins.operand)?),
                14 => FastQvmOp::Lei(target(ins.operand)?),
                15 => FastQvmOp::Gti(target(ins.operand)?),
                16 => FastQvmOp::Gei(target(ins.operand)?),
                17 => FastQvmOp::Ltu(target(ins.operand)?),
                18 => FastQvmOp::Leu(target(ins.operand)?),
                19 => FastQvmOp::Gtu(target(ins.operand)?),
                20 => FastQvmOp::Geu(target(ins.operand)?),
                21 => FastQvmOp::Eqf(target(ins.operand)?),
                22 => FastQvmOp::Nef(target(ins.operand)?),
                23 => FastQvmOp::Ltf(target(ins.operand)?),
                24 => FastQvmOp::Lef(target(ins.operand)?),
                25 => FastQvmOp::Gtf(target(ins.operand)?),
                26 => FastQvmOp::Gef(target(ins.operand)?),
                27 => FastQvmOp::Load1,
                28 => FastQvmOp::Load2,
                29 => FastQvmOp::Load4,
                30 => FastQvmOp::Store1,
                31 => FastQvmOp::Store2,
                32 => FastQvmOp::Store4,
                33 => FastQvmOp::Arg(ins.operand as u8),
                34 => {
                    if ins.operand < 0 {
                        return Err(format!("QVM OP_BLOCK_COPY negative count {}", ins.operand));
                    }
                    FastQvmOp::BlockCopy(ins.operand as u32)
                }
                35 => FastQvmOp::Sex8,
                36 => FastQvmOp::Sex16,
                37 => FastQvmOp::NegI,
                38 => FastQvmOp::Add,
                39 => FastQvmOp::Sub,
                40 => FastQvmOp::DivI,
                41 => FastQvmOp::DivU,
                42 => FastQvmOp::ModI,
                43 => FastQvmOp::ModU,
                44 => FastQvmOp::MulI,
                45 => FastQvmOp::MulU,
                46 => FastQvmOp::Band,
                47 => FastQvmOp::Bor,
                48 => FastQvmOp::Bxor,
                49 => FastQvmOp::Bcom,
                50 => FastQvmOp::Lsh,
                51 => FastQvmOp::Rshi,
                52 => FastQvmOp::Rshu,
                53 => FastQvmOp::NegF,
                54 => FastQvmOp::AddF,
                55 => FastQvmOp::SubF,
                56 => FastQvmOp::DivF,
                57 => FastQvmOp::MulF,
                58 => FastQvmOp::CvIf,
                59 => FastQvmOp::CvFi,
                other => return Err(format!("unknown QVM opcode {other}")),
            };
            ops.push(fast_op);
        }

        // Ensure allocated_data_length is a power of two >= 1024 for stack space.
        let mut alloc = (image.allocated_data_length as usize).max(1024);
        if !alloc.is_power_of_two() {
            alloc = alloc.next_power_of_two();
        }
        Ok(Self {
            ops,
            jump_table,
            initialized_data: image.initialized_data.clone(),
            data_length: image.data_length as usize,
            literal_length: image.literal_length as usize,
            bss_length: image.bss_length as usize,
            allocated_data_length: alloc,
            data_mask: alloc - 1,
        })
    }

    /// Parse raw `.qvm` bytes via [`parse_qvm`] and compile immediately.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let image = parse_qvm(bytes)?;
        Self::from_image(&image)
    }

    /// Construct a [`CompiledQvmProgram`] directly from pre-built [`FastQvmOp`]s.
    pub fn from_ops(ops: Vec<FastQvmOp>, data_size_pow2: usize) -> Result<Self, String> {
        if data_size_pow2 < 256 || !data_size_pow2.is_power_of_two() {
            return Err("QVM data size must be a power of two >= 256".to_string());
        }
        let jump_table = (0..ops.len()).collect();
        Ok(Self {
            ops,
            jump_table,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: data_size_pow2,
            data_mask: data_size_pow2 - 1,
        })
    }
}

/// Mutable QVM data/stack state for [`execute_fast_qvm`].
#[derive(Clone, Debug)]
pub struct FastQvmState {
    pub memory: Vec<u8>,
    pub data_mask: usize,
    pub program_stack: usize,
    pub op_stack: [i32; 256],
    pub op_sp: usize,
    pub instruction_budget: u64,
    pub instructions_executed: u64,
    pub break_count: u64,
}

impl FastQvmState {
    /// Allocate and initialize data memory + stack for a [`CompiledQvmProgram`].
    pub fn new_for_program(program: &CompiledQvmProgram) -> Self {
        let alloc = program.allocated_data_length;
        let mut memory = vec![0u8; alloc];
        let init_len = program.initialized_data.len().min(alloc);
        memory[..init_len].copy_from_slice(&program.initialized_data[..init_len]);
        Self {
            memory,
            data_mask: program.data_mask,
            program_stack: alloc,
            op_stack: [0i32; 256],
            op_sp: 0,
            instruction_budget: QVM_INSTRUCTION_BUDGET as u64,
            instructions_executed: 0,
            break_count: 0,
        }
    }

    #[inline(always)]
    pub fn read_i32(&self, addr: usize) -> i32 {
        let a = addr & self.data_mask & !3;
        i32::from_le_bytes([
            self.memory[a],
            self.memory[a + 1],
            self.memory[a + 2],
            self.memory[a + 3],
        ])
    }

    #[inline(always)]
    pub fn write_i32(&mut self, addr: usize, value: i32) {
        let a = addr & self.data_mask & !3;
        self.memory[a..a + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[inline(always)]
    pub fn read_f32(&self, addr: usize) -> f32 {
        f32::from_bits(self.read_i32(addr) as u32)
    }

    #[inline(always)]
    pub fn write_f32(&mut self, addr: usize, value: f32) {
        self.write_i32(addr, value.to_bits() as i32);
    }
}

#[inline(always)]
fn qvm_f32(w: i32) -> f32 {
    f32::from_bits(w as u32)
}

#[inline(always)]
fn qvm_bits(v: f32) -> i32 {
    v.to_bits() as i32
}

/// Execute a pre-decoded [`CompiledQvmProgram`] starting at `entry_index` with
/// up to 10 `args` (standard `vmMain` calling convention).
///
/// Negative `OP_CALL` targets invoke `syscall(trap_number, arg_words, &mut memory)`
/// where `trap_number = -1 - target`.
pub fn execute_fast_qvm<F>(
    program: &CompiledQvmProgram,
    state: &mut FastQvmState,
    entry_index: usize,
    args: &[i32],
    syscall: &mut F,
) -> Result<i32, String>
where
    F: FnMut(i32, &[i32], &mut [u8]) -> Result<i32, String>,
{
    if args.len() > 10 {
        return Err("QVM entry accepts at most ten argument words".to_string());
    }
    let ops = program.ops.as_slice();
    let jump_table = program.jump_table.as_slice();
    let ops_len = ops.len();
    if entry_index >= jump_table.len() {
        return Err(format!("invalid QVM instruction index {entry_index}"));
    }
    let mask = state.data_mask;
    if state.memory.len() != mask + 1 || !(mask + 1).is_power_of_two() || state.memory.len() < 64 {
        return Err("QVM memory length does not match power-of-two data_mask".to_string());
    }

    // Reserve host entry frame: [sp+0] = -1, [sp+4] = 0, [sp+8..sp+48] = args.
    const ENTRY_FRAME_BYTES: usize = 48;
    let saved_program_stack = state.program_stack;
    let entry_sp = saved_program_stack
        .checked_sub(ENTRY_FRAME_BYTES)
        .ok_or_else(|| "QVM program stack overflow on entry".to_string())?;
    if !entry_sp.is_multiple_of(4) {
        return Err("QVM program stack is misaligned".to_string());
    }
    state.memory[entry_sp..entry_sp + 4].copy_from_slice(&(-1i32).to_le_bytes());
    state.memory[entry_sp + 4..entry_sp + 8].copy_from_slice(&0i32.to_le_bytes());
    for (i, &arg) in args.iter().enumerate() {
        let off = entry_sp + 8 + i * 4;
        state.memory[off..off + 4].copy_from_slice(&arg.to_le_bytes());
    }
    for i in args.len()..10 {
        let off = entry_sp + 8 + i * 4;
        state.memory[off..off + 4].copy_from_slice(&0i32.to_le_bytes());
    }

    let mut sp = entry_sp;
    let mut pc = jump_table[entry_index];
    let mut op_stack = [0i32; 256];
    let mut op_sp: usize = 0; // 1-based depth; top of stack is op_stack[op_sp]
    let mut returns: Vec<(usize, usize)> = Vec::with_capacity(64);
    let mut remaining = state.instruction_budget;
    let mut executed = 0u64;
    let mem = state.memory.as_mut_slice();

    macro_rules! push {
        ($v:expr) => {{
            if op_sp == 255 {
                return Err("QVM operand stack overflow".to_string());
            }
            op_sp += 1;
            op_stack[op_sp] = $v;
        }};
    }
    macro_rules! pop {
        () => {{
            if op_sp == 0 {
                return Err("QVM operand stack underflow".to_string());
            }
            let v = op_stack[op_sp];
            op_sp -= 1;
            v
        }};
    }
    macro_rules! read_w {
        ($addr:expr) => {{
            let a = ($addr) & mask & !3;
            i32::from_le_bytes([mem[a], mem[a + 1], mem[a + 2], mem[a + 3]])
        }};
    }
    macro_rules! write_w {
        ($addr:expr, $val:expr) => {{
            let a = ($addr) & mask & !3;
            let bytes = ($val as i32).to_le_bytes();
            mem[a] = bytes[0];
            mem[a + 1] = bytes[1];
            mem[a + 2] = bytes[2];
            mem[a + 3] = bytes[3];
        }};
    }

    let result: Result<i32, String> = loop {
        if pc >= ops_len {
            break Err("VM pc out of range".to_string());
        }
        if remaining == 0 {
            break Err("QVM instruction budget exceeded".to_string());
        }
        remaining -= 1;
        executed += 1;

        let op = ops[pc];
        pc += 1;

        match op {
            FastQvmOp::Undef | FastQvmOp::Ignore => {}
            FastQvmOp::Break => {
                state.break_count = state.break_count.wrapping_add(1);
            }
            FastQvmOp::Enter(size) => {
                let Some(next_sp) = sp.checked_sub(size as usize) else {
                    break Err("QVM program stack underflow".to_string());
                };
                sp = next_sp;
            }
            FastQvmOp::Leave(size) => {
                sp = sp.wrapping_add(size as usize);
                if let Some((caller_sp, return_pc)) = returns.pop() {
                    if caller_sp != sp {
                        break Err(
                            "QVM function returned with an invalid program stack".to_string()
                        );
                    }
                    pc = return_pc;
                } else if sp == entry_sp {
                    if op_sp == 0 {
                        break Err("QVM operand stack underflow".to_string());
                    }
                    let ret = op_stack[op_sp];
                    op_sp -= 1;
                    break Ok(ret);
                } else {
                    let target = read_w!(sp);
                    if target == -1 {
                        if op_sp != 1 {
                            break Err(format!("Interpreter error: opStack = {op_sp}"));
                        }
                        let ret = op_stack[1];
                        op_sp = 0;
                        break Ok(ret);
                    }
                    if target < 0 || (target as usize) >= jump_table.len() {
                        break Err(format!("invalid QVM instruction index {target}"));
                    }
                    pc = jump_table[target as usize];
                }
            }
            FastQvmOp::Call => {
                let return_pc = pc;
                write_w!(sp, return_pc as i32);
                let target = pop!();
                if target >= 0 {
                    let target_idx = target as usize;
                    if target_idx >= jump_table.len() {
                        break Err(format!("invalid QVM instruction index {target}"));
                    }
                    if returns.len() * 2 >= QVM_MAX_RETURN_WORDS {
                        break Err("VM call depth exceeded".to_string());
                    }
                    returns.push((sp, return_pc));
                    pc = jump_table[target_idx];
                } else {
                    let trap_number = -1 - target;
                    write_w!(sp + 4, trap_number);
                    // Extract up to 16 argument words placed via OP_ARG at sp+8..
                    let mut syscall_args = [0i32; 16];
                    let arg_base = sp + 8;
                    let avail_words = (mem.len().saturating_sub(arg_base) / 4).min(16);
                    for (i, slot) in syscall_args[..avail_words].iter_mut().enumerate() {
                        let off = arg_base + i * 4;
                        *slot = i32::from_le_bytes([
                            mem[off],
                            mem[off + 1],
                            mem[off + 2],
                            mem[off + 3],
                        ]);
                    }
                    match syscall(trap_number, &syscall_args[..avail_words], mem) {
                        Ok(val) => {
                            push!(val);
                            pc = return_pc;
                        }
                        Err(err) => break Err(err),
                    }
                }
            }
            FastQvmOp::Push => {
                if op_sp == 255 {
                    break Err("QVM operand stack overflow".to_string());
                }
                op_sp += 1;
            }
            FastQvmOp::Pop => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_sp -= 1;
            }
            FastQvmOp::Const(v) => push!(v),
            FastQvmOp::Local(off) => push!((sp as i32).wrapping_add(off)),
            FastQvmOp::Jump => {
                let target = pop!();
                if target < 0 || (target as usize) >= jump_table.len() {
                    break Err(format!("invalid QVM instruction index {target}"));
                }
                pc = jump_table[target as usize];
            }
            FastQvmOp::Eq(t) => {
                let r = pop!();
                let l = pop!();
                if l == r {
                    pc = t;
                }
            }
            FastQvmOp::Ne(t) => {
                let r = pop!();
                let l = pop!();
                if l != r {
                    pc = t;
                }
            }
            FastQvmOp::Lti(t) => {
                let r = pop!();
                let l = pop!();
                if l < r {
                    pc = t;
                }
            }
            FastQvmOp::Lei(t) => {
                let r = pop!();
                let l = pop!();
                if l <= r {
                    pc = t;
                }
            }
            FastQvmOp::Gti(t) => {
                let r = pop!();
                let l = pop!();
                if l > r {
                    pc = t;
                }
            }
            FastQvmOp::Gei(t) => {
                let r = pop!();
                let l = pop!();
                if l >= r {
                    pc = t;
                }
            }
            FastQvmOp::Ltu(t) => {
                let r = pop!() as u32;
                let l = pop!() as u32;
                if l < r {
                    pc = t;
                }
            }
            FastQvmOp::Leu(t) => {
                let r = pop!() as u32;
                let l = pop!() as u32;
                if l <= r {
                    pc = t;
                }
            }
            FastQvmOp::Gtu(t) => {
                let r = pop!() as u32;
                let l = pop!() as u32;
                if l > r {
                    pc = t;
                }
            }
            FastQvmOp::Geu(t) => {
                let r = pop!() as u32;
                let l = pop!() as u32;
                if l >= r {
                    pc = t;
                }
            }
            FastQvmOp::Eqf(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l == r {
                    pc = t;
                }
            }
            FastQvmOp::Nef(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l != r {
                    pc = t;
                }
            }
            FastQvmOp::Ltf(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l < r {
                    pc = t;
                }
            }
            FastQvmOp::Lef(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l <= r {
                    pc = t;
                }
            }
            FastQvmOp::Gtf(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l > r {
                    pc = t;
                }
            }
            FastQvmOp::Gef(t) => {
                let r = qvm_f32(pop!());
                let l = qvm_f32(pop!());
                if l >= r {
                    pc = t;
                }
            }
            FastQvmOp::Load1 => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                let a = (op_stack[op_sp] as u32 as usize) & mask;
                op_stack[op_sp] = mem[a] as i32;
            }
            FastQvmOp::Load2 => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                let a = (op_stack[op_sp] as u32 as usize) & mask & !1;
                op_stack[op_sp] = u16::from_le_bytes([mem[a], mem[a + 1]]) as i32;
            }
            FastQvmOp::Load4 => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                let a = (op_stack[op_sp] as u32 as usize) & mask & !3;
                op_stack[op_sp] = i32::from_le_bytes([mem[a], mem[a + 1], mem[a + 2], mem[a + 3]]);
            }
            FastQvmOp::Store1 => {
                let v = pop!();
                let a = (pop!() as u32 as usize) & mask;
                mem[a] = v as u8;
            }
            FastQvmOp::Store2 => {
                let v = pop!();
                let a = (pop!() as u32 as usize) & mask & !1;
                let bytes = (v as u16).to_le_bytes();
                mem[a] = bytes[0];
                mem[a + 1] = bytes[1];
            }
            FastQvmOp::Store4 => {
                let v = pop!();
                let a = (pop!() as u32 as usize) & mask & !3;
                write_w!(a, v);
            }
            FastQvmOp::Arg(off) => {
                let v = pop!();
                let a = (sp as i32).wrapping_add(off as i32) as usize;
                write_w!(a, v);
            }
            FastQvmOp::BlockCopy(count) => {
                let src_raw = pop!();
                let dst_raw = pop!();
                let word_bytes = ((count >> 2) << 2) as usize;
                let from = (src_raw as u32 as usize) & mask;
                let to = (dst_raw as u32 as usize) & mask;
                let mem_len = mask.saturating_add(1).min(mem.len());
                if from.saturating_add(word_bytes) > mem_len
                    || to.saturating_add(word_bytes) > mem_len
                {
                    break Err("OP_BLOCK_COPY out of range".to_string());
                }
                // Forward 32-bit word copy matching `vm_x86.c:1018-1038` (`rep movsd`, DF=0).
                for off in (0..word_bytes).step_by(4) {
                    let word = [
                        mem[from + off],
                        mem[from + off + 1],
                        mem[from + off + 2],
                        mem[from + off + 3],
                    ];
                    mem[to + off..to + off + 4].copy_from_slice(&word);
                }
            }
            FastQvmOp::Sex8 => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = (op_stack[op_sp] << 24) >> 24;
            }
            FastQvmOp::Sex16 => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = (op_stack[op_sp] << 16) >> 16;
            }
            FastQvmOp::NegI => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = op_stack[op_sp].wrapping_neg();
            }
            FastQvmOp::Bcom => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = !op_stack[op_sp];
            }
            FastQvmOp::NegF => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(-qvm_f32(op_stack[op_sp]));
            }
            FastQvmOp::CvIf => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(op_stack[op_sp] as f32);
            }
            FastQvmOp::CvFi => {
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = crate::qvm_operations::qvm_cvfi(qvm_f32(op_stack[op_sp]));
            }
            FastQvmOp::Add => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = op_stack[op_sp].wrapping_add(r);
            }
            FastQvmOp::Sub => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = op_stack[op_sp].wrapping_sub(r);
            }
            FastQvmOp::MulI | FastQvmOp::MulU => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = op_stack[op_sp].wrapping_mul(r);
            }
            FastQvmOp::DivI => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                let l = op_stack[op_sp];
                if r == 0 {
                    break Err("QVM integer division or modulo by zero".to_string());
                }
                if l == i32::MIN && r == -1 {
                    break Err("QVM signed division or modulo overflow".to_string());
                }
                op_stack[op_sp] = l.wrapping_div(r);
            }
            FastQvmOp::ModI => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                let l = op_stack[op_sp];
                if r == 0 {
                    break Err("QVM integer division or modulo by zero".to_string());
                }
                if l == i32::MIN && r == -1 {
                    break Err("QVM signed division or modulo overflow".to_string());
                }
                op_stack[op_sp] = l.wrapping_rem(r);
            }
            FastQvmOp::DivU => {
                let r = pop!() as u32;
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                if r == 0 {
                    break Err("QVM integer division or modulo by zero".to_string());
                }
                op_stack[op_sp] = ((op_stack[op_sp] as u32) / r) as i32;
            }
            FastQvmOp::ModU => {
                let r = pop!() as u32;
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                if r == 0 {
                    break Err("QVM integer division or modulo by zero".to_string());
                }
                op_stack[op_sp] = ((op_stack[op_sp] as u32) % r) as i32;
            }
            FastQvmOp::Band => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] &= r;
            }
            FastQvmOp::Bor => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] |= r;
            }
            FastQvmOp::Bxor => {
                let r = pop!();
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] ^= r;
            }
            FastQvmOp::Lsh => {
                let r = pop!() as u32 & 31;
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] <<= r;
            }
            FastQvmOp::Rshi => {
                let r = pop!() as u32 & 31;
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] >>= r;
            }
            FastQvmOp::Rshu => {
                let r = pop!() as u32 & 31;
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = ((op_stack[op_sp] as u32) >> r) as i32;
            }
            FastQvmOp::AddF => {
                let r = qvm_f32(pop!());
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(qvm_f32(op_stack[op_sp]) + r);
            }
            FastQvmOp::SubF => {
                let r = qvm_f32(pop!());
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(qvm_f32(op_stack[op_sp]) - r);
            }
            FastQvmOp::MulF => {
                let r = qvm_f32(pop!());
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(qvm_f32(op_stack[op_sp]) * r);
            }
            FastQvmOp::DivF => {
                let r = qvm_f32(pop!());
                if op_sp == 0 {
                    break Err("QVM operand stack underflow".to_string());
                }
                op_stack[op_sp] = qvm_bits(qvm_f32(op_stack[op_sp]) / r);
            }
        }
    };

    state.program_stack = saved_program_stack;
    state.op_stack = op_stack;
    state.op_sp = op_sp;
    state.instructions_executed += executed;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_entities::{QcEntityLayout, QcEntityMemory};
    use crate::qc_machine::{QcMachine, QcOpcode, QcStatement};
    use crate::qvm_image::{QvmOpcode, QVM_MAGIC};
    use crate::qvm_import::{AbiProfile, QvmRole};
    use crate::qvm_memory::QvmMemory;
    use crate::qvm_module::QvmModule;
    use crate::qvm_syscall_host::QvmSyscallHost;

    fn stmt(opcode: QcOpcode, a: usize, b: usize, c: usize) -> QcStatement {
        QcStatement { opcode, a, b, c }
    }

    fn build_qvm_bytes(instructions: &[(u8, Option<i32>)], data: &[u8], bss: i32) -> Vec<u8> {
        let mut code = Vec::new();
        for &(op, operand) in instructions {
            code.push(op);
            if op == QvmOpcode::Arg as u8 {
                code.push(operand.unwrap_or(0) as u8);
            } else if let Some(val) = operand {
                code.extend_from_slice(&val.to_le_bytes());
            }
        }
        let code_offset = 32i32;
        let code_length = code.len() as i32;
        let data_offset = code_offset + code_length;
        let data_length = data.len() as i32;
        let mut out = Vec::new();
        out.extend_from_slice(&QVM_MAGIC.to_le_bytes());
        out.extend_from_slice(&(instructions.len() as i32).to_le_bytes());
        out.extend_from_slice(&code_offset.to_le_bytes());
        out.extend_from_slice(&code_length.to_le_bytes());
        out.extend_from_slice(&data_offset.to_le_bytes());
        out.extend_from_slice(&data_length.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // literal_length
        out.extend_from_slice(&bss.to_le_bytes());
        out.extend_from_slice(&code);
        out.extend_from_slice(data);
        out
    }

    #[derive(Default)]
    struct TestQvmHost {
        traps: Vec<(i32, i32)>,
    }

    impl QvmSyscallHost for TestQvmHost {
        fn handle_syscall(
            &mut self,
            _role: QvmRole,
            _abi: AbiProfile,
            _classified: Option<i32>,
            raw_trap: i32,
            words: &[u8],
            _memory: &mut QvmMemory,
            _args: &[String],
        ) -> Result<Option<i32>, String> {
            let arg0 = if words.len() >= 8 {
                i32::from_le_bytes([words[4], words[5], words[6], words[7]])
            } else {
                0
            };
            self.traps.push((raw_trap, arg0));
            Ok(Some(raw_trap * 100 + arg0))
        }
    }

    #[test]
    fn qc_fast_vm_matches_qc_machine_arithmetic_vectors_and_loops() {
        // Compute sum_{i=1..=100} i AND vector dot/scale/add/sub inside a loop.
        // Globals layout:
        // 1..4  : return
        // 30    : counter i (float)
        // 31    : limit 100.0
        // 32    : step 1.0
        // 33    : sum (float)
        // 34    : cmp temp
        // 40..43: vec A = (1, 2, 3)
        // 43..46: vec B = (4, 5, 6)
        // 46..49: vec C (A + B)
        // 49..52: vec D (2.0 * C)
        // 52    : scalar 2.0
        // 53    : dot(A, D)
        let mut globals = vec![0u32; 64];
        globals[30] = 1.0f32.to_bits();
        globals[31] = 100.0f32.to_bits();
        globals[32] = 1.0f32.to_bits();
        globals[33] = 0.0f32.to_bits();
        globals[40] = 1.0f32.to_bits();
        globals[41] = 2.0f32.to_bits();
        globals[42] = 3.0f32.to_bits();
        globals[43] = 4.0f32.to_bits();
        globals[44] = 5.0f32.to_bits();
        globals[45] = 6.0f32.to_bits();
        globals[52] = 2.0f32.to_bits();

        let back_offset = (-5i16) as u16 as usize;
        let statements = vec![
            // 0: loop: cmp = (i <= 100)
            stmt(QcOpcode::Le, 30, 31, 34),
            // 1: ifnot cmp -> +5 (stmt 6)
            stmt(QcOpcode::IfNot, 34, 5, 0),
            // 2: sum = sum + i
            stmt(QcOpcode::AddF, 33, 30, 33),
            // 3: i = i + 1
            stmt(QcOpcode::AddF, 30, 32, 30),
            // 4: goto -4 -> stmt 0? Wait: 4 + (-4) = 0; let's verify:
            //    In QcMachine: branch(4, -4) -> 4 + (-4) - 1 = -1; next iter +1 -> 0!
            stmt(QcOpcode::Goto, (-4i16) as u16 as usize, 0, 0),
            // 5: unreachable padding (avoid unused)
            stmt(QcOpcode::Goto, back_offset, 0, 0),
            // 6: C = A + B
            stmt(QcOpcode::AddV, 40, 43, 46),
            // 7: D = 2.0 * C
            stmt(QcOpcode::MulFV, 52, 46, 49),
            // 8: dot = A . D  = (1,2,3).(10,14,18) = 10 + 28 + 54 = 92
            stmt(QcOpcode::MulV, 40, 49, 53),
            // 9: sum = sum + dot (5050 + 92 = 5142)
            stmt(QcOpcode::AddF, 33, 53, 33),
            // 10: return sum
            stmt(QcOpcode::Return, 33, 0, 0),
        ];

        let functions = vec![QcFunction {
            index: 0,
            name: "main".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 28,
            parameter_sizes: vec![],
            builtin: None,
        }];

        // Execute on reference QcMachine.
        let mut slow = QcMachine::new(globals.clone(), functions.clone(), statements.clone());
        slow.execute(0, 0).expect("QcMachine execute");
        let slow_res = slow.get_float(1);

        // Execute on CompiledQcProgram / execute_fast_qc.
        let compiled = CompiledQcProgram::compile(&statements, &functions).expect("compile QC");
        let mut fast = FastQcState::new(globals);
        execute_fast_qc(&compiled, &mut fast, 0, 0, &mut |_, _| Ok(())).expect("fast QC execute");
        let fast_res = fast.get_float(1);

        assert_eq!(slow_res, 5142.0);
        assert_eq!(fast_res, slow_res);
        assert_eq!(fast.get_vector(46), [5.0, 7.0, 9.0]);
        assert_eq!(fast.get_vector(49), [10.0, 14.0, 18.0]);
        assert_eq!(fast.get_float(53), 92.0);
    }

    #[test]
    fn qc_fast_vm_calls_locals_entities_and_host_builtins() {
        // Function 0: unused placeholder
        // Function 1: caller() -> calls fn 2 with arg 21.0, calls builtin fn 3 with result, stores to entity field
        // Function 2: double(x) -> returns x + x (uses local slot 40)
        // Function 3: numbered builtin #7 -> adds 100.0 to arg0
        let mut globals = vec![0u32; 64];
        globals[28] = 2.0f32.to_bits(); // unused
        globals[30] = 21.0f32.to_bits(); // input arg
        globals[31] = 2u32; // fn index 2
        globals[32] = 3u32; // fn index 3 (builtin)
        globals[33] = 128u32; // entity ref (slot 1, stride 128)
        globals[34] = 0u32; // field offset 0
        globals[40] = 999.0f32.to_bits(); // sentinel value that must be saved/restored across fn 2

        let statements = vec![
            // fn 1 (stmts 0..=8):
            stmt(QcOpcode::StoreF, 30, 4, 0),    // arg0 = 21.0
            stmt(QcOpcode::Call1, 31, 0, 0),     // double(21.0) -> 42.0 in word 1
            stmt(QcOpcode::StoreF, 1, 4, 0),     // arg0 = 42.0
            stmt(QcOpcode::Call1, 32, 0, 0),     // builtin(42.0) -> 142.0 in word 1
            stmt(QcOpcode::Address, 33, 34, 35), // ptr = &ent[1].field0
            stmt(QcOpcode::StorePF, 1, 35, 0),   // *ptr = 142.0
            stmt(QcOpcode::LoadF, 33, 34, 36),   // word 36 = ent[1].field0
            stmt(QcOpcode::Return, 36, 0, 0),
            // fn 2 (stmts 8..=10): local param at word 40
            stmt(QcOpcode::AddF, 40, 40, 41),
            stmt(QcOpcode::Return, 41, 0, 0),
        ];

        let functions = vec![
            QcFunction {
                index: 0,
                name: "".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 28,
                parameter_sizes: vec![],
                builtin: None,
            },
            QcFunction {
                index: 1,
                name: "caller".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 28,
                parameter_sizes: vec![],
                builtin: None,
            },
            QcFunction {
                index: 2,
                name: "double".to_string(),
                first_statement: 8,
                local_words: 2,
                parameter_start: 40,
                parameter_sizes: vec![1],
                builtin: None,
            },
            QcFunction {
                index: 3,
                name: "add_hundred".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 28,
                parameter_sizes: vec![1],
                builtin: Some(QcBuiltinFn::Numbered(7)),
            },
        ];

        let layout = QcEntityLayout {
            stride_bytes: 128,
            variables_offset_bytes: 96,
            field_words: 8,
        };
        let entities = QcEntityMemory::new(layout, 8, 2).expect("entities");

        let compiled = CompiledQcProgram::compile(&statements, &functions).expect("compile");
        let mut state = FastQcState::new(globals);
        state.entities = Some(entities);

        let mut host_calls = Vec::new();
        execute_fast_qc(&compiled, &mut state, 1, 0, &mut |st, func| {
            host_calls.push((func.name.clone(), func.builtin));
            let v = st.arg_float(0);
            st.return_float(v + 100.0);
            Ok(())
        })
        .expect("fast qc call");

        assert_eq!(state.get_float(1), 142.0);
        // Saved local word 40 must be restored after fn 2 returns!
        assert_eq!(state.get_float(40), 999.0);
        assert_eq!(
            host_calls,
            vec![("add_hundred".to_string(), Some(QcBuiltinFn::Numbered(7)))]
        );
    }

    #[test]
    fn qvm_fast_vm_matches_qvm_module_arithmetic_loops_branches_and_syscalls() {
        // Program:
        // vmMain(n):
        //   sum = 0; i = 1;
        //   while (i <= n) { sum += i; i += 1; }
        //   return syscall_trap_5(sum) + helper(3);
        //
        // Local frame for vmMain: 16 bytes (local 0 = i at sp+0, local 4 = sum at sp+4,
        // arg0 of vmMain is at sp + 16 + 8 = sp + 24; outgoing OP_ARG at sp+8).
        //
        // Helper at instruction index 30:
        //   ENTER 8; LOCAL 16; LOAD4; CONST 7; MULI; LEAVE 8
        //
        // Let's assemble cleanly and count exact instruction indices:
        let mut ins: Vec<(u8, Option<i32>)> = vec![
            // 0: ENTER 16
            (QvmOpcode::Enter as u8, Some(16)),
            // 1..3: local[0] (i) = 1
            (QvmOpcode::Local as u8, Some(0)),
            (QvmOpcode::Const as u8, Some(1)),
            (QvmOpcode::Store4 as u8, None),
            // 4..6: local[4] (sum) = 0
            (QvmOpcode::Local as u8, Some(4)),
            (QvmOpcode::Const as u8, Some(0)),
            (QvmOpcode::Store4 as u8, None),
            // 7: loop_head: if (i > n) goto loop_end
            (QvmOpcode::Local as u8, Some(0)),
            (QvmOpcode::Load4 as u8, None),
            (QvmOpcode::Local as u8, Some(24)),
            (QvmOpcode::Load4 as u8, None),
        ];
        let branch_pos = ins.len(); // 11
        ins.push((QvmOpcode::Gti as u8, Some(0))); // patched below
                                                   // 12..17: sum = sum + i
        ins.push((QvmOpcode::Local as u8, Some(4)));
        ins.push((QvmOpcode::Local as u8, Some(4)));
        ins.push((QvmOpcode::Load4 as u8, None));
        ins.push((QvmOpcode::Local as u8, Some(0)));
        ins.push((QvmOpcode::Load4 as u8, None));
        ins.push((QvmOpcode::Add as u8, None));
        ins.push((QvmOpcode::Store4 as u8, None));
        // 19..24: i = i + 1
        ins.push((QvmOpcode::Local as u8, Some(0)));
        ins.push((QvmOpcode::Local as u8, Some(0)));
        ins.push((QvmOpcode::Load4 as u8, None));
        ins.push((QvmOpcode::Const as u8, Some(1)));
        ins.push((QvmOpcode::Add as u8, None));
        ins.push((QvmOpcode::Store4 as u8, None));
        // 25..26: jump back to 7
        ins.push((QvmOpcode::Const as u8, Some(7)));
        ins.push((QvmOpcode::Jump as u8, None));

        // loop_end:
        let loop_end = ins.len() as i32; // 27
        ins[branch_pos].1 = Some(loop_end);

        // Call syscall trap 5 (target = -1 - 5 = -6) with arg0 = sum:
        ins.push((QvmOpcode::Local as u8, Some(4)));
        ins.push((QvmOpcode::Load4 as u8, None));
        ins.push((QvmOpcode::Arg as u8, Some(8)));
        ins.push((QvmOpcode::Const as u8, Some(-6)));
        ins.push((QvmOpcode::Call as u8, None));
        // Stack now has syscall result. Call helper(3):
        ins.push((QvmOpcode::Const as u8, Some(3)));
        ins.push((QvmOpcode::Arg as u8, Some(8)));
        let call_helper_const = ins.len();
        ins.push((QvmOpcode::Const as u8, Some(0))); // patched below
        ins.push((QvmOpcode::Call as u8, None));
        // Add syscall result + helper result, leave:
        ins.push((QvmOpcode::Add as u8, None));
        ins.push((QvmOpcode::Leave as u8, Some(16)));

        // helper(x) -> x * 7:
        let helper_idx = ins.len() as i32;
        ins[call_helper_const].1 = Some(helper_idx);
        ins.push((QvmOpcode::Enter as u8, Some(8)));
        ins.push((QvmOpcode::Local as u8, Some(16))); // sp + 8 (frame) + 8 (arg0)
        ins.push((QvmOpcode::Load4 as u8, None));
        ins.push((QvmOpcode::Const as u8, Some(7)));
        ins.push((QvmOpcode::MulI as u8, None));
        ins.push((QvmOpcode::Leave as u8, Some(8)));

        let bytes = build_qvm_bytes(&ins, &[0u8; 64], 4096);

        // Reference execution via QvmModule:
        let mut module = QvmModule::load(
            "test.qvm".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &bytes,
            TestQvmHost::default(),
        )
        .expect("load QvmModule");
        let ref_result = module.call(&[10], 0).expect("QvmModule call");

        // Fast VM execution via CompiledQvmProgram:
        let compiled = CompiledQvmProgram::parse(&bytes).expect("compile QVM");
        let mut fast_state = FastQvmState::new_for_program(&compiled);
        let mut fast_traps = Vec::new();
        let fast_result = execute_fast_qvm(
            &compiled,
            &mut fast_state,
            0,
            &[10],
            &mut |trap, args, _| {
                let arg0 = args.first().copied().unwrap_or(0);
                fast_traps.push((trap, arg0));
                Ok(trap * 100 + arg0)
            },
        )
        .expect("execute_fast_qvm");

        // sum(1..=10) = 55; trap 5 -> 500 + 55 = 555; helper(3) = 21; total = 576
        assert_eq!(ref_result, 576);
        assert_eq!(fast_result, ref_result);
        assert_eq!(fast_traps, vec![(5, 55)]);
    }

    #[test]
    fn fast_vms_throughput_smoke() {
        // Run 50_000 iterations in a tight QVM loop and verify fast completion
        // and exact result.
        // vmMain(limit): acc = 0; while (limit > 0) { acc += 3; limit -= 1; } return acc;
        let ops = vec![
            FastQvmOp::Enter(8),
            // local[0] = 0 (acc)
            FastQvmOp::Local(0),
            FastQvmOp::Const(0),
            FastQvmOp::Store4,
            // 4: loop check: local[16] (arg0 = limit) <= 0 -> exit (19)
            FastQvmOp::Local(16),
            FastQvmOp::Load4,
            FastQvmOp::Const(0),
            FastQvmOp::Lei(20),
            // 8: acc += 3
            FastQvmOp::Local(0),
            FastQvmOp::Local(0),
            FastQvmOp::Load4,
            FastQvmOp::Const(3),
            FastQvmOp::Add,
            FastQvmOp::Store4,
            // 14: limit -= 1
            FastQvmOp::Local(16),
            FastQvmOp::Local(16),
            FastQvmOp::Load4,
            FastQvmOp::Const(1),
            FastQvmOp::Sub,
            FastQvmOp::Store4,
            // wait: need jump back! Let's fix exit index to 22.
            FastQvmOp::Const(4),
            FastQvmOp::Jump,
            // 22: return acc
            FastQvmOp::Local(0),
            FastQvmOp::Load4,
            FastQvmOp::Leave(8),
        ];
        let mut ops = ops;
        ops[7] = FastQvmOp::Lei(22);

        let program = CompiledQvmProgram::from_ops(ops, 4096).expect("program");
        let mut state = FastQvmState::new_for_program(&program);
        let iters = 50_000i32;
        let res = execute_fast_qvm(&program, &mut state, 0, &[iters], &mut |_, _, _| Ok(0))
            .expect("throughput loop");
        assert_eq!(res, iters * 3);
        assert!(state.instructions_executed > 900_000);
    }
}
