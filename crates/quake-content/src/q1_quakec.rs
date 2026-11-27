// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 QC damage kernels. Pure core of
//! `src/content/q1/quakec/armor-points.ts`, `damage-call.ts`,
//! `damage-scale.ts` (data-only qualification; the guest maps these
//! values onto live `QcProgram`/`QcMachine` types).

/// Damage roles.
pub const DAMAGE_ROLES: [&str; 4] = ["self", "inflictor", "attacker", "amount"];
/// Extra callback inputs.
pub const DAMAGE_INPUTS: [&str; 9] = [
    "self",
    "inflictor",
    "attacker",
    "amount",
    "knockback",
    "point",
    "direction",
    "normal",
    "time",
];
/// Parameter types.
pub const PARAM_TYPES: [&str; 5] = ["entity", "float", "vector", "string", "function"];
/// Armor items.
pub const ARMOR_ITEMS: [&str; 3] = ["q1:item_armor1", "q1:item_armor2", "q1:item_armorInv"];
/// Pinned armor absorption.
pub const PINNED_ABSORPTION: f64 = 0.8;
/// Pinned armor item.
pub const PINNED_ITEM: &str = "q1:item_armorInv";

/// Role valid.
pub fn role_valid(role: &str) -> bool {
    DAMAGE_ROLES.contains(&role)
}
/// Input valid.
pub fn input_valid(input: &str) -> bool {
    DAMAGE_INPUTS.contains(&input)
}
/// Param type valid.
pub fn param_valid(kind: &str) -> bool {
    PARAM_TYPES.contains(&kind)
}
/// Vector width: 3 else 1.
pub fn width_of(kind: &str) -> usize {
    if kind == "vector" {
        3
    } else {
        1
    }
}
/// Armor item valid.
pub fn armor_valid(item: &str) -> bool {
    ARMOR_ITEMS.contains(&item)
}
/// Role type: amount float else entity.
pub fn role_type(role: &str) -> &'static str {
    if role == "amount" {
        "float"
    } else {
        "entity"
    }
}

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::q1_quakec_stages as stages;

// ---- Damage scale (`damage-scale.ts`) ----
// `qcEmptyArmor` (`armor-points.ts`) is fully ported in
// `armor_points.rs`; the qualification below is data-only (the guest
// replays it against live `QcProgram`/`QcMachine` types).

/// `QcOpcode` ordinals (`compat/qc/program.ts`).
pub const OP_DONE: i64 = 0;
pub const OP_MUL_F: i64 = 1;
pub const OP_MUL_V: i64 = 2;
pub const OP_MUL_FV: i64 = 3;
pub const OP_MUL_VF: i64 = 4;
pub const OP_DIV_F: i64 = 5;
pub const OP_ADD_F: i64 = 6;
pub const OP_ADD_V: i64 = 7;
pub const OP_SUB_F: i64 = 8;
pub const OP_SUB_V: i64 = 9;
pub const OP_EQ_F: i64 = 10;
pub const OP_EQ_V: i64 = 11;
pub const OP_EQ_S: i64 = 12;
pub const OP_EQ_E: i64 = 13;
pub const OP_EQ_FN: i64 = 14;
pub const OP_NE_F: i64 = 15;
pub const OP_NE_V: i64 = 16;
pub const OP_NE_S: i64 = 17;
pub const OP_NE_E: i64 = 18;
pub const OP_NE_FN: i64 = 19;
pub const OP_LE: i64 = 20;
pub const OP_GE: i64 = 21;
pub const OP_LT: i64 = 22;
pub const OP_GT: i64 = 23;
pub const OP_LOAD_F: i64 = 24;
pub const OP_LOAD_V: i64 = 25;
pub const OP_LOAD_S: i64 = 26;
pub const OP_LOAD_ENT: i64 = 27;
pub const OP_LOAD_FLD: i64 = 28;
pub const OP_LOAD_FN: i64 = 29;
pub const OP_ADDRESS: i64 = 30;
pub const OP_STORE_F: i64 = 31;
pub const OP_STORE_V: i64 = 32;
pub const OP_STORE_S: i64 = 33;
pub const OP_STORE_ENT: i64 = 34;
pub const OP_STORE_FLD: i64 = 35;
pub const OP_STORE_FN: i64 = 36;
pub const OP_STORE_PF: i64 = 37;
pub const OP_STORE_PV: i64 = 38;
pub const OP_STORE_PS: i64 = 39;
pub const OP_STORE_PENT: i64 = 40;
pub const OP_STORE_PFLD: i64 = 41;
pub const OP_STORE_PF_N: i64 = 42;
pub const OP_RETURN: i64 = 43;
pub const OP_NOT_F: i64 = 44;
pub const OP_NOT_V: i64 = 45;
pub const OP_NOT_S: i64 = 46;
pub const OP_NOT_ENT: i64 = 47;
pub const OP_NOT_FN: i64 = 48;
pub const OP_IF: i64 = 49;
pub const OP_IF_NOT: i64 = 50;
pub const OP_CALL0: i64 = 51;
pub const OP_CALL8: i64 = 59;
pub const OP_STATE: i64 = 60;
pub const OP_GOTO: i64 = 61;
pub const OP_AND: i64 = 62;
pub const OP_OR: i64 = 63;
pub const OP_BIT_AND: i64 = 64;
pub const OP_BIT_OR: i64 = 65;

/// One QC statement (`QcStatement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QcDamageStatement {
    pub opcode: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// Word range `[first, first+count)` (`words` in the TS companion).
pub fn word_range(first: i64, count: i64) -> Vec<i64> {
    (0..count).map(|i| first + i).collect()
}

/// `qcStatementAccess` (`armor-stage.ts`): `(read, write)` words.
pub fn qc_statement_access(op: i64, a: i64, b: i64, c: i64) -> (Vec<i64>, Vec<i64>) {
    if op == OP_DONE || op == OP_RETURN {
        return (word_range(a, 3), vec![1, 2, 3]);
    }
    if op == OP_GOTO {
        return (Vec::new(), Vec::new());
    }
    if op == OP_IF || op == OP_IF_NOT {
        return (vec![a], Vec::new());
    }
    if (OP_CALL0..=OP_CALL8).contains(&op) {
        let mut read = vec![a];
        read.extend(word_range(4, (op - OP_CALL0) * 3));
        return (read, vec![1, 2, 3]);
    }
    if op == OP_STATE {
        return (vec![a, b], vec![]);
    }
    if (OP_STORE_F..=OP_STORE_FN).contains(&op) {
        let w = if op == OP_STORE_V { 3 } else { 1 };
        return (word_range(a, w), word_range(b, w));
    }
    if (OP_STORE_PF..=OP_STORE_PF_N).contains(&op) {
        let w = if op == OP_STORE_PV { 3 } else { 1 };
        let mut read = word_range(a, w);
        read.push(b);
        return (read, Vec::new());
    }
    if (OP_NOT_F..=OP_NOT_FN).contains(&op) {
        return (word_range(a, if op == OP_NOT_V { 3 } else { 1 }), vec![c]);
    }
    let vector_a = matches!(
        op,
        OP_MUL_V | OP_MUL_VF | OP_ADD_V | OP_SUB_V | OP_EQ_V | OP_NE_V
    );
    let vector_b = matches!(
        op,
        OP_MUL_V | OP_MUL_FV | OP_ADD_V | OP_SUB_V | OP_EQ_V | OP_NE_V
    );
    let vector_result = matches!(op, OP_MUL_FV | OP_MUL_VF | OP_ADD_V | OP_SUB_V | OP_LOAD_V);
    let mut read = word_range(a, if vector_a { 3 } else { 1 });
    read.extend(word_range(b, if vector_b { 3 } else { 1 }));
    (read, word_range(c, if vector_result { 3 } else { 1 }))
}

/// `Math.fround`.
pub fn fround(x: f64) -> f64 {
    (x as f32) as f64
}

/// Binary scalar opcodes of the scale region classifier (`binary`).
fn is_damage_binary(op: i64) -> bool {
    matches!(
        op,
        OP_ADD_F
            | OP_SUB_F
            | OP_MUL_F
            | OP_DIV_F
            | OP_EQ_F
            | OP_NE_F
            | OP_EQ_S
            | OP_NE_S
            | OP_LE
            | OP_GE
            | OP_LT
            | OP_GT
            | OP_AND
            | OP_OR
            | OP_BIT_AND
            | OP_BIT_OR
    )
}

/// One context global value of a `ModSourceCall` (`ModCallbackValue`).
#[derive(Clone, Debug, PartialEq)]
pub enum QcDamageContextValue {
    Input(String),
    Float(f64),
    Other(String),
}

/// One `ModSourceCall.globals` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct QcDamageContextEntry {
    pub name: String,
    pub value: QcDamageContextValue,
}

/// A damage-call role slot (`QcDamageRoleLocation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcDamageRoleLocation {
    Argument { index: i64, frame_word: i64 },
    Global { word: i64 },
}

/// The layout roles the qualification reads (`qcDamageCallLayout`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QcDamageRoles {
    pub amount: Vec<QcDamageRoleLocation>,
    pub attacker: Vec<QcDamageRoleLocation>,
}

/// One compiled function (`QcFunction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageFunction {
    pub index: i64,
    pub first_statement: i64,
    pub parameter_start: i64,
    pub local_words: i64,
    pub parameter_sizes: Vec<i64>,
    pub named_builtin: bool,
    pub name: String,
}

/// One global definition (`QcDefinition` subset; `kind` is the `QcValueType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageGlobal {
    pub offset: i64,
    pub name: String,
    pub kind: String,
}

/// The program view the qualification reads (`QcProgram` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageProgram {
    pub statements: Vec<QcDamageStatement>,
    pub functions: Vec<QcDamageFunction>,
    pub globals: Vec<QcDamageGlobal>,
    pub initial_globals: Vec<u8>,
    pub source: String,
}

/// One declared damage scale (`ModQcDamageScale`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageScaleDecl {
    pub kind: Option<String>,
    pub function: String,
    pub entry: i64,
    pub exit: i64,
    pub damage: i64,
    pub statements: Vec<QcDamageStatement>,
}

/// One scaling constant (`QcDamageScale.constants` entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QcDamageConstant {
    pub word: i64,
    pub bits: i32,
}

/// Qualified inline region (`QcInlineRegion`; `None` scope is `frame`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageRegion {
    pub function_index: i64,
    pub entry: i64,
    pub exit: i64,
    pub replaceable: bool,
    pub standalone_saved: i64,
    pub standalone_scope: Option<String>,
}

/// Qualified damage scale (`QcDamageScale`). The guest holds the full
/// `ModSourceCall`; the content side carries its function name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDamageScale {
    pub kind: String,
    pub region: QcDamageRegion,
    pub scratch: Vec<i64>,
    pub constants: Vec<QcDamageConstant>,
    pub call_function: String,
}

/// Abstract value in the region walk (`Value` in the TS companion).
#[derive(Clone, Debug, PartialEq)]
enum ScaleValue {
    Actor,
    Scalar {
        constant: Option<f64>,
        origins: Vec<i64>,
    },
    Scaled {
        operations: i64,
        identity: bool,
        powers_of_two: bool,
    },
}

impl ScaleValue {
    fn scalar() -> ScaleValue {
        ScaleValue::Scalar {
            constant: None,
            origins: Vec::new(),
        }
    }
    fn scaled_amount() -> ScaleValue {
        ScaleValue::Scaled {
            operations: 0,
            identity: true,
            powers_of_two: true,
        }
    }
    fn scaled_transform() -> ScaleValue {
        ScaleValue::Scaled {
            operations: 0,
            identity: false,
            powers_of_two: false,
        }
    }
    fn is_scaled(&self) -> bool {
        matches!(self, ScaleValue::Scaled { .. })
    }
}

fn scale_reject(program: &QcDamageProgram, reason: &str) -> String {
    format!(
        "{}: Unsupported QC damage scale: {}",
        program.source, reason
    )
}

fn statements_at(program: &QcDamageProgram, index: i64) -> Option<&QcDamageStatement> {
    if index < 0 {
        return None;
    }
    program.statements.get(index as usize)
}

/// `QcProgram.functionEnd`: first function start past `first_statement`.
pub fn qc_function_end(program: &QcDamageProgram, first_statement: i64) -> i64 {
    let mut starts: Vec<i64> = program
        .functions
        .iter()
        .map(|f| f.first_statement)
        .collect();
    starts.sort();
    starts.dedup();
    starts
        .iter()
        .copied()
        .find(|s| *s > first_statement)
        .unwrap_or(program.statements.len() as i64)
}

fn location_word(location: &QcDamageRoleLocation) -> i64 {
    match location {
        QcDamageRoleLocation::Argument { frame_word, .. } => *frame_word,
        QcDamageRoleLocation::Global { word } => *word,
    }
}

/// Frame word inside the initial-globals image (read/write bounds check).
fn word_in_image(program: &QcDamageProgram, word: i64) -> bool {
    let len = program.initial_globals.len() as i64;
    word >= stages::FIRST_FRAME_WORD && word <= (len - 4) / 4
}

fn initial_int(program: &QcDamageProgram, word: i64) -> i32 {
    let base = (word * 4) as usize;
    let b = &program.initial_globals[base..base + 4];
    i32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn initial_float(program: &QcDamageProgram, word: i64) -> f64 {
    let base = (word * 4) as usize;
    let b = &program.initial_globals[base..base + 4];
    f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64
}

fn initial_word_int(program: &QcDamageProgram, word: i64) -> Option<i32> {
    let len = program.initial_globals.len() as i64;
    if word < 0 || word > (len - 4) / 4 {
        return None;
    }
    Some(initial_int(program, word))
}

/// `merge` in the TS companion.
fn merge_value(
    left: &ScaleValue,
    right: &ScaleValue,
    kind: Option<&str>,
) -> Result<ScaleValue, &'static str> {
    let same_kind = matches!(
        (left, right),
        (ScaleValue::Actor, ScaleValue::Actor)
            | (ScaleValue::Scalar { .. }, ScaleValue::Scalar { .. })
            | (ScaleValue::Scaled { .. }, ScaleValue::Scaled { .. })
    );
    if !same_kind {
        if kind == Some("transform")
            && !matches!(left, ScaleValue::Actor)
            && !matches!(right, ScaleValue::Actor)
        {
            return Ok(ScaleValue::scaled_transform());
        }
        return Err("control flow replaces damage with an independent value");
    }
    match (left, right) {
        (ScaleValue::Actor, ScaleValue::Actor) => Ok(ScaleValue::Actor),
        (
            ScaleValue::Scalar {
                constant: lc,
                origins: lo,
            },
            ScaleValue::Scalar {
                constant: rc,
                origins: ro,
            },
        ) => {
            if lc == rc {
                let origins = if lo.is_empty() && ro.is_empty() {
                    Vec::new()
                } else {
                    let mut v = lo.clone();
                    v.extend(ro.iter().copied());
                    v
                };
                Ok(ScaleValue::Scalar {
                    constant: *lc,
                    origins,
                })
            } else {
                Ok(ScaleValue::scalar())
            }
        }
        (
            ScaleValue::Scaled {
                operations: lo,
                identity: li,
                powers_of_two: lp,
            },
            ScaleValue::Scaled {
                operations: ro,
                identity: ri,
                powers_of_two: rp,
            },
        ) => Ok(ScaleValue::Scaled {
            operations: (*lo).max(*ro),
            identity: *li && *ri,
            powers_of_two: *lp && *rp,
        }),
        _ => Err("inconsistent source value"),
    }
}

#[allow(clippy::too_many_arguments)]
fn read_value(
    program: &QcDamageProgram,
    values: &HashMap<i64, ScaleValue>,
    context: &HashMap<i64, Option<ScaleValue>>,
    prefix_writes: &HashSet<i64>,
    named: &HashSet<i64>,
    mutable: &HashSet<i64>,
    parameter_start: i64,
    local_words: i64,
    time_word: Option<i64>,
    word: i64,
) -> Result<ScaleValue, &'static str> {
    if let Some(v) = values.get(&word) {
        return Ok(v.clone());
    }
    if !word_in_image(program, word) {
        return Err("unavailable original word");
    }
    if (word >= parameter_start && word < parameter_start + local_words)
        || (!named.contains(&word) && mutable.contains(&word))
    {
        return Err("undeclared local or target/inflictor dependency");
    }
    if let Some(supplied) = context.get(&word) {
        match supplied {
            None => return Err("non-attacker declared entity context"),
            Some(v) => return Ok(v.clone()),
        }
    }
    if prefix_writes.contains(&word) {
        return Err("unexecuted source context assignment");
    }
    if time_word == Some(word) {
        return Err("current source time must be declared");
    }
    if program
        .globals
        .iter()
        .any(|g| g.offset == word && g.kind == "entity")
    {
        return Err("non-attacker entity context");
    }
    if mutable.contains(&word) {
        return Ok(ScaleValue::scalar());
    }
    Ok(ScaleValue::Scalar {
        constant: Some(initial_float(program, word)),
        origins: vec![word],
    })
}

#[allow(clippy::too_many_arguments)]
fn independent_value(
    program: &QcDamageProgram,
    values: &HashMap<i64, ScaleValue>,
    context: &HashMap<i64, Option<ScaleValue>>,
    prefix_writes: &HashSet<i64>,
    named: &HashSet<i64>,
    mutable: &HashSet<i64>,
    parameter_start: i64,
    local_words: i64,
    time_word: Option<i64>,
    word: i64,
) -> Result<ScaleValue, &'static str> {
    let v = read_value(
        program,
        values,
        context,
        prefix_writes,
        named,
        mutable,
        parameter_start,
        local_words,
        time_word,
        word,
    )?;
    if v.is_scaled() {
        Err("nonlinear damage-dependent predicate or address")
    } else {
        Ok(v)
    }
}

#[allow(clippy::too_many_arguments)]
fn write_value(
    program: &QcDamageProgram,
    values: &mut HashMap<i64, ScaleValue>,
    word: i64,
    value: ScaleValue,
    damage: i64,
    kind: Option<&str>,
    parameter_start: i64,
    parameter_end: i64,
    local_words: i64,
    named: &HashSet<i64>,
    scratch: &mut Vec<i64>,
    scratch_seen: &mut HashSet<i64>,
) -> Result<(), &'static str> {
    if !word_in_image(program, word)
        || (word != damage
            && ((word >= parameter_start && word < parameter_end)
                || (named.contains(&word)
                    && !(word >= parameter_end && word < parameter_start + local_words))))
    {
        return Err("source write outside private frame");
    }
    if word == damage
        && (matches!(value, ScaleValue::Actor) || (kind != Some("transform") && !value.is_scaled()))
    {
        return Err("damage overwritten by independent value");
    }
    if !scratch_seen.contains(&word) {
        scratch_seen.insert(word);
        scratch.push(word);
    }
    values.insert(word, value);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scale_edge(
    from: i64,
    to: i64,
    values: &HashMap<i64, ScaleValue>,
    pending: &mut BTreeMap<i64, HashMap<i64, ScaleValue>>,
    entry: i64,
    exit: i64,
    kind: Option<&str>,
) -> Result<(), &'static str> {
    if to <= from || to < entry || to > exit {
        return Err("escaping or backward branch");
    }
    if let Some(previous) = pending.remove(&to) {
        let mut merged = HashMap::new();
        for (word, value) in &previous {
            if let Some(next) = values.get(word) {
                merged.insert(*word, merge_value(value, next, kind)?);
            }
        }
        pending.insert(to, merged);
    } else {
        pending.insert(to, values.clone());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn join_edge(
    program: &QcDamageProgram,
    from: i64,
    to: i64,
    values: &HashMap<i64, ScaleValue>,
    pending: &mut BTreeMap<i64, HashMap<i64, ScaleValue>>,
    entry: i64,
    exit: i64,
    kind: Option<&str>,
) -> Result<(), String> {
    scale_edge(from, to, values, pending, entry, exit, kind).map_err(|r| scale_reject(program, r))
}

/// `qcDamageScale` (`damage-scale.ts`): qualify the pure attacker damage
/// policy and its suppression boundary. `call_function` and `context`
/// are the `ModSourceCall` function and globals; `roles` is the
/// `qcDamageCallLayout` result. Returns `Ok(None)` for a `None` decl.
pub fn qc_damage_scale(
    program: &QcDamageProgram,
    call_function: &str,
    context: &[QcDamageContextEntry],
    roles: &QcDamageRoles,
    decl: Option<&QcDamageScaleDecl>,
) -> Result<Option<QcDamageScale>, String> {
    let Some(source) = decl else { return Ok(None) };
    let Some(fn_def) = program
        .functions
        .iter()
        .find(|f| f.name == source.function && f.index != 0)
    else {
        return Err(format!(
            "{}: missing function {}",
            program.source, source.function
        ));
    };
    let end = qc_function_end(program, fn_def.first_statement);
    let source_kind: Option<&str> = source.kind.as_deref();
    let kind: &str = source_kind.unwrap_or("multiplier");
    if source.function != call_function
        || fn_def.first_statement <= 0
        || fn_def.named_builtin
        || source.entry < fn_def.first_statement
        || source.exit <= source.entry
        || source.exit >= end
    {
        return Err(scale_reject(program, "original damage region bounds"));
    }
    if roles.amount.len() != 1 {
        return Err(scale_reject(
            program,
            "scale result requires one original float input",
        ));
    }
    let damage = location_word(&roles.amount[0]);
    let parameter_end = fn_def.parameter_start + fn_def.parameter_sizes.iter().sum::<i64>();
    if source.damage != damage || fn_def.local_words < parameter_end - fn_def.parameter_start {
        return Err(scale_reject(program, "original damage parameter"));
    }
    let mut context_map: HashMap<i64, Option<ScaleValue>> = HashMap::new();
    for entry in context {
        let Some(def) = program.globals.iter().find(|g| g.name == entry.name) else {
            return Err(scale_reject(program, "missing declared context global"));
        };
        match &entry.value {
            QcDamageContextValue::Input(name) if name == "attacker" => {
                context_map.insert(def.offset, Some(ScaleValue::Actor));
            }
            QcDamageContextValue::Input(name) if name == "amount" => {
                context_map.insert(def.offset, Some(ScaleValue::scaled_amount()));
            }
            QcDamageContextValue::Input(name) if name == "time" => {
                context_map.insert(def.offset, Some(ScaleValue::scalar()));
            }
            QcDamageContextValue::Input(_) => {
                context_map.insert(def.offset, None);
            }
            QcDamageContextValue::Float(v) => {
                context_map.insert(
                    def.offset,
                    Some(ScaleValue::Scalar {
                        constant: Some(fround(*v)),
                        origins: Vec::new(),
                    }),
                );
            }
            QcDamageContextValue::Other(_) => {
                for word in word_range(def.offset, if def.kind == "vector" { 3 } else { 1 }) {
                    context_map.insert(word, Some(ScaleValue::scalar()));
                }
            }
        }
    }
    let mut prefix_writes: HashSet<i64> = HashSet::new();
    let amount_inputs: HashSet<i64> = {
        let mut s: HashSet<i64> = context_map
            .iter()
            .filter_map(|(w, v)| v.as_ref().filter(|v| v.is_scaled()).map(|_| *w))
            .collect();
        s.insert(damage);
        s
    };
    for idx in fn_def.first_statement..source.entry {
        let Some(st) = statements_at(program, idx) else {
            continue;
        };
        let (read, write) = qc_statement_access(st.opcode, st.a, st.b, st.c);
        if read.iter().any(|w| amount_inputs.contains(w)) {
            return Err(scale_reject(
                program,
                "damage-dependent policy precedes the scaling region",
            ));
        }
        if (st.opcode >= OP_STORE_PF && st.opcode <= OP_STORE_PF_N)
            || (st.opcode >= OP_CALL0 && st.opcode <= OP_CALL8)
            || st.opcode == OP_STATE
        {
            return Err(scale_reject(
                program,
                "source side effects precede the scale query",
            ));
        }
        if !(st.opcode >= OP_STORE_F && st.opcode <= OP_STORE_FN && st.a == st.b) {
            for w in write {
                prefix_writes.insert(w);
            }
        }
    }
    if prefix_writes.contains(&damage)
        || roles
            .attacker
            .iter()
            .any(|loc| prefix_writes.contains(&location_word(loc)))
    {
        return Err(scale_reject(
            program,
            "source changes scale arguments before the region",
        ));
    }
    if source.statements.len() as i64 != source.exit - source.entry + 1 {
        return Err(scale_reject(program, "incomplete original instructions"));
    }
    for (off, expected) in source.statements.iter().enumerate() {
        let Some(actual) = statements_at(program, source.entry + off as i64) else {
            return Err(scale_reject(program, "instructions differ from artifact"));
        };
        if actual.opcode != expected.opcode
            || actual.a != expected.a
            || actual.b != expected.b
            || actual.c != expected.c
        {
            return Err(scale_reject(program, "instructions differ from artifact"));
        }
    }
    let named: HashSet<i64> = program
        .globals
        .iter()
        .filter(|g| !g.name.is_empty())
        .flat_map(|g| word_range(g.offset, if g.kind == "vector" { 3 } else { 1 }))
        .collect();
    let mut mutable: HashSet<i64> = HashSet::new();
    for st in &program.statements {
        for w in qc_statement_access(st.opcode, st.a, st.b, st.c).1 {
            mutable.insert(w);
        }
    }
    let mut scratch: Vec<i64> = Vec::new();
    let mut scratch_seen: HashSet<i64> = HashSet::new();
    let mut constants: Vec<i64> = Vec::new();
    let mut constants_seen: HashSet<i64> = HashSet::new();
    let mut initial: HashMap<i64, ScaleValue> = HashMap::new();
    initial.insert(damage, ScaleValue::scaled_amount());
    for loc in &roles.attacker {
        if let QcDamageRoleLocation::Argument { frame_word, .. } = loc {
            initial.insert(*frame_word, ScaleValue::Actor);
        }
    }
    let mut pending: BTreeMap<i64, HashMap<i64, ScaleValue>> = BTreeMap::new();
    pending.insert(source.entry, initial);
    let time_word = program
        .globals
        .iter()
        .find(|g| g.name == "time")
        .map(|g| g.offset);
    let mut joined = false;
    let mut multiplied = false;
    while !pending.is_empty() {
        let pc = *pending.keys().next().expect("pending checked non-empty");
        let mut values = pending.remove(&pc).unwrap_or_default();
        if pc == source.exit {
            let Some(result) = values.get(&damage) else {
                return Err(scale_reject(program, "join does not retain scalar damage"));
            };
            if matches!(result, ScaleValue::Actor)
                || (source_kind != Some("transform") && !result.is_scaled())
            {
                return Err(scale_reject(program, "join does not retain scalar damage"));
            }
            if source_kind == Some("identity")
                && !matches!(result, ScaleValue::Scaled { identity: true, .. })
            {
                return Err(scale_reject(
                    program,
                    "identity region changes its original damage input",
                ));
            }
            joined = true;
            continue;
        }
        let Some(statement) = statements_at(program, pc) else {
            return Err(scale_reject(program, "missing source instruction"));
        };
        let (opcode, a, b, c) = (statement.opcode, statement.a, statement.b, statement.c);
        if opcode == OP_IF || opcode == OP_IF_NOT {
            let _ = if source_kind == Some("transform") {
                read_value(
                    program,
                    &values,
                    &context_map,
                    &prefix_writes,
                    &named,
                    &mutable,
                    fn_def.parameter_start,
                    fn_def.local_words,
                    time_word,
                    a,
                )
                .map_err(|r| scale_reject(program, r))?
            } else {
                independent_value(
                    program,
                    &values,
                    &context_map,
                    &prefix_writes,
                    &named,
                    &mutable,
                    fn_def.parameter_start,
                    fn_def.local_words,
                    time_word,
                    a,
                )
                .map_err(|r| scale_reject(program, r))?
            };
            join_edge(
                program,
                pc,
                pc + stages::signed_qc_branch(b),
                &values,
                &mut pending,
                source.entry,
                source.exit,
                source_kind,
            )?;
            join_edge(
                program,
                pc,
                pc + 1,
                &values,
                &mut pending,
                source.entry,
                source.exit,
                source_kind,
            )?;
        } else if opcode == OP_GOTO {
            join_edge(
                program,
                pc,
                pc + stages::signed_qc_branch(a),
                &values,
                &mut pending,
                source.entry,
                source.exit,
                source_kind,
            )?;
            continue;
        } else {
            macro_rules! read_here {
                ($w:expr) => {{
                    read_value(
                        program,
                        &values,
                        &context_map,
                        &prefix_writes,
                        &named,
                        &mutable,
                        fn_def.parameter_start,
                        fn_def.local_words,
                        time_word,
                        $w,
                    )
                    .map_err(|r| scale_reject(program, r))?
                }};
            }
            macro_rules! independent_here {
                ($w:expr) => {{
                    independent_value(
                        program,
                        &values,
                        &context_map,
                        &prefix_writes,
                        &named,
                        &mutable,
                        fn_def.parameter_start,
                        fn_def.local_words,
                        time_word,
                        $w,
                    )
                    .map_err(|r| scale_reject(program, r))?
                }};
            }
            macro_rules! write_here {
                ($w:expr, $v:expr) => {{
                    write_value(
                        program,
                        &mut values,
                        $w,
                        $v,
                        damage,
                        source_kind,
                        fn_def.parameter_start,
                        parameter_end,
                        fn_def.local_words,
                        &named,
                        &mut scratch,
                        &mut scratch_seen,
                    )
                    .map_err(|r| scale_reject(program, r))?
                }};
            }
            if opcode == OP_LOAD_F || opcode == OP_LOAD_S {
                let av = read_here!(a);
                if !matches!(av, ScaleValue::Actor) {
                    return Err(scale_reject(
                        program,
                        "entity reads must belong to the original attacker",
                    ));
                }
                let _ = independent_here!(b);
                write_here!(c, ScaleValue::scalar());
            } else if opcode == OP_STORE_F || opcode == OP_STORE_ENT || opcode == OP_STORE_S {
                let v = read_here!(a);
                write_here!(b, v);
            } else if opcode == OP_NOT_F || opcode == OP_NOT_S || opcode == OP_NOT_ENT {
                let v = if source_kind == Some("transform") {
                    read_here!(a)
                } else {
                    independent_here!(a)
                };
                let out = match v {
                    ScaleValue::Scaled {
                        operations,
                        powers_of_two,
                        ..
                    } => ScaleValue::Scaled {
                        operations,
                        identity: false,
                        powers_of_two,
                    },
                    _ => ScaleValue::scalar(),
                };
                write_here!(c, out);
            } else if is_damage_binary(opcode) {
                let left = read_here!(a);
                let right = read_here!(b);
                if source_kind == Some("transform") {
                    if matches!(left, ScaleValue::Actor) || matches!(right, ScaleValue::Actor) {
                        return Err(scale_reject(
                            program,
                            "damage arithmetic cannot consume entity references",
                        ));
                    }
                    let out = if left.is_scaled() || right.is_scaled() {
                        ScaleValue::scaled_transform()
                    } else {
                        ScaleValue::scalar()
                    };
                    write_here!(c, out);
                } else if !left.is_scaled() && !right.is_scaled() {
                    write_here!(c, ScaleValue::scalar());
                } else {
                    let (scaled, factor) = if matches!(left, ScaleValue::Scaled { .. }) {
                        (&left, &right)
                    } else {
                        (&right, &left)
                    };
                    let (factor_constant, factor_origins) = match factor {
                        ScaleValue::Scalar { constant, origins } => (*constant, origins),
                        _ => {
                            return Err(scale_reject(
                                program,
                                "nonmultiplicative damage transformation",
                            ));
                        }
                    };
                    if opcode != OP_MUL_F && opcode != OP_DIV_F {
                        return Err(scale_reject(
                            program,
                            "nonmultiplicative damage transformation",
                        ));
                    }
                    if opcode == OP_DIV_F && !matches!(left, ScaleValue::Scaled { .. }) {
                        return Err(scale_reject(
                            program,
                            "nonmultiplicative damage transformation",
                        ));
                    }
                    let power = factor_constant
                        .map(stages::is_power_of_two)
                        .unwrap_or(false);
                    if opcode == OP_DIV_F && !power {
                        return Err(scale_reject(
                            program,
                            "division requires an exactly representable reciprocal",
                        ));
                    }
                    if power {
                        for w in factor_origins {
                            if !constants_seen.contains(w) {
                                constants_seen.insert(*w);
                                constants.push(*w);
                            }
                        }
                    }
                    let increasing = power
                        && factor_constant
                            .map(|cf| {
                                if opcode == OP_DIV_F {
                                    cf <= 1.0
                                } else {
                                    cf >= 1.0
                                }
                            })
                            .unwrap_or(false);
                    let (s_ops, s_id, s_pow) = match scaled {
                        ScaleValue::Scaled {
                            operations,
                            identity,
                            powers_of_two,
                        } => (*operations, *identity, *powers_of_two),
                        _ => {
                            return Err(scale_reject(
                                program,
                                "nonmultiplicative damage transformation",
                            ));
                        }
                    };
                    if s_ops > 0 && !(s_pow && increasing) {
                        return Err(scale_reject(
                            program,
                            "multiple rounded scales cannot be represented by one factor",
                        ));
                    }
                    multiplied = true;
                    write_here!(
                        c,
                        ScaleValue::Scaled {
                            operations: s_ops + 1,
                            identity: s_id && factor_constant == Some(1.0),
                            powers_of_two: s_pow && increasing,
                        }
                    );
                }
            } else {
                return Err(scale_reject(
                    program,
                    "region must contain only source reads and scalar frame operations",
                ));
            }
            join_edge(
                program,
                pc,
                pc + 1,
                &values,
                &mut pending,
                source.entry,
                source.exit,
                source_kind,
            )?;
        }
    }
    if !joined
        || (source_kind != Some("identity") && source_kind != Some("transform") && !multiplied)
    {
        return Err(scale_reject(
            program,
            "region has no original multiplicative result",
        ));
    }
    for pc in fn_def.first_statement..end {
        if pc >= source.entry && pc < source.exit {
            continue;
        }
        let Some(statement) = statements_at(program, pc) else {
            continue;
        };
        let destination = if statement.opcode == OP_GOTO {
            pc + stages::signed_qc_branch(statement.a)
        } else if statement.opcode == OP_IF || statement.opcode == OP_IF_NOT {
            pc + stages::signed_qc_branch(statement.b)
        } else {
            -1
        };
        if destination > source.entry && destination < source.exit {
            return Err(scale_reject(program, "incoming interior branch"));
        }
        if pc < source.entry && destination >= source.exit {
            return Err(scale_reject(
                program,
                "source path bypasses scaling before continuing damage",
            ));
        }
        if pc >= source.exit && destination >= fn_def.first_statement && destination <= source.entry
        {
            return Err(scale_reject(program, "source path repeats scaling"));
        }
    }
    let private_writes: Vec<i64> = scratch.iter().copied().filter(|w| *w != damage).collect();
    if !qc_region_private_writes_are_dead(program, source.exit, end, &private_writes) {
        return Err(scale_reject(
            program,
            "private scale outputs remain live after suppression",
        ));
    }
    Ok(Some(QcDamageScale {
        kind: kind.to_string(),
        region: QcDamageRegion {
            function_index: fn_def.index,
            entry: source.entry,
            exit: source.exit,
            replaceable: true,
            standalone_saved: damage,
            standalone_scope: match &roles.amount[0] {
                QcDamageRoleLocation::Argument { .. } => None,
                QcDamageRoleLocation::Global { .. } => Some("global".to_string()),
            },
        },
        scratch,
        constants: constants
            .iter()
            .map(|w| QcDamageConstant {
                word: *w,
                bits: initial_int(program, *w),
            })
            .collect(),
        call_function: call_function.to_string(),
    }))
}

/// All statement write words (`mutable` input for callee analysis).
fn written_words(program: &QcDamageProgram) -> HashSet<i64> {
    let mut written = HashSet::new();
    for st in &program.statements {
        for w in qc_statement_access(st.opcode, st.a, st.b, st.c).1 {
            written.insert(w);
        }
    }
    written
}

/// `constantCallee` (`armor-stage.ts`): unwrap a call destination.
fn constant_callee(
    program: &QcDamageProgram,
    statement: &QcDamageStatement,
    written: &HashSet<i64>,
) -> Option<usize> {
    if written.contains(&statement.a) {
        return None;
    }
    let index = initial_word_int(program, statement.a)? as usize;
    let f = program.functions.get(index)?;
    if program
        .globals
        .iter()
        .find(|g| g.name == f.name)
        .map(|g| g.offset)
        != Some(statement.a)
    {
        return None;
    }
    Some(index)
}

/// `sourceAccess` (`armor-stage.ts`).
fn source_access(
    program: &QcDamageProgram,
    statement: &QcDamageStatement,
    written: &HashSet<i64>,
) -> (Vec<i64>, Vec<i64>) {
    let base = qc_statement_access(statement.opcode, statement.a, statement.b, statement.c);
    if statement.opcode < OP_CALL0 || statement.opcode > OP_CALL8 {
        return base;
    }
    let Some(idx) = constant_callee(program, statement, written) else {
        return base;
    };
    let f = &program.functions[idx];
    if f.parameter_sizes.len() as i64 != statement.opcode - OP_CALL0 {
        return base;
    }
    let mut read = vec![statement.a];
    for (i, size) in f.parameter_sizes.iter().enumerate() {
        read.extend(word_range(4 + i as i64 * 3, *size));
    }
    (read, base.1)
}

struct FlowItem {
    index: i64,
    remaining: HashSet<i64>,
    limit: i64,
    called: bool,
    local_start: i64,
    local_end: i64,
}

/// `safeFlow` (`armor-stage.ts`).
fn safe_flow(
    program: &QcDamageProgram,
    start: i64,
    limit: i64,
    dirty: HashSet<i64>,
    output: Option<i64>,
) -> bool {
    let written = written_words(program);
    let mut ends: HashMap<i64, i64> = HashMap::new();
    let mut entered: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut seen: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut pending: Vec<FlowItem> = vec![FlowItem {
        index: start,
        remaining: dirty,
        limit,
        called: false,
        local_start: 0,
        local_end: 0,
    }];
    while let Some(current) = pending.pop() {
        let FlowItem {
            index,
            remaining,
            limit,
            called,
            local_start,
            local_end,
        } = current;
        if remaining.is_empty() {
            continue;
        }
        if !called && index == limit && output.is_some() {
            if let Some(out) = output {
                if remaining.contains(&out) {
                    return false;
                }
            }
            continue;
        }
        if index < 0 || index >= limit {
            return false;
        }
        let key = index * 2 + i64::from(called);
        if let Some(previous) = seen.get(&key) {
            if remaining.iter().all(|w| previous.contains(w)) {
                continue;
            }
            let mut merged = previous.clone();
            merged.extend(remaining.iter().copied());
            seen.insert(key, merged);
        } else {
            seen.insert(key, remaining.clone());
        }
        let Some(statement) = statements_at(program, index) else {
            return false;
        };
        let (read, write) = source_access(program, statement, &written);
        let tainted = read.iter().any(|w| remaining.contains(w));
        let is_call = statement.opcode >= OP_CALL0 && statement.opcode <= OP_CALL8;
        if tainted
            && ((called
                && write.iter().any(|w| {
                    *w >= stages::FIRST_FRAME_WORD && (*w < local_start || *w >= local_end)
                }))
                || write.is_empty()
                || statement.opcode == OP_RETURN
                || statement.opcode == OP_DONE
                || is_call)
        {
            return false;
        }
        if is_call && remaining.iter().any(|w| *w >= stages::FIRST_FRAME_WORD) {
            let callee = constant_callee(program, statement, &written);
            let candidates: Vec<usize> = match callee {
                Some(i) => vec![i],
                None => (0..program.functions.len()).collect(),
            };
            for idx in candidates {
                let callee_fn = &program.functions[idx];
                if callee_fn.first_statement <= 0 || callee_fn.named_builtin {
                    continue;
                }
                let parameter_end =
                    callee_fn.parameter_start + callee_fn.parameter_sizes.iter().sum::<i64>();
                let incoming: HashSet<i64> = remaining
                    .iter()
                    .copied()
                    .filter(|w| *w < callee_fn.parameter_start || *w >= parameter_end)
                    .collect();
                if let Some(previous) = entered.get(&callee_fn.index) {
                    if incoming.iter().all(|w| previous.contains(w)) {
                        continue;
                    }
                    let mut merged = previous.clone();
                    merged.extend(incoming.iter().copied());
                    entered.insert(callee_fn.index, merged);
                } else {
                    entered.insert(callee_fn.index, incoming.clone());
                }
                let callee_limit = *ends
                    .entry(callee_fn.first_statement)
                    .or_insert_with(|| qc_function_end(program, callee_fn.first_statement));
                pending.push(FlowItem {
                    index: callee_fn.first_statement,
                    remaining: incoming,
                    limit: callee_limit,
                    called: true,
                    local_start: callee_fn.parameter_start,
                    local_end: callee_fn.parameter_start + callee_fn.local_words,
                });
            }
        }
        let mut next: HashSet<i64> = remaining
            .iter()
            .copied()
            .filter(|w| !write.contains(w))
            .collect();
        if statement.opcode >= OP_STORE_F && statement.opcode <= OP_STORE_FN {
            for offset in 0..write.len() as i64 {
                if remaining.contains(&(statement.a + offset)) {
                    next.insert(statement.b + offset);
                }
            }
        } else if tainted {
            for w in &write {
                next.insert(*w);
            }
        }
        if statement.opcode == OP_RETURN || statement.opcode == OP_DONE {
            continue;
        }
        let successors: Vec<i64> = if statement.opcode == OP_GOTO {
            vec![index + stages::signed_qc_branch(statement.a)]
        } else if statement.opcode == OP_IF || statement.opcode == OP_IF_NOT {
            vec![index + 1, index + stages::signed_qc_branch(statement.b)]
        } else {
            vec![index + 1]
        };
        for s in successors {
            pending.push(FlowItem {
                index: s,
                remaining: next.clone(),
                limit,
                called,
                local_start,
                local_end,
            });
        }
    }
    true
}

/// `qcRegionPrivateWritesAreDead` (`armor-stage.ts`).
pub fn qc_region_private_writes_are_dead(
    program: &QcDamageProgram,
    start: i64,
    end: i64,
    writes: &[i64],
) -> bool {
    safe_flow(program, start, end, writes.iter().copied().collect(), None)
}

/// `evaluateQcDamageScale` gate (`damage-scale.ts`): a transform cannot
/// be queried as a multiplier. The guest executes the qualified region.
pub fn evaluate_qc_damage_scale(scale: &QcDamageScale) -> Result<(), String> {
    if scale.kind == "transform" {
        Err("Original QC amount transform cannot be queried as a multiplier".to_string())
    } else {
        Ok(())
    }
}

/// `evaluateQcDamageAmount` pure gates (`damage-scale.ts`): scaling
/// constants unchanged, result finite and nonnegative.
///
/// `current_bits` is the live `(word, bits)` image the guest holds.
pub fn evaluate_qc_damage_amount(
    scale: &QcDamageScale,
    current_bits: &[(i64, i32)],
    result: f64,
) -> Result<f64, String> {
    for c in &scale.constants {
        let current = current_bits
            .iter()
            .find(|(w, _)| *w == c.word)
            .map(|(_, b)| *b);
        if current != Some(c.bits) {
            return Err("Original QC scaling constant changed after qualification".to_string());
        }
    }
    if !stages::damage_amount_valid(result) {
        return Err("Original QC damage amount is not finite and nonnegative".to_string());
    }
    Ok(result)
}
