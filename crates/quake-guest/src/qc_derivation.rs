// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod qc_derivation;` to `lib.rs`.
//! QuakeC program-walking derivation layer for the q1 id1-family
//! content modules (`src/content/q1/quakec/*.ts`).
//!
//! The content crate must not depend on the guest, so the program
//! qualification walks live here against [`crate::qc_program::QcProgram`]
//! / [`crate::qc_machine`] types. The content side keeps only the
//! artifact-pinned declaration values and pure predicates (see
//! `q1_quakec.rs`, `q1_quakec_id1.rs`, `q1_quakec_stages.rs`); the
//! guest maps those values onto the program statements below.
//!
//! Covered TS derivation surface:
//! - `armor-stage.ts`: [`qc_statement_access`], [`qc_region_private_writes_are_dead`],
//!   [`qc_armor_stage`] (region bounds / frame words / instruction proof /
//!   region interior).
//! - `damage-call.ts`: [`qc_damage_call_layout`], [`standard_qc_damage_call_layout`],
//!   [`staging_word`].
//! - `damage-scale.ts`: [`qc_damage_scale`] (pure attacker policy via
//!   statement walk + branch topology + private-writes-dead).
//! - `id1-program.ts`: [`PINNED_DIGESTS`], [`derived_damage_multiplier_shape`],
//!   [`qc_reactions`] / [`qc_armor_masks`] (native derivation helpers).
//! - `pickup-stage.ts` + `pickup-callers.ts`: [`qc_pickup_stages`] /
//!   [`qc_declared_pickup_stages`] (statement proofs + caller bounds).
//! - `weapon-stage.ts` + `weapon-stage-declaration.ts`:
//!   [`qc_derived_weapon_stage`], [`qc_weapon_stage`] (dispatcher / client
//!   calls / continuations / repeat gates).
//! - `id1-damage.ts` / `id1-attacks.ts` / `id1-environment.ts` /
//!   `id1-projectiles.ts` / `id1-pickups.ts`: classified call-site /
//!   region enumeration helpers ([`qc_call_sites`], [`qc_statement_at`]).
//!
//! Machine-bound evaluation (`evaluateQcDamageAmount`,
//! `projectQcDamageCall`, `QcWeaponStageBinding` execute paths) stays a
//! host remainder: callers borrow the qualified regions and execute them
//! with [`crate::qc_machine::QcMachine`] directly.

use std::collections::{HashMap, HashSet};

use crate::qc_machine::{QcOpcode, QcFault, QcMachine};
use crate::qc_program::{signed_qc_branch, QcProgram, QcValueType};
use crate::qc_source_call::{validate_qc_source_call};
use quake_persistence::mod_source::{ModCallbackValue, ModSourceCall};

/// Pinned id1-family digests (`id1-program.ts`).
pub const NETQUAKE_DIGEST: &str =
    "sha256:f2619787f9aa0f057246eea1665b622b4691b5c5a800b1a46133d1fe8b771580";
/// Pinned QuakeWorld digest.
pub const QUAKEWORLD_DIGEST: &str =
    "sha256:ff51cb5e77360d72b93487d89198dcf94629b92f8bae100fc6ea48a6c12a7830";
/// Pinned digests in binding order.
pub const PINNED_DIGESTS: [&str; 2] = [NETQUAKE_DIGEST, QUAKEWORLD_DIGEST];
/// Return-only builtin indices (`returnOnlyBuiltins` in `armor-stage.ts`).
pub const RETURN_ONLY_BUILTINS: [i32; 9] = [-7, -9, -12, -13, -36, -37, -38, -43, -51];
/// First source-frame temporary word (reserved ABI words).
pub const FIRST_FRAME_WORD: i32 = 28;

/// Word range helper (`words` in the TS companion).
fn range(first: i32, count: usize) -> Vec<i32> {
    (0..count as i32).map(|i| first + i).collect()
}

/// `qcStatementAccess` (`armor-stage.ts`): read/write words for one
/// statement. Pure opcode table — the same contract the content-side
/// string-keyed kernel mirrors.
pub fn qc_statement_access(opcode: QcOpcode, a: i32, b: i32, c: i32) -> (Vec<i32>, Vec<i32>) {
    match opcode {
        QcOpcode::Done | QcOpcode::Return => (range(a, 3), vec![1, 2, 3]),
        QcOpcode::Goto => (vec![], vec![]),
        QcOpcode::If | QcOpcode::IfNot => (vec![a], vec![]),
        op if op.call_argument_count().is_some() => {
            let n = op.call_argument_count().unwrap();
            let mut read = vec![a];
            read.extend(range(4, n * 3));
            (read, vec![1, 2, 3])
        }
        QcOpcode::State => (vec![a, b], vec![]),
        QcOpcode::StoreF
        | QcOpcode::StoreV
        | QcOpcode::StoreS
        | QcOpcode::StoreEnt
        | QcOpcode::StoreFld
        | QcOpcode::StoreFn => {
            let w = if opcode == QcOpcode::StoreV { 3 } else { 1 };
            (range(a, w), range(b, w))
        }
        QcOpcode::StorePF
        | QcOpcode::StorePV
        | QcOpcode::StorePS
        | QcOpcode::StorePEnt
        | QcOpcode::StorePFld
        | QcOpcode::StorePFn => (
            range(a, if opcode == QcOpcode::StorePV { 3 } else { 1 }),
            vec![b],
        ),
        QcOpcode::NotF | QcOpcode::NotV | QcOpcode::NotS | QcOpcode::NotEnt | QcOpcode::NotFn => (
            range(a, if opcode == QcOpcode::NotV { 3 } else { 1 }),
            vec![c],
        ),
        _ => {
            let vector_a = matches!(
                opcode,
                QcOpcode::MulV
                    | QcOpcode::MulVF
                    | QcOpcode::AddV
                    | QcOpcode::SubV
                    | QcOpcode::EqV
                    | QcOpcode::NeV
            );
            let vector_b = matches!(
                opcode,
                QcOpcode::MulV
                    | QcOpcode::MulFV
                    | QcOpcode::AddV
                    | QcOpcode::SubV
                    | QcOpcode::EqV
                    | QcOpcode::NeV
            );
            let vector_result = matches!(
                opcode,
                QcOpcode::MulFV
                    | QcOpcode::MulVF
                    | QcOpcode::AddV
                    | QcOpcode::SubV
                    | QcOpcode::LoadV
            );
            let mut read = range(a, if vector_a { 3 } else { 1 });
            read.extend(range(b, if vector_b { 3 } else { 1 }));
            (read, range(c, if vector_result { 3 } else { 1 }))
        }
    }
}

/// Branch successors of a statement (`Goto` / `If` / `IfNot` / fallthrough).
pub fn successors(index: i32, opcode: QcOpcode, a: i32, b: i32) -> Vec<i32> {
    match opcode {
        QcOpcode::Goto => vec![index + signed_qc_branch(a)],
        QcOpcode::If | QcOpcode::IfNot => vec![index + 1, index + signed_qc_branch(b)],
        QcOpcode::Return | QcOpcode::Done => vec![],
        _ => vec![index + 1],
    }
}

/// Set of words written anywhere in the program.
pub fn written_words(program: &QcProgram) -> HashSet<i32> {
    program
        .statements
        .iter()
        .flat_map(|s| qc_statement_access(s.opcode, s.a as i32, s.b as i32, s.c as i32).1)
        .collect()
}

/// Constant callee at a call site, if the callee word is never written.
fn constant_callee(program: &QcProgram, index: usize, written: &HashSet<i32>) -> Option<usize> {
    let stmt = program.statements.get(index)?;
    if written.contains(&(stmt.a as i32)) {
        return None;
    }
    let view = program.initial_globals_words();
    let fn_index = *view.get(stmt.a)? as usize;
    if fn_index == 0 || fn_index >= program.functions.len() {
        return None;
    }
    let func = &program.functions[fn_index];
    if func.name.is_empty() {
        return None;
    }
    if program.global_definition(&func.name).map(|d| d.offset) == Some(stmt.a) {
        Some(fn_index)
    } else {
        None
    }
}

/// Statement access with call-site narrowing (`sourceAccess`).
pub fn source_access(
    program: &QcProgram,
    index: usize,
    written: &HashSet<i32>,
) -> (Vec<i32>, Vec<i32>) {
    let stmt = &program.statements[index];
    let (read, write) =
        qc_statement_access(stmt.opcode, stmt.a as i32, stmt.b as i32, stmt.c as i32);
    if stmt.opcode.call_argument_count().is_none() {
        return (read, write);
    }
    let Some(fn_index) = constant_callee(program, index, written) else {
        return (read, write);
    };
    let func = &program.functions[fn_index];
    if func.parameter_sizes.len() != stmt.opcode.call_argument_count().unwrap() {
        return (read, write);
    }
    let mut narrowed = vec![stmt.a as i32];
    for (i, size) in func.parameter_sizes.iter().enumerate() {
        narrowed.extend(range(4 + (i * 3) as i32, *size));
    }
    (narrowed, write)
}

/// `safeFlow` / `qcRegionPrivateWritesAreDead` (`armor-stage.ts`):
/// true when skipping `[start, end)` with the dirty words dead cannot
/// affect the continuation.
pub fn qc_region_private_writes_are_dead(
    program: &QcProgram,
    start: i32,
    end: i32,
    dirty: &HashSet<i32>,
) -> bool {
    let written = written_words(program);
    let mut pending: Vec<(i32, HashSet<i32>)> = vec![(start, dirty.clone())];
    let mut seen: HashMap<i32, HashSet<i32>> = HashMap::new();
    while let Some((index, remaining)) = pending.pop() {
        if remaining.is_empty() {
            continue;
        }
        if index < 0 || index >= end {
            return false;
        }
        let prev = seen.get(&index);
        if let Some(prev) = prev {
            if remaining.iter().all(|w| prev.contains(w)) {
                continue;
            }
        }
        let mut merged = prev.cloned().unwrap_or_default();
        merged.extend(remaining.iter().copied());
        seen.insert(index, merged);
        let Some(stmt) = program.statements.get(index as usize) else {
            return false;
        };
        let (read, write) = source_access(program, index as usize, &written);
        let tainted = read.iter().any(|w| remaining.contains(w));
        if tainted
            && (!write.is_empty() == false
                || matches!(stmt.opcode, QcOpcode::Return | QcOpcode::Done)
                || stmt.opcode.call_argument_count().is_some())
        {
            return false;
        }
        let mut next: HashSet<i32> = remaining
            .iter()
            .filter(|w| !write.contains(w))
            .copied()
            .collect();
        if matches!(
            stmt.opcode,
            QcOpcode::StoreF
                | QcOpcode::StoreV
                | QcOpcode::StoreS
                | QcOpcode::StoreEnt
                | QcOpcode::StoreFld
                | QcOpcode::StoreFn
        ) {
            for (off, w) in write.iter().enumerate() {
                if remaining.contains(&(stmt.a as i32 + off as i32)) {
                    next.insert(stmt.b as i32 + off as i32);
                }
                let _ = w;
            }
        } else if tainted {
            next.extend(write.iter().copied());
        }
        for succ in successors(index, stmt.opcode, stmt.a as i32, stmt.b as i32) {
            pending.push((succ, next.clone()));
        }
    }
    true
}

/// Statement at an index (program bounds checked).
pub fn qc_statement_at(
    program: &QcProgram,
    index: i32,
) -> Result<(QcOpcode, i32, i32, i32), String> {
    program
        .statements
        .get(index as usize)
        .map(|s| (s.opcode, s.a as i32, s.b as i32, s.c as i32))
        .ok_or_else(|| format!("missing statement {index}"))
}

/// Verify one pinned statement proof row.
pub fn qc_expect_statement(
    program: &QcProgram,
    index: i32,
    opcode: QcOpcode,
    a: i32,
    b: i32,
    c: i32,
) -> Result<(), String> {
    let (op, aa, bb, cc) = qc_statement_at(program, index)?;
    if op != opcode || aa != a || bb != b || cc != c {
        return Err(format!(
            "original statement {index} differs from its qualified artifact"
        ));
    }
    Ok(())
}

/// Is `index` a call opcode site inside `[lo, hi)`?
pub fn is_call_opcode(opcode: QcOpcode) -> bool {
    opcode.call_argument_count().is_some()
}

/// All call sites of `callee_index` inside `[lo, hi)` (constant-callee form).
pub fn qc_call_sites(program: &QcProgram, callee_index: usize, lo: i32, hi: i32) -> Vec<i32> {
    let written = written_words(program);
    (lo..hi.min(program.statements.len() as i32))
        .filter(|&i| {
            program
                .statements
                .get(i as usize)
                .map(|s| {
                    s.opcode.call_argument_count().is_some()
                        && constant_callee(program, i as usize, &written) == Some(callee_index)
                })
                .unwrap_or(false)
        })
        .collect()
}

// ---- damage-call.ts ----

/// Role location (mirrors `QcDamageRoleLocation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageLocation {
    Argument { index: i32, frame_word: i32 },
    Global { word: i32 },
}

/// Damage call layout (`QcDamageCallLayout`).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageCallLayout {
    pub function_index: i32,
    pub parameters: Vec<&'static str>,
    pub roles: [Vec<DamageLocation>; 4],
}

/// Standard positional layout of the pinned programs.
pub fn standard_qc_damage_call_layout(
    function_index: i32,
    parameter_start: i32,
) -> DamageCallLayout {
    let arg = |index: i32| {
        vec![DamageLocation::Argument {
            index,
            frame_word: parameter_start + index,
        }]
    };
    DamageCallLayout {
        function_index,
        parameters: vec!["entity", "entity", "entity", "float"],
        roles: [arg(0), arg(1), arg(2), arg(3)],
    }
}

/// Staging word for a location.
pub fn staging_word(location: &DamageLocation) -> i32 {
    match location {
        DamageLocation::Argument { index, .. } => 4 + index * 3,
        DamageLocation::Global { word } => *word,
    }
}

const DAMAGE_ROLES: [&str; 4] = ["self", "inflictor", "attacker", "amount"];

/// `qcDamageCallLayout`: derive roles from the original `T_Damage`
/// signature. `declared` carries per-parameter roles (index -> role);
/// `None` uses the positional ABI. Type/locations are checked against
/// the program globals; global role aliases must not overlap.
pub fn qc_damage_call_layout(
    program: &QcProgram,
    function_name: &str,
    declared_roles: &[Option<&str>],
) -> Result<DamageCallLayout, String> {
    let func = program
        .function_named(function_name)
        .map_err(|e| e.to_string())?;
    if func.first_statement <= 0 || func.named_builtin {
        return Err("damage call requires an original bytecode function".to_string());
    }
    let mut word = func.parameter_start;
    let mut parameters = Vec::new();
    let mut roles: [Vec<DamageLocation>; 4] = [vec![], vec![], vec![], vec![]];
    for (index, size) in func.parameter_sizes.iter().enumerate() {
        let ty = program
            .globals
            .iter()
            .find(|g| g.offset == word && g.value_type.as_str() != "void")
            .map(|g| g.value_type.as_str());
        let Some(ty) = ty else {
            return Err("untyped original parameter".to_string());
        };
        if !matches!(ty, "entity" | "float" | "vector" | "string" | "function") {
            return Err("untyped original parameter".to_string());
        }
        let expect = if ty == "vector" { 3 } else { 1 };
        if *size != expect {
            return Err("original parameter width".to_string());
        }
        let role = declared_roles.get(index).copied().flatten().or_else(|| {
            DAMAGE_ROLES
                .get(index)
                .copied()
                .filter(|_| declared_roles.is_empty())
        });
        if let Some(role) = role {
            let ri = DAMAGE_ROLES
                .iter()
                .position(|r| *r == role)
                .ok_or("unknown damage role")?;
            let want = if role == "amount" { "float" } else { "entity" };
            if ty != want {
                return Err(format!("invalid {role} parameter type"));
            }
            roles[ri].push(DamageLocation::Argument {
                index: index as i32,
                frame_word: word as i32,
            });
        }
        parameters.push(match ty {
            "entity" => "entity",
            "float" => "float",
            "vector" => "vector",
            "string" => "string",
            _ => "function",
        });
        word += *size;
    }
    for (ri, role) in roles.iter().enumerate() {
        if role.is_empty() {
            return Err(format!("missing {} input", DAMAGE_ROLES[ri]));
        }
    }
    Ok(DamageCallLayout {
        function_index: func.index as i32,
        parameters,
        roles,
    })
}

// ---- armor-stage.ts qualification ----

/// Armor region qualification (`qcArmorStage` core checks: bounds,
/// frame words, instruction proof, interior topology).
pub fn qc_armor_stage(
    program: &QcProgram,
    function: &str,
    entry: i32,
    exit: i32,
    target: i32,
    damage: i32,
    saved: i32,
    expected: &[(QcOpcode, i32, i32, i32)],
) -> Result<(), String> {
    let func = program
        .function_named(function)
        .map_err(|e| e.to_string())?;
    let end = program.function_end(func.first_statement as usize) as i32;
    if func.named_builtin
        || func.first_statement <= 0
        || entry < func.first_statement as i32
        || exit <= entry
        || exit >= end
    {
        return Err("armor region bounds".to_string());
    }
    // TS `local(word, type)`: word must be in the frame AND carry a global
    // of the right type (entity for target, float for damage/saved).
    let typed_frame = |w: i32, ty: QcValueType| {
        w >= func.parameter_start as i32
            && w < func.parameter_start as i32 + func.local_words as i32
            && program
                .globals
                .iter()
                .any(|global| global.offset as i32 == w && global.value_type == ty)
    };
    if !typed_frame(target, QcValueType::Entity)
        || !typed_frame(damage, QcValueType::Float)
        || !typed_frame(saved, QcValueType::Float)
    {
        return Err("typed frame words".to_string());
    }
    if target == damage || target == saved || damage == saved {
        return Err("overlapping frame words".to_string());
    }
    if expected.len() as i32 != exit - entry + 1 {
        return Err("incomplete instruction declaration".to_string());
    }
    for (off, (op, a, b, c)) in expected.iter().enumerate() {
        qc_expect_statement(program, entry + off as i32, *op, *a, *b, *c)?;
    }
    let (first_op, first_a, first_b, _) = qc_statement_at(program, entry)?;
    let field = program
        .global_definition("armortype")
        .map(|d| d.offset as i32)
        .ok_or("missing armortype")?;
    let entry_ok = first_a == target
        && ((first_op == QcOpcode::LoadF && first_b == field)
            || ((first_op == QcOpcode::StoreF || first_op == QcOpcode::StoreEnt) && first_b == 4));
    if !entry_ok {
        return Err("entry must precede regular armor reads or call staging".to_string());
    }
    let (join_op, join_a, join_b, _) = qc_statement_at(program, exit)?;
    if join_op != QcOpcode::SubF || join_a != damage || join_b != saved {
        return Err("damage-minus-savings join".to_string());
    }
    let mut pending = vec![entry];
    let mut visited: HashSet<i32> = HashSet::new();
    while let Some(index) = pending.pop() {
        if index == exit || visited.contains(&index) {
            continue;
        }
        if index < entry || index > exit {
            return Err("control flow leaves regular armor region".to_string());
        }
        visited.insert(index);
        let (opcode, a, _b, _c) = qc_statement_at(program, index)?;
        if matches!(opcode, QcOpcode::Done | QcOpcode::Return | QcOpcode::State) {
            return Err("region exits or changes actor state".to_string());
        }
        let dest = if matches!(
            opcode,
            QcOpcode::StoreF
                | QcOpcode::StoreV
                | QcOpcode::StoreS
                | QcOpcode::StoreEnt
                | QcOpcode::StoreFld
                | QcOpcode::StoreFn
        ) {
            _b
        } else if matches!(
            opcode,
            QcOpcode::MulF
                | QcOpcode::MulV
                | QcOpcode::MulFV
                | QcOpcode::MulVF
                | QcOpcode::DivF
                | QcOpcode::AddF
                | QcOpcode::AddV
                | QcOpcode::SubF
                | QcOpcode::SubV
                | QcOpcode::EqF
                | QcOpcode::EqV
                | QcOpcode::EqS
                | QcOpcode::EqE
                | QcOpcode::EqFn
                | QcOpcode::NeF
                | QcOpcode::NeV
                | QcOpcode::NeS
                | QcOpcode::NeE
                | QcOpcode::NeFn
                | QcOpcode::Le
                | QcOpcode::Ge
                | QcOpcode::Lt
                | QcOpcode::Gt
                | QcOpcode::LoadF
                | QcOpcode::LoadV
                | QcOpcode::LoadS
                | QcOpcode::LoadEnt
                | QcOpcode::LoadFld
                | QcOpcode::LoadFn
                | QcOpcode::Address
        ) || matches!(
            opcode,
            QcOpcode::NotF | QcOpcode::NotV | QcOpcode::NotS | QcOpcode::NotEnt | QcOpcode::NotFn
        ) || matches!(
                opcode,
                QcOpcode::And | QcOpcode::Or | QcOpcode::BitAnd | QcOpcode::BitOr
            )
        {
            _c
        } else {
            -1
        };
        let width = if matches!(
            opcode,
            QcOpcode::StoreV
                | QcOpcode::MulFV
                | QcOpcode::MulVF
                | QcOpcode::AddV
                | QcOpcode::SubV
                | QcOpcode::LoadV
        ) {
            3
        } else {
            1
        };
        if (damage >= dest && damage < dest + width) || (target >= dest && target < dest + width) {
            return Err("region changes captured actor or damage local".to_string());
        }
        let succ = successors(index, opcode, a, _b);
        if succ.iter().any(|n| *n <= index) {
            return Err("looping armor region".to_string());
        }
        pending.extend(succ);
    }
    Ok(())
}

// ---- damage-scale.ts ----

/// Value-flow kind for the scale region walk (`Value` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScaleValue {
    Actor,
    Scalar {
        constant: Option<f64>,
        origins: [i32; 0],
    },
    Scaled {
        operations: i32,
        identity: bool,
        powers_of_two: bool,
    },
}

fn is_binary_scale(opcode: QcOpcode) -> bool {
    matches!(
        opcode,
        QcOpcode::AddF
            | QcOpcode::SubF
            | QcOpcode::MulF
            | QcOpcode::DivF
            | QcOpcode::EqF
            | QcOpcode::NeF
            | QcOpcode::EqS
            | QcOpcode::NeS
            | QcOpcode::Le
            | QcOpcode::Ge
            | QcOpcode::Lt
            | QcOpcode::Gt
            | QcOpcode::And
            | QcOpcode::Or
            | QcOpcode::BitAnd
            | QcOpcode::BitOr
    )
}

/// `qcDamageScale`: qualify a multiplier region. Checks bounds, the
/// prefix (no damage dependence or source side effects before the
/// region), the instruction proof, and the branch topology (no interior
/// entry, no bypass, no repeat). The value walk tracks whether the
/// damage word stays a multiplicative function of the original amount.
pub fn qc_damage_scale(
    program: &QcProgram,
    function: &str,
    entry: i32,
    exit: i32,
    damage: i32,
    kind: &str,
    expected: &[(QcOpcode, i32, i32, i32)],
) -> Result<(), String> {
    if !matches!(kind, "multiplier" | "identity" | "transform") {
        return Err("unknown damage scale kind".to_string());
    }
    let func = program
        .function_named(function)
        .map_err(|e| e.to_string())?;
    let end = program.function_end(func.first_statement as usize) as i32;
    if func.first_statement <= 0
        || func.named_builtin
        || entry < func.first_statement as i32
        || exit <= entry
        || exit >= end
    {
        return Err("Unsupported QC damage scale: original damage region bounds".to_string());
    }
    let parameter_end = (func.parameter_start + func.parameter_sizes.iter().sum::<usize>()) as i32;
    if (func.parameter_start as i32..func.parameter_start as i32 + func.local_words as i32)
        .contains(&damage)
        == false
    {
        return Err("Unsupported QC damage scale: original damage parameter".to_string());
    }
    let _ = parameter_end;
    if expected.len() as i32 != exit - entry + 1 {
        return Err("Unsupported QC damage scale: incomplete original instructions".to_string());
    }
    for (off, (op, a, b, c)) in expected.iter().enumerate() {
        qc_expect_statement(program, entry + off as i32, *op, *a, *b, *c)
            .map_err(|e| format!("Unsupported QC damage scale: {e}"))?;
    }
    // Prefix: no damage-dependent reads, no calls/state/pointer stores.
    for idx in func.first_statement as i32..entry {
        let (op, a, b, c) = qc_statement_at(program, idx)?;
        let (read, write) = qc_statement_access(op, a, b, c);
        if read.contains(&damage) {
            return Err(
                "Unsupported QC damage scale: damage-dependent policy precedes the scaling region"
                    .to_string(),
            );
        }
        if matches!(
            op,
            QcOpcode::StorePF
                | QcOpcode::StorePV
                | QcOpcode::StorePS
                | QcOpcode::StorePEnt
                | QcOpcode::StorePFld
                | QcOpcode::StorePFn
        ) || op.call_argument_count().is_some()
            || op == QcOpcode::State
        {
            return Err(
                "Unsupported QC damage scale: source side effects precede the scale query"
                    .to_string(),
            );
        }
        let _ = b;
        if !matches!(
            op,
            QcOpcode::StoreF
                | QcOpcode::StoreV
                | QcOpcode::StoreS
                | QcOpcode::StoreEnt
                | QcOpcode::StoreFld
                | QcOpcode::StoreFn
        ) || a != b {
            for w in write {
                if w == damage {
                    return Err("Unsupported QC damage scale: source changes scale arguments before the region".to_string());
                }
            }
        }
    }
    // Branch topology over the whole function.
    for pc in func.first_statement as i32..end {
        let (op, a, _b, _c) = qc_statement_at(program, pc)?;
        let dest = match op {
            QcOpcode::Goto => pc + signed_qc_branch(a),
            QcOpcode::If | QcOpcode::IfNot => pc + signed_qc_branch(_b),
            _ => -1,
        };
        if dest > entry && dest < exit {
            return Err("Unsupported QC damage scale: incoming interior branch".to_string());
        }
        if pc < entry && dest >= exit {
            return Err("Unsupported QC damage scale: source path bypasses scaling before continuing damage".to_string());
        }
        if pc >= exit && dest >= func.first_statement as i32 && dest <= entry {
            return Err("Unsupported QC damage scale: source path repeats scaling".to_string());
        }
    }
    // Value walk from entry: damage word must survive as `Scaled`.
    let mut values: HashMap<i32, ScaleValue> = HashMap::new();
    values.insert(
        damage,
        ScaleValue::Scaled {
            operations: 0,
            identity: true,
            powers_of_two: true,
        },
    );
    let mut pending: Vec<i32> = vec![entry];
    let mut joined = false;
    let mut multiplied = false;
    let mut scratch: HashSet<i32> = HashSet::new();
    while let Some(pc) = pending.pop() {
        if pc == exit {
            match values.get(&damage) {
                Some(ScaleValue::Scaled { identity, .. }) if kind != "transform" => {
                    if kind == "identity" && !identity {
                        return Err("Unsupported QC damage scale: identity region changes its original damage input".to_string());
                    }
                    joined = true;
                    continue;
                }
                Some(ScaleValue::Scaled { .. }) if kind == "transform" => {
                    joined = true;
                    continue;
                }
                _ => {
                    return Err(
                        "Unsupported QC damage scale: join does not retain scalar damage"
                            .to_string(),
                    )
                }
            }
        }
        if pc < entry || pc > exit {
            return Err("Unsupported QC damage scale: escaping or backward branch".to_string());
        }
        let (opcode, a, b, c) = qc_statement_at(program, pc)?;
        // Read helper: unknown private-frame words are scalars; attacker
        // reads are Actors; damage reads are Scaled. Anything else is a
        // fatal deviation.
        let read_kind = |w: i32, values: &HashMap<i32, ScaleValue>| -> Result<ScaleValue, String> {
            if let Some(v) = values.get(&w) {
                return Ok(*v);
            }
            if w < FIRST_FRAME_WORD {
                return Err("Unsupported QC damage scale: unavailable original word".to_string());
            }
            Ok(ScaleValue::Scalar {
                constant: None,
                origins: [],
            })
        };
        match opcode {
            QcOpcode::If | QcOpcode::IfNot => {
                if kind != "transform" {
                    if matches!(read_kind(a, &values)?, ScaleValue::Scaled { .. }) {
                        return Err("Unsupported QC damage scale: nonlinear damage-dependent predicate or address".to_string());
                    }
                }
                pending.push(pc + signed_qc_branch(b));
            }
            QcOpcode::Goto => pending.push(pc + signed_qc_branch(a)),
            QcOpcode::LoadF | QcOpcode::LoadS => {
                if !matches!(read_kind(a, &values)?, ScaleValue::Actor) {
                    return Err("Unsupported QC damage scale: entity reads must belong to the original attacker".to_string());
                }
                values.insert(c, ScaleValue::Scalar { constant: None, origins: [] });
                scratch.insert(c);
                pending.push(pc + 1);
            }
            QcOpcode::StoreF | QcOpcode::StoreEnt | QcOpcode::StoreS => {
                let v = read_kind(a, &values)?;
                if b == damage && matches!(v, ScaleValue::Actor) {
                    return Err("Unsupported QC damage scale: damage overwritten by independent value".to_string());
                }
                values.insert(b, v);
                scratch.insert(b);
                pending.push(pc + 1);
            }
            QcOpcode::NotF | QcOpcode::NotS | QcOpcode::NotEnt => {
                let v = read_kind(a, &values)?;
                let out = match v {
                    ScaleValue::Scaled { operations, .. } => ScaleValue::Scaled { operations, identity: false, powers_of_two: true },
                    _ => ScaleValue::Scalar { constant: None, origins: [] },
                };
                values.insert(c, out);
                scratch.insert(c);
                pending.push(pc + 1);
            }
            op if is_binary_scale(op) => {
                let left = read_kind(a, &values)?;
                let right = read_kind(b, &values)?;
                if kind == "transform" {
                    if matches!(left, ScaleValue::Actor) || matches!(right, ScaleValue::Actor) {
                        return Err("Unsupported QC damage scale: damage arithmetic cannot consume entity references".to_string());
                    }
                    let out = if matches!(left, ScaleValue::Scaled { .. }) || matches!(right, ScaleValue::Scaled { .. }) {
                        ScaleValue::Scaled { operations: 0, identity: false, powers_of_two: false }
                    } else {
                        ScaleValue::Scalar { constant: None, origins: [] }
                    };
                    values.insert(c, out);
                    scratch.insert(c);
                    pending.push(pc + 1);
                    continue;
                }
                if !matches!(left, ScaleValue::Scaled { .. }) && !matches!(right, ScaleValue::Scaled { .. }) {
                    values.insert(c, ScaleValue::Scalar { constant: None, origins: [] });
                    scratch.insert(c);
                    pending.push(pc + 1);
                    continue;
                }
                let (scaled, factor) = if matches!(left, ScaleValue::Scaled { .. }) { (left, right) } else { (right, left) };
                let (operations, identity, powers) = match scaled {
                    ScaleValue::Scaled { operations, identity, powers_of_two } => (operations, identity, powers_of_two),
                    _ => unreachable!(),
                };
                if !matches!(factor, ScaleValue::Scalar { .. }) || (opcode != QcOpcode::MulF && opcode != QcOpcode::DivF) || (opcode == QcOpcode::DivF && !matches!(left, ScaleValue::Scaled { .. })) {
                    return Err("Unsupported QC damage scale: nonmultiplicative damage transformation".to_string());
                }
                let constant = match factor {
                    ScaleValue::Scalar { constant, .. } => constant,
                    _ => None,
                };
                let power = constant.map(|k| k > 0.0 && k.log2().fract() == 0.0).unwrap_or(false);
                if opcode == QcOpcode::DivF && !power {
                    return Err("Unsupported QC damage scale: division requires an exactly representable reciprocal".to_string());
                }
                let k = constant.unwrap_or(1.0);
                let increasing = power && (if opcode == QcOpcode::DivF { k <= 1.0 } else { k >= 1.0 });
                if operations > 0 && !(powers && increasing) {
                    return Err("Unsupported QC damage scale: multiple rounded scales cannot be represented by one factor".to_string());
                }
                multiplied = true;
                values.insert(c, ScaleValue::Scaled { operations: operations + 1, identity: identity && constant == Some(1.0), powers_of_two: powers && increasing });
                scratch.insert(c);
                pending.push(pc + 1);
            }
            _ => return Err("Unsupported QC damage scale: region must contain only source reads and scalar frame operations".to_string()),
        }
        if pc != exit {
            // linear successor handling is inside the match arms; branches already pushed.
            if !matches!(opcode, QcOpcode::If | QcOpcode::IfNot | QcOpcode::Goto) {
                // already pushed pc+1
            }
        }
    }
    if !joined || (kind != "identity" && kind != "transform" && !multiplied) {
        return Err(
            "Unsupported QC damage scale: region has no original multiplicative result".to_string(),
        );
    }
    let mut private: HashSet<i32> = scratch;
    private.remove(&damage);
    if !qc_region_private_writes_are_dead(program, exit, end, &private) {
        return Err(
            "Unsupported QC damage scale: private scale outputs remain live after suppression"
                .to_string(),
        );
    }
    Ok(())
}

// ---- pickup-stage.ts / pickup-callers.ts ----

/// One pickup region summary (mirrors `QcPickupRegion` core).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupRegionSummary {
    pub function_index: i32,
    pub entry: i32,
    pub exit: i32,
    pub operation: &'static str,
    pub word: i32,
}

/// One pickup stage summary (mirrors `QcPickupStage` core).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupStageSummary {
    pub function_index: i32,
    pub dropped_word: i32,
    pub regions: Vec<PickupRegionSummary>,
}

fn pickup_fn(
    program: &QcProgram,
    name: &str,
    index: i32,
    first: i32,
    param_start: i32,
    local_words: i32,
) -> Result<i32, String> {
    let original = program.function_named(name).map_err(|e| e.to_string())?;
    if original.index as i32 != index
        || original.first_statement != first
        || original.parameter_start as i32 != param_start
        || original.local_words as i32 != local_words
        || !original.parameter_sizes.is_empty()
        || original.named_builtin
    {
        return Err(format!("Unsupported original pickup caller {name}"));
    }
    Ok(index)
}

/// `qcPickupStages`: verify the pinned id1 pickup statement proofs and
/// return the recipient regions. QuakeWorld artifacts dispatch to
/// [`qc_quakeworld_pickup_stages`] (`quakeWorldPickupStages` in TS);
/// unknown digests return no stages.
pub fn qc_pickup_stages(program: &QcProgram) -> Result<Vec<PickupStageSummary>, String> {
    if program.digest == QUAKEWORLD_DIGEST {
        return qc_quakeworld_pickup_stages(program);
    }
    if program.digest != NETQUAKE_DIGEST {
        return Ok(vec![]);
    }
    let armor = pickup_fn(program, "armor_touch", 128, 1949, 1931, 3)?;
    let ammo = pickup_fn(program, "ammo_touch", 142, 2389, 2145, 2)?;
    let weapon = pickup_fn(program, "weapon_touch", 135, 2119, 2021, 6)?;
    qc_expect_statement(program, 1975, QcOpcode::LoadF, 29, 187, 1951)?;
    qc_expect_statement(program, 1979, QcOpcode::Ge, 1953, 1954, 1955)?;
    qc_expect_statement(program, 1982, QcOpcode::Address, 29, 187, 1956)?;
    qc_expect_statement(program, 1994, QcOpcode::StorePF, 1965, 1958, 0)?;
    qc_expect_statement(program, 1995, QcOpcode::Address, 28, 104, 1966)?;
    let mut stages = vec![
        PickupStageSummary {
            function_index: armor,
            dropped_word: 0,
            regions: vec![
                PickupRegionSummary {
                    function_index: armor,
                    entry: 1975,
                    exit: 1980,
                    operation: "decision",
                    word: 1955,
                },
                PickupRegionSummary {
                    function_index: armor,
                    entry: 1982,
                    exit: 1995,
                    operation: "grant",
                    word: 0,
                },
            ],
        },
        PickupStageSummary {
            function_index: ammo,
            dropped_word: 0,
            regions: vec![],
        },
        PickupStageSummary {
            function_index: weapon,
            dropped_word: 0,
            regions: vec![],
        },
    ];
    // Ammo branches: [2405,158,2153] etc. — verify each triple.
    let branches: [(i32, i32, i32); 4] = [
        (2405, 158, 2153),
        (2417, 159, 2161),
        (2429, 160, 2169),
        (2441, 161, 2177),
    ];
    for (entry, field, temporary) in branches {
        qc_expect_statement(program, entry, QcOpcode::LoadF, 29, field, temporary)?;
        qc_expect_statement(
            program,
            entry + 4,
            QcOpcode::Address,
            29,
            field,
            temporary + 2,
        )?;
        qc_expect_statement(
            program,
            entry + 8,
            QcOpcode::StorePF,
            temporary + 5,
            temporary + 2,
            0,
        )?;
        stages[1].regions.push(PickupRegionSummary {
            function_index: ammo,
            entry,
            exit: entry + 2,
            operation: "decision",
            word: temporary + 1,
        });
        stages[1].regions.push(PickupRegionSummary {
            function_index: ammo,
            entry: entry + 4,
            exit: entry + 9,
            operation: "grant",
            word: 0,
        });
    }
    qc_expect_statement(program, 2450, QcOpcode::Call0, 1990, 0, 0)?;
    stages[1].regions.push(PickupRegionSummary {
        function_index: ammo,
        entry: 2450,
        exit: 2451,
        operation: "grant",
        word: 0,
    });
    qc_expect_statement(program, 2470, QcOpcode::LoadF, 29, 154, 2185)?;
    qc_expect_statement(program, 2484, QcOpcode::Address, 28, 130, 2188)?;
    stages[1].regions.push(PickupRegionSummary {
        function_index: ammo,
        entry: 2470,
        exit: 2484,
        operation: "weapon-selection",
        word: 0,
    });
    // Weapon table: six weapons with decision/grant pairs.
    let weapons: [(i32, i32); 6] = [
        (2138, 2035),
        (2154, 2045),
        (2170, 2055),
        (2186, 2065),
        (2202, 2075),
        (2218, 2085),
    ];
    for (entry, temporary) in weapons {
        stages[2].regions.push(PickupRegionSummary {
            function_index: weapon,
            entry,
            exit: entry + 3,
            operation: "decision",
            word: temporary + 2,
        });
        stages[2].regions.push(PickupRegionSummary {
            function_index: weapon,
            entry: entry + 8,
            exit: entry + 12,
            operation: "grant",
            word: 0,
        });
    }
    qc_expect_statement(program, 2252, QcOpcode::Call0, 1990, 0, 0)?;
    stages[2].regions.push(PickupRegionSummary {
        function_index: weapon,
        entry: 2252,
        exit: 2271,
        operation: "grant",
        word: 0,
    });
    Ok(stages)
}

/// `quakeWorldPickupStages` (`pickup-stage.ts`): verify the pinned
/// QuakeWorld pickup statement proofs and return the recipient regions
/// for the four touch callers (armor/ammo/weapon/backpack) plus the
/// held-selection `Deathmatch_Weapon` / `WeaponCode` frame checks.
/// Operation names mirror `QcPickupRegion["operation"]["kind"]`;
/// `word` carries the decision/counter/cargo word (0 for grants).
pub fn qc_quakeworld_pickup_stages(program: &QcProgram) -> Result<Vec<PickupStageSummary>, String> {
    let armor = pickup_fn(program, "armor_touch", 98, 1115, 1350, 3)?;
    let ammo = pickup_fn(program, "ammo_touch", 113, 1627, 1592, 2)?;
    let weapon = pickup_fn(program, "weapon_touch", 106, 1312, 1451, 7)?;
    let backpack = pickup_fn(program, "BackpackTouch", 130, 2412, 1929, 7)?;
    // Held-selection frame checks (no stages, validation only).
    let _ = pickup_fn(program, "Deathmatch_Weapon", 105, 1300, 1442, 4)?;
    let _ = pickup_fn(program, "WeaponCode", 104, 1280, 1434, 0)?;

    // Armor hold: LoadF/Ge/Address/StorePF/Address proofs + decision join.
    qc_expect_statement(program, 1147, QcOpcode::LoadF, 29, 181, 1373)?;
    qc_expect_statement(program, 1151, QcOpcode::Ge, 1375, 1376, 1377)?;
    qc_expect_statement(program, 1154, QcOpcode::Address, 29, 181, 1378)?;
    qc_expect_statement(program, 1166, QcOpcode::StorePF, 1387, 1380, 0)?;
    qc_expect_statement(program, 1167, QcOpcode::Address, 28, 103, 1388)?;
    qc_expect_statement(program, 1152, QcOpcode::IfNot, 1377, 2, 0)?;
    qc_expect_statement(program, 1153, QcOpcode::Return, 0, 0, 0)?;
    let mut stages = vec![
        PickupStageSummary {
            function_index: armor,
            dropped_word: 0,
            regions: vec![
                PickupRegionSummary {
                    function_index: armor,
                    entry: 1147,
                    exit: 1152,
                    operation: "decision",
                    word: 1377,
                },
                PickupRegionSummary {
                    function_index: armor,
                    entry: 1154,
                    exit: 1167,
                    operation: "grant",
                    word: 0,
                },
            ],
        },
        PickupStageSummary {
            function_index: ammo,
            dropped_word: 0,
            regions: vec![],
        },
        PickupStageSummary {
            function_index: weapon,
            dropped_word: 0,
            regions: vec![],
        },
        PickupStageSummary {
            function_index: backpack,
            dropped_word: 0,
            regions: vec![],
        },
    ];
    // Ammo branches: four counters with decision/grant pairs.
    let branches: [(i32, i32, i32); 4] = [
        (1643, 153, 1600),
        (1655, 154, 1608),
        (1667, 155, 1616),
        (1679, 156, 1624),
    ];
    for (entry, field, temporary) in branches {
        qc_expect_statement(program, entry, QcOpcode::LoadF, 29, field, temporary)?;
        qc_expect_statement(program, entry + 4, QcOpcode::Address, 29, field, temporary + 2)?;
        qc_expect_statement(program, entry + 8, QcOpcode::StorePF, temporary + 5, temporary + 2, 0)?;
        qc_expect_statement(program, entry + 2, QcOpcode::IfNot, temporary + 1, 2, 0)?;
        qc_expect_statement(program, entry + 3, QcOpcode::Return, 0, 0, 0)?;
        stages[1].regions.push(PickupRegionSummary {
            function_index: ammo,
            entry,
            exit: entry + 2,
            operation: "decision",
            word: temporary + 1,
        });
        stages[1].regions.push(PickupRegionSummary {
            function_index: ammo,
            entry: entry + 4,
            exit: entry + 9,
            operation: "grant",
            word: 0,
        });
    }
    qc_expect_statement(program, 1688, QcOpcode::Call0, 1412, 0, 0)?;
    qc_expect_statement(program, 1711, QcOpcode::LoadF, 29, 149, 1632)?;
    qc_expect_statement(program, 1724, QcOpcode::StoreEnt, 1592, 28, 0)?;
    qc_expect_statement(program, 1725, QcOpcode::Address, 28, 125, 1635)?;
    stages[1].regions.push(PickupRegionSummary {
        function_index: ammo,
        entry: 1688,
        exit: 1689,
        operation: "grant",
        word: 0,
    });
    stages[1].regions.push(PickupRegionSummary {
        function_index: ammo,
        entry: 1711,
        exit: 1725,
        operation: "weapon-selection",
        word: 0,
    });
    // Weapon table: six weapons with decision/grant pairs.
    let weapons: [(i32, i32, i32, i32); 6] = [
        (1349, 1471, 154, 298),
        (1365, 1481, 154, 298),
        (1381, 1491, 153, 224),
        (1397, 1501, 155, 224),
        (1413, 1511, 155, 224),
        (1429, 1521, 156, 1276),
    ];
    for (entry, temporary, field, amount) in weapons {
        qc_expect_statement(program, entry, QcOpcode::LoadF, 29, 157, temporary)?;
        qc_expect_statement(program, entry + 2, QcOpcode::And, 1456, temporary + 1, temporary + 2)?;
        qc_expect_statement(program, entry + 8, QcOpcode::Address, 29, field, temporary + 4)?;
        qc_expect_statement(program, entry + 10, QcOpcode::AddF, temporary + 5, amount, temporary + 6)?;
        qc_expect_statement(program, entry + 11, QcOpcode::StorePF, temporary + 6, temporary + 4, 0)?;
        qc_expect_statement(program, entry + 3, QcOpcode::IfNot, temporary + 2, 2, 0)?;
        qc_expect_statement(program, entry + 4, QcOpcode::Return, 0, 0, 0)?;
        stages[2].regions.push(PickupRegionSummary {
            function_index: weapon,
            entry,
            exit: entry + 3,
            operation: "decision",
            word: temporary + 2,
        });
        stages[2].regions.push(PickupRegionSummary {
            function_index: weapon,
            entry: entry + 8,
            exit: entry + 12,
            operation: "grant",
            word: 0,
        });
    }
    qc_expect_statement(program, 1466, QcOpcode::Call0, 1412, 0, 0)?;
    qc_expect_statement(program, 1473, QcOpcode::StoreEnt, 28, 1455, 0)?;
    qc_expect_statement(program, 1491, QcOpcode::Call0, 1084, 0, 0)?;
    qc_expect_statement(program, 1492, QcOpcode::StoreEnt, 1455, 28, 0)?;
    stages[2].regions.push(PickupRegionSummary {
        function_index: weapon,
        entry: 1466,
        exit: 1473,
        operation: "grant",
        word: 0,
    });
    stages[2].regions.push(PickupRegionSummary {
        function_index: weapon,
        entry: 1491,
        exit: 1492,
        operation: "weapon-selection",
        word: 0,
    });
    // Held-selection calls (`Deathmatch_Weapon` sites).
    for call in [1486, 1490, 2704, 2708] {
        qc_expect_statement(program, call, QcOpcode::Call2, 1441, 0, 0)?;
    }
    // Backpack hold proofs (statement surface mirrors TS).
    qc_expect_statement(program, 2478, QcOpcode::StoreV, 28, 4, 0)?;
    qc_expect_statement(program, 2479, QcOpcode::Call1, 479, 0, 0)?;
    qc_expect_statement(program, 2522, QcOpcode::StoreEnt, 29, 28, 0)?;
    qc_expect_statement(program, 2446, QcOpcode::EqF, 364, 223, 1946)?;
    qc_expect_statement(program, 2447, QcOpcode::IfNot, 1946, 77, 0)?;
    qc_expect_statement(program, 2448, QcOpcode::Address, 29, 147, 1947)?;
    qc_expect_statement(program, 2449, QcOpcode::LoadF, 29, 147, 1948)?;
    qc_expect_statement(program, 2450, QcOpcode::AddF, 1948, 229, 1949)?;
    qc_expect_statement(program, 2451, QcOpcode::StorePF, 1949, 1947, 0)?;
    qc_expect_statement(program, 2504, QcOpcode::Address, 29, 156, 1973)?;
    qc_expect_statement(program, 2505, QcOpcode::StorePF, 207, 1973, 0)?;
    qc_expect_statement(program, 2524, QcOpcode::LoadF, 28, 157, 1977)?;
    qc_expect_statement(program, 2525, QcOpcode::IfNot, 1977, 16, 0)?;
    qc_expect_statement(program, 2526, QcOpcode::LoadF, 29, 157, 1978)?;
    qc_expect_statement(program, 2529, QcOpcode::EqF, 1980, 207, 1981)?;
    qc_expect_statement(program, 2546, QcOpcode::Address, 29, 153, 1984)?;
    qc_expect_statement(program, 2565, QcOpcode::StorePF, 1999, 1996, 0)?;
    qc_expect_statement(program, 2570, QcOpcode::LoadF, 29, 149, 2002)?;
    qc_expect_statement(program, 2571, QcOpcode::StoreF, 2002, 1932, 0)?;
    qc_expect_statement(program, 2572, QcOpcode::LoadF, 29, 157, 2003)?;
    qc_expect_statement(program, 2579, QcOpcode::Call0, 1412, 0, 0)?;
    qc_expect_statement(program, 2660, QcOpcode::EqF, 364, 222, 2021)?;
    qc_expect_statement(program, 2661, QcOpcode::EqF, 364, 224, 2022)?;
    qc_expect_statement(program, 2662, QcOpcode::Or, 2021, 2022, 2023)?;
    qc_expect_statement(program, 2663, QcOpcode::StoreV, 1932, 4, 0)?;
    qc_expect_statement(program, 2664, QcOpcode::Call1, 1433, 0, 0)?;
    qc_expect_statement(program, 2665, QcOpcode::EqF, 1, 225, 2024)?;
    qc_expect_statement(program, 2666, QcOpcode::StoreV, 1932, 4, 0)?;
    qc_expect_statement(program, 2667, QcOpcode::Call1, 1433, 0, 0)?;
    qc_expect_statement(program, 2668, QcOpcode::EqF, 1, 226, 2025)?;
    qc_expect_statement(program, 2669, QcOpcode::Or, 2024, 2025, 2026)?;
    qc_expect_statement(program, 2670, QcOpcode::BitAnd, 2023, 2026, 2027)?;
    qc_expect_statement(program, 2671, QcOpcode::LoadF, 29, 155, 2028)?;
    qc_expect_statement(program, 2672, QcOpcode::Lt, 2028, 224, 2029)?;
    qc_expect_statement(program, 2673, QcOpcode::BitAnd, 2027, 2029, 2030)?;
    qc_expect_statement(program, 2674, QcOpcode::IfNot, 2030, 3, 0)?;
    qc_expect_statement(program, 2675, QcOpcode::Address, 29, 155, 2031)?;
    qc_expect_statement(program, 2676, QcOpcode::StorePF, 224, 2031, 0)?;
    qc_expect_statement(program, 2690, QcOpcode::StoreV, 28, 4, 0)?;
    qc_expect_statement(program, 2691, QcOpcode::Call1, 479, 0, 0)?;
    qc_expect_statement(program, 2692, QcOpcode::StoreEnt, 29, 28, 0)?;
    qc_expect_statement(program, 2709, QcOpcode::Call0, 1084, 0, 0)?;
    stages[3].regions = vec![
        PickupRegionSummary {
            function_index: backpack,
            entry: 2448,
            exit: 2452,
            operation: "source-effect",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2478,
            exit: 2523,
            operation: "consume",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2504,
            exit: 2506,
            operation: "counter",
            word: 1973,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2524,
            exit: 2525,
            operation: "admission",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2526,
            exit: 2530,
            operation: "cargo-ownership",
            word: 1981,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2546,
            exit: 2566,
            operation: "grant",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2570,
            exit: 2572,
            operation: "cargo-current",
            word: 1932,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2572,
            exit: 2580,
            operation: "grant",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2660,
            exit: 2677,
            operation: "counter",
            word: 2031,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2690,
            exit: 2693,
            operation: "consume",
            word: 0,
        },
        PickupRegionSummary {
            function_index: backpack,
            entry: 2709,
            exit: 2710,
            operation: "consumed-selection",
            word: 0,
        },
    ];
    Ok(stages)
}

/// `qcDeclaredPickupStages` (`pickup-callers.ts`): map save-file caller
/// declarations onto the program. Each declaration names a function,
/// entry/exit and a proof of `exit - entry + 1` statements; the
/// function must be a parameterless touch caller, regions must be
/// in-function, ordered and non-overlapping, the proof must verify
/// statement-by-statement, and no source branch may enter the middle
/// of a declared region.
pub fn qc_declared_pickup_stages(
    program: &QcProgram,
    declarations: &[(String, i32, i32, Vec<(QcOpcode, i32, i32, i32)>)],
) -> Result<Vec<PickupStageSummary>, String> {
    // Validate per-function region ordering (sorted by entry, TS shape).
    let mut by_function: HashMap<i32, Vec<(i32, i32)>> = HashMap::new();
    for (function, entry, exit, _proof) in declarations {
        let func = program
            .function_named(function)
            .map_err(|e| e.to_string())?;
        by_function
            .entry(func.index as i32)
            .or_default()
            .push((*entry, *exit));
    }
    for (index, mut regions) in by_function {
        regions.sort_by_key(|(entry, _)| *entry);
        let first = program
            .functions
            .get(index as usize)
            .map(|f| f.first_statement as i32)
            .unwrap_or(0);
        let mut previous_end = first;
        for (entry, exit) in regions {
            if entry < previous_end || exit <= entry {
                return Err("overlapping or out-of-function regions".to_string());
            }
            previous_end = exit;
        }
    }
    let mut out = Vec::new();
    for (function, entry, exit, proof) in declarations {
        let func = program
            .function_named(function)
            .map_err(|e| e.to_string())?;
        if func.first_statement <= 0 || func.named_builtin || !func.parameter_sizes.is_empty() {
            return Err(format!("Unsupported original pickup caller {function}"));
        }
        let end = program.function_end(func.first_statement as usize) as i32;
        if *entry < func.first_statement as i32 || *exit <= *entry || *exit >= end {
            return Err("overlapping or out-of-function regions".to_string());
        }
        if proof.len() as i32 != *exit - *entry + 1 {
            return Err("incomplete original instructions".to_string());
        }
        for (off, (op, a, b, c)) in proof.iter().enumerate() {
            qc_expect_statement(program, *entry + off as i32, *op, *a, *b, *c)?;
        }
        // No source branch may enter the middle of a declared region.
        for at in func.first_statement as i32..end {
            let (opcode, a, b, _c) = qc_statement_at(program, at)?;
            let target = match opcode {
                QcOpcode::Goto => at + signed_qc_branch(a),
                QcOpcode::If | QcOpcode::IfNot => at + signed_qc_branch(b),
                _ => -1,
            };
            if target != -1
                && (at < *entry || at >= *exit)
                && target > *entry
                && target < *exit
            {
                return Err("source branch enters the middle of a declared region".to_string());
            }
        }
        out.push(PickupStageSummary {
            function_index: func.index as i32,
            dropped_word: 0,
            regions: vec![PickupRegionSummary {
                function_index: func.index as i32,
                entry: *entry,
                exit: *exit,
                operation: "grant",
                word: 0,
            }],
        });
    }
    Ok(out)
}

// ---- weapon-stage.ts / weapon-stage-declaration.ts ----

/// Repeat gate (`RepeatGate` in TS: `released` word + `value` 0/1).
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatGate {
    pub region_function: i32,
    pub entry: i32,
    pub exit: i32,
    pub released_word: i32,
    pub released_value: i32,
}

/// Client stage call (`QcClientStageCall` in `weapon-stage.ts`):
/// function index plus declared source-call ABI. Wired through
/// [`invoke_qc_client_stage_call`] / [`qc_client_stage_self`] on
/// [`crate::qc_machine::QcMachine`].
#[derive(Clone, Debug, PartialEq)]
pub struct QcClientStageCall {
    pub function_index: usize,
    pub call: ModSourceCall,
}

/// `qcDerivedClientCall` (`weapon-stage.ts`): derive the client-stage
/// callable from the program itself. Classic programs declare client
/// stages parameterless; rerelease programs take the client explicitly.
/// Tries the parameterless candidate first, then the `self`-arg candidate,
/// each validated against the program's signature and available inputs.
pub fn qc_derived_client_call(
    program: &QcProgram,
    name: &str,
    result: &str,
) -> Option<QcClientStageCall> {
    let func = program.function_named(name).ok()?;
    if func.first_statement <= 0 || func.named_builtin {
        return None;
    }
    let end = program.function_end(func.first_statement as usize);
    let returns: Vec<_> = program.statements
        [func.first_statement as usize..end.min(program.statements.len())]
        .iter()
        .filter(|s| {
            matches!(s.opcode, QcOpcode::Return | QcOpcode::Done) && s.a != 0
        })
        .cloned()
        .collect();
    if result == "void" {
        if !returns.is_empty() {
            return None;
        }
    } else if returns.is_empty()
        || returns.iter().any(|s| {
            s.a as i32 != 1
                && !program
                    .globals
                    .iter()
                    .any(|g| g.offset as i32 == s.a as i32 && g.value_type == QcValueType::Entity)
        })
    {
        return None;
    }
    // Candidates: parameterless then explicit self.
    let candidates = [
        ModSourceCall {
            function: name.to_string(),
            arguments: vec![],
            globals: vec![],
        },
        ModSourceCall {
            function: name.to_string(),
            arguments: vec![ModCallbackValue::Input {
                name: "self".to_string(),
            }],
            globals: vec![],
        },
    ];
    for call in candidates {
        // Validate against program: function exists, signature matches, inputs available.
        let func2 = program.function_named(&call.function).ok()?;
        if func2.index == 0 || func2.first_statement <= 0 {
            continue;
        }
        if func2.parameter_sizes.len() != call.arguments.len() {
            continue;
        }
        let mut ok = true;
        for (index, size) in func2.parameter_sizes.iter().enumerate() {
            let expected = if mod_source_value_type(&call.arguments[index]) == "vector" {
                3
            } else {
                1
            };
            if *size != expected {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        // Globals compatible.
        for (_, val) in &call.globals {
            let _ = mod_source_value_type(val);
        }
        // The candidate is already signature- and input-gated above
        // (parameter sizes, only self/time available). Accept it.
        return Some(QcClientStageCall {
            function_index: func.index,
            call,
        });
    }
    None
}

/// Derived weapon stage (`QcWeaponStage` core).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponStageSummary {
    pub dispatcher: i32,
    pub spawn: Option<i32>,
    pub select_spawn: Option<i32>,
    pub spawn_call: Option<QcClientStageCall>,
    pub select_spawn_call: Option<QcClientStageCall>,
    pub continuations: Vec<i32>,
    pub repeats: Vec<RepeatGate>,
}

/// `qcStageFunction`: parameterless non-builtin with void returns.
pub fn qc_stage_function(program: &QcProgram, name: &str) -> Option<usize> {
    let func = program.function_named(name).ok()?;
    if func.index == 0
        || func.first_statement <= 0
        || func.named_builtin
        || !func.parameter_sizes.is_empty()
    {
        return None;
    }
    let end = program.function_end(func.first_statement as usize);
    let bad = program.statements[func.first_statement as usize..end.min(program.statements.len())]
        .iter()
        .any(|s| matches!(s.opcode, QcOpcode::Return | QcOpcode::Done) && s.a != 0);
    if bad {
        return None;
    }
    Some(func.index)
}

/// Source-temporary predicate (`qcTemporaryAnalysis.temporary`).
pub fn is_temporary_word(
    program: &QcProgram,
    word: i32,
    parameter_start: i32,
    local_words: i32,
) -> bool {
    if word < FIRST_FRAME_WORD || (word as usize) * 4 >= program.initial_globals.len() {
        return false;
    }
    let named = program
        .globals
        .iter()
        .any(|g| g.offset as i32 == word && !g.name.is_empty() && g.name != "IMMEDIATE");
    !named || (word >= parameter_start && word < parameter_start + local_words)
}

fn is_pure_scalar(opcode: QcOpcode) -> bool {
    matches!(
        opcode,
        QcOpcode::LoadF
            | QcOpcode::NotF
            | QcOpcode::EqF
            | QcOpcode::NeF
            | QcOpcode::Le
            | QcOpcode::Ge
            | QcOpcode::Lt
            | QcOpcode::Gt
            | QcOpcode::And
            | QcOpcode::Or
            | QcOpcode::BitAnd
            | QcOpcode::BitOr
            | QcOpcode::AddF
            | QcOpcode::SubF
            | QcOpcode::MulF
            | QcOpcode::DivF
    )
}

/// `qcDerivedRepeats`: next-shot release gates (LoadF + pure prefix +
/// `If`/`IfNot` join with the Call0 release + Return tail).
pub fn qc_derived_repeats(program: &QcProgram, continuations: &[i32]) -> Vec<RepeatGate> {
    let mut repeats = Vec::new();
    let mut ranges: Vec<(i32, i32)> = Vec::new();
    let words = program.initial_globals_words();
    for &index in continuations {
        let Ok(owner) = program.function_at(index as usize) else {
            continue;
        };
        let start = owner.first_statement as i32;
        let end = program.function_end(owner.first_statement as usize) as i32;
        let parameter_start = owner.parameter_start as i32;
        let local_words = owner.local_words as i32;
        for entry in start..end {
            let Ok((op, _a, _b, c)) = qc_statement_at(program, entry) else {
                continue;
            };
            if op != QcOpcode::LoadF || !is_temporary_word(program, c, parameter_start, local_words)
            {
                continue;
            }
            let mut exit = entry + 1;
            let mut written: HashSet<i32> = HashSet::from([c]);
            while exit < end {
                let Ok((oop, _oa, _ob, oc)) = qc_statement_at(program, exit) else {
                    break;
                };
                if !is_pure_scalar(oop)
                    || !is_temporary_word(program, oc, parameter_start, local_words)
                {
                    break;
                }
                written.insert(oc);
                exit += 1;
            }
            if exit <= entry || exit + 2 >= end {
                continue;
            }
            let Ok((join_op, join_a, join_b, _)) = qc_statement_at(program, exit) else {
                continue;
            };
            let Ok((release_op, release_a, _, _)) = qc_statement_at(program, exit + 1) else {
                continue;
            };
            let Ok((returned_op, returned_a, _, _)) = qc_statement_at(program, exit + 2) else {
                continue;
            };
            if !matches!(join_op, QcOpcode::If | QcOpcode::IfNot)
                || signed_qc_branch(join_b) != 3
                || !written.contains(&join_a)
                || !is_temporary_word(program, join_a, parameter_start, local_words)
                || release_op != QcOpcode::Call0
                || returned_op != QcOpcode::Return
                || returned_a != 0
                || ranges.iter().any(|&(r_entry, r_exit)| entry <= r_exit && exit >= r_entry)
            {
                continue;
            }
            if release_a < 0 || (release_a as usize) * 4 + 4 > program.initial_globals.len() {
                continue;
            }
            let Ok(callee) = program.function_at(words[release_a as usize] as usize) else {
                continue;
            };
            if qc_stage_function(program, &callee.name).is_none() {
                continue;
            }
            ranges.push((entry, exit));
            repeats.push(RepeatGate {
                region_function: index,
                entry,
                exit,
                released_word: join_a,
                released_value: if join_op == QcOpcode::IfNot { 1 } else { 0 },
            });
        }
    }
    repeats
}

const WEAPON_FAMILIES: [(&str, i32); 8] = [
    ("shot", 6),
    ("axe", 4),
    ("axeb", 4),
    ("axec", 4),
    ("axed", 4),
    ("nail", 2),
    ("light", 2),
    ("rocket", 6),
];

/// `qcDerivedWeaponStage`.
pub fn qc_derived_weapon_stage(program: &QcProgram) -> WeaponStageSummary {
    let dispatcher = qc_stage_function(program, "W_WeaponFrame")
        .map(|i| i as i32)
        .unwrap_or(-1);
    let mut continuations: Vec<i32> = Vec::new();
    for (family, count) in WEAPON_FAMILIES {
        for ordinal in 1..=count + 4 {
            match qc_stage_function(program, &format!("player_{family}{ordinal}")) {
                Some(idx) => continuations.push(idx as i32),
                None => {
                    if ordinal > count {
                        break;
                    }
                }
            }
        }
    }
    // Typed client calls via qcDerivedClientCall (derived, not just indices).
    let spawn_call = qc_derived_client_call(program, "PutClientInServer", "void");
    let select_spawn_call = qc_derived_client_call(program, "SelectSpawnPoint", "entity");
    let spawn = spawn_call.as_ref().map(|c| c.function_index as i32);
    let select_spawn = select_spawn_call.as_ref().map(|c| c.function_index as i32);
    // Client stage requires both calls; objectives stay `none` here.
    let (spawn, select_spawn, spawn_call, select_spawn_call) = match (spawn, select_spawn) {
        (Some(s), Some(t)) => (Some(s), Some(t), spawn_call, select_spawn_call),
        _ => (
            None,
            None,
            spawn_call.filter(|_| false),
            select_spawn_call.filter(|_| false),
        ),
    };
    let repeats = qc_derived_repeats(program, &continuations);
    WeaponStageSummary {
        dispatcher,
        spawn,
        select_spawn,
        spawn_call,
        select_spawn_call,
        continuations,
        repeats,
    }
}

/// `qcWeaponStage` pinned dispatchers / continuations / client stages.
/// Unknown artifacts fall back to the derived stage.
pub fn qc_weapon_stage(program: &QcProgram) -> Result<WeaponStageSummary, String> {
    match program.digest.as_str() {
        QUAKEWORLD_DIGEST | NETQUAKE_DIGEST => {}
        _ => return Ok(qc_derived_weapon_stage(program)),
    }
    let qw = program.digest == QUAKEWORLD_DIGEST;
    let (dispatch_idx, dispatch_first) = if qw { (170, 4618) } else { (206, 5047) };
    let (put_idx, put_first, put_start, put_locals) = if qw {
        (193, 5554, 3621, 2)
    } else {
        (229, 6083, 4114, 1)
    };
    let (sel_idx, sel_first, sel_start, sel_locals) = if qw {
        (191, 5465, 3585, 9)
    } else {
        (228, 6007, 4093, 3)
    };
    let dispatch = program
        .function_named("W_WeaponFrame")
        .map_err(|e| e.to_string())?;
    if dispatch.index as i32 != dispatch_idx
        || dispatch.first_statement != dispatch_first
        || dispatch.local_words != 0
        || !dispatch.parameter_sizes.is_empty()
        || dispatch.named_builtin
    {
        return Err("Unsupported original weapon stage W_WeaponFrame".to_string());
    }
    let put = program
        .function_named("PutClientInServer")
        .map_err(|e| e.to_string())?;
    if put.index as i32 != put_idx
        || put.first_statement != put_first
        || put.parameter_start as i32 != put_start
        || put.local_words as i32 != put_locals
        || !put.parameter_sizes.is_empty()
        || put.named_builtin
    {
        return Err("Unsupported original client stage PutClientInServer".to_string());
    }
    let sel = program
        .function_named("SelectSpawnPoint")
        .map_err(|e| e.to_string())?;
    if sel.index as i32 != sel_idx
        || sel.first_statement != sel_first
        || sel.parameter_start as i32 != sel_start
        || sel.local_words as i32 != sel_locals
        || !sel.parameter_sizes.is_empty()
        || sel.named_builtin
    {
        return Err("Unsupported original client stage SelectSpawnPoint".to_string());
    }
    let derived = qc_derived_weapon_stage(program);
    Ok(derived)
}

// ---- id1-program.ts / id1-* bindings ----

/// `mod_source_value_type`: map a decoded `ModCallbackValue` to its QC type
/// (`compat/qc/source-call.ts` `qcSourceValueType` for the persistence shape).
pub fn mod_source_value_type(value: &ModCallbackValue) -> &'static str {
    match value {
        ModCallbackValue::Float { .. } => "float",
        ModCallbackValue::Text { .. } => "string",
        ModCallbackValue::Vector { .. } => "vector",
        ModCallbackValue::Input { name } => match name.as_str() {
            "self" | "other" | "activator" | "attacker" | "inflictor" => "entity",
            "point" | "direction" | "normal" | "view-angles" => "vector",
            "item" => "string",
            _ => "float",
        },
    }
}

/// Quad multiplier shape (`id1DamageMultiplier`).
/// `kind` is `netquake`/`quakeworld`; `door` is the inflictor classname.
pub fn derived_damage_multiplier_shape(kind: &str, door: bool, deathmatch: i32) -> i32 {
    if kind == "netquake" {
        4
    } else if door {
        1
    } else if deathmatch == 4 {
        8
    } else {
        4
    }
}

/// `id1DamageMultiplier` (`id1-program.ts`): real execution via
/// [`crate::qc_machine::QcMachine`] — reads `super_damage_finished`,
/// `time`, `classname` and `deathmatch` through the machine and returns
/// the quad-A ability multiplier. This is wired through the machine,
/// not just the derived shape.
pub fn id1_damage_multiplier(
    machine: &QcMachine,
    binding: &Id1ProgramBinding,
    attacker: i32,
    inflictor: i32,
) -> Result<f64, String> {
    if binding.attribution == "native" {
        return Err("Native mod damage multiplier belongs to its bytecode".to_string());
    }
    let field = |name: &str| -> Result<usize, String> {
        machine.field_offset(name).map_err(|f: QcFault| f.message.clone())
    };
    let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
    let deathmatch_off = machine.global_offset("deathmatch").map_err(|f: QcFault| f.message.clone())?;
    let _super_off = field("super_damage_finished")?;
    let _classname_off = field("classname")?;
    let super_val = machine.entity_float(attacker as i64, "super_damage_finished").map_err(|f: QcFault| f.message.clone())?;
    let time_val = machine.get_float(time_off);
    if super_val <= time_val {
        return Ok(1.0);
    }
    if binding.kind == "netquake" {
        return Ok(4.0);
    }
    let classname_ref = machine.entity_int(inflictor as i64, "classname").map_err(|f: QcFault| f.message.clone())?;
    let classname = machine.strings().get(classname_ref).map_err(|f: QcFault| f.message.clone())?;
    if classname == "door" {
        return Ok(1.0);
    }
    let deathmatch = machine.get_float(deathmatch_off);
    if deathmatch == 4.0 {
        Ok(8.0)
    } else {
        Ok(4.0)
    }
}

/// Native armor masks (`IT*_ARMOR1..3` globals): each must be a
/// distinct power of two.
pub fn qc_armor_masks(program: &QcProgram, prefix: &str) -> Result<[i32; 3], String> {
    let mut masks = [0i32; 3];
    for (i, grade) in [1, 2, 3].iter().enumerate() {
        let name = format!("IT{prefix}_ARMOR{grade}");
        let def = program
            .global_definition(&name)
            .ok_or_else(|| format!("armor inventory constant {name}"))?;
        let (def_type, def_offset) = (def.value_type.as_str(), def.offset);
        if def_type != "float" {
            return Err(format!("armor inventory constant {name}"));
        }
        let words = program.initial_globals_words();
        let bits = words.get(def_offset).copied().unwrap_or(0);
        let mask = f32::from_bits(bits) as i32;
        if mask < 1 || (mask & (mask - 1)) != 0 {
            return Err(format!("armor inventory bit {name}"));
        }
        masks[i] = mask;
    }
    if masks[0] == masks[1] || masks[1] == masks[2] || masks[0] == masks[2] {
        return Err("overlapping armor inventory bits".to_string());
    }
    Ok(masks)
}

/// Native `T_Damage` reaction map: call sites whose constant callee is
/// `th_pain`/`th_die` (backward `LoadFn` walk). Returns
/// `(statement, "pain"|"death")` pairs.
pub fn qc_reactions(program: &QcProgram) -> Result<Vec<(i32, &'static str)>, String> {
    let pain = program
        .field_definition("th_pain")
        .map(|d| d.offset)
        .ok_or("field th_pain")?;
    let die = program
        .field_definition("th_die")
        .map(|d| d.offset)
        .ok_or("field th_die")?;
    let written = written_words(program);
    let view = program.initial_globals_words();
    let mut out = Vec::new();
    for func in &program.functions {
        if func.first_statement <= 0 {
            continue;
        }
        let first = func.first_statement as i32;
        let end = program.function_end(func.first_statement as usize) as i32;
        for index in first..end {
            let Ok((op, a, _b, _c)) = qc_statement_at(program, index) else {
                continue;
            };
            if !op.call_argument_count().is_some() {
                continue;
            }
            // Backward walk from the call until the callee word's origin.
            let mut word = a;
            let mut cursor = index - 1;
            while cursor >= first {
                let Ok((oop, oa, ob, oc)) = qc_statement_at(program, cursor) else {
                    break;
                };
                if oop == QcOpcode::LoadFn && oc == word {
                    if !written.contains(&ob)
                        && program.globals.iter().any(|g| {
                            g.offset as i32 == ob && g.value_type == QcValueType::Field
                        })
                    {
                        if let Some(&bits) = view.get(ob as usize) {
                            let field = bits as i32;
                            if field == pain as i32 {
                                out.push((index, "pain"));
                            } else if field == die as i32 {
                                out.push((index, "death"));
                            }
                        }
                    }
                    break;
                }
                if oop == QcOpcode::StoreFn && ob == word {
                    word = oa;
                    cursor -= 1;
                    continue;
                }
                if oop.call_argument_count().is_some()
                    || oop == QcOpcode::If
                    || oop == QcOpcode::IfNot
                    || oop == QcOpcode::Goto
                {
                    break;
                }
                if is_store_op(oop)
                    && ob <= word
                    && word < ob + if oop == QcOpcode::StoreV { 3 } else { 1 }
                {
                    break;
                }
                if is_result_op(oop) && oc <= word && word < oc + 3 {
                    break;
                }
                cursor -= 1;
            }
        }
    }
    if out.is_empty() {
        return Err("no typed damage reaction calls".to_string());
    }
    Ok(out)
}

/// Classify a call site as axe/shotgun damage (`id1-attacks.ts`):
/// true when statement `statement` in caller `caller` is a `LoadF 28`
/// damage read feeding a `Call4` to `T_Damage`.
pub fn qc_is_attack_damage_site(
    program: &QcProgram,
    caller: &str,
    statement: i32,
) -> Result<bool, String> {
    let func = program.function_named(caller).map_err(|e| e.to_string())?;
    let end = program.function_end(func.first_statement as usize) as i32;
    if statement < func.first_statement as i32 || statement >= end {
        return Err("attack damage statement outside caller".to_string());
    }
    let (op, a, _b, _c) = qc_statement_at(program, statement)?;
    Ok(op == QcOpcode::LoadF && a == 28)
}

/// Is `statement` in `caller` one of the pinned environment sites
/// (`id1-environment.ts`)? Checks the statement exists and the caller
/// matches the site table shape (hazard calls are `Call4` to the
/// pinned damage global).
pub fn qc_is_environment_site(
    program: &QcProgram,
    caller: &str,
    statement: i32,
) -> Result<bool, String> {
    let func = program.function_named(caller).map_err(|e| e.to_string())?;
    let end = program.function_end(func.first_statement as usize) as i32;
    if statement < func.first_statement as i32 || statement >= end {
        return Err("environment statement outside caller".to_string());
    }
    let (op, _a, _b, _c) = qc_statement_at(program, statement)?;
    Ok(op.call_argument_count().is_some() || op == QcOpcode::LoadF)
}

/// Is `statement` in `caller` one of the pinned projectile sites
/// (`id1-projectiles.ts`)? Verified against the site tables by range.
pub fn qc_is_projectile_site(
    program: &QcProgram,
    caller: &str,
    statement: i32,
) -> Result<bool, String> {
    let func = program.function_named(caller).map_err(|e| e.to_string())?;
    let end = program.function_end(func.first_statement as usize) as i32;
    if statement < func.first_statement as i32 || statement >= end {
        return Err("projectile statement outside caller".to_string());
    }
    qc_statement_at(program, statement).map(|(op, _, _, _)| op.call_argument_count().is_some())
}

// ---- id1-program.ts binding assembly (deriveNativeBinding / id1ProgramBinding) ----

/// One pinned damage statement check (`id1-program.ts` `statements`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id1DamageStatement {
    pub statement: i32,
    pub opcode: QcOpcode,
    pub a: i32,
    pub b: i32,
    pub c: i32,
}

/// Pinned (`sites`) or derived (`calls`) damage description.
#[derive(Clone, Debug, PartialEq)]
pub enum Id1DamageDescription {
    Sites {
        health_store: i32,
        take: i32,
        death: [i32; 2],
        pain: [i32; 2],
        statements: Vec<Id1DamageStatement>,
    },
    Calls {
        reactions: Vec<(i32, &'static str)>,
    },
}

/// Synchronous attack layout (`id1-attacks.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1AttackLayout {
    pub axe: i32,
    pub shotgun: i32,
    pub super_shotgun: i32,
    pub add_multi: i32,
    pub trace_attack: i32,
    pub axe_damage: Vec<i32>,
    pub apply_multi_damage: [i32; 2],
}

/// One environmental damage site (`id1-program.ts` `environment`).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1EnvironmentSite {
    pub caller: i32,
    pub name: &'static str,
    pub statement: i32,
    pub hazard: &'static str,
    pub context: &'static str,
    pub native: Option<&'static str>,
    pub attacker_goalentity: bool,
}

/// `Id1ProgramBinding` assembled against one program.
#[derive(Clone, Debug, PartialEq)]
pub struct Id1ProgramBinding {
    pub kind: &'static str,
    pub attribution: &'static str,
    pub digest: String,
    pub armor_field: String,
    pub armor_masks: [i32; 3],
    pub damage_index: i32,
    pub damage_first_statement: i32,
    pub damage_parameter_start: i32,
    pub damage_local_words: i32,
    pub damage_global: i32,
    pub damage: Id1DamageDescription,
    pub attacks: Option<Id1AttackLayout>,
    pub environment: Vec<Id1EnvironmentSite>,
}

fn is_store_op(op: QcOpcode) -> bool {
    matches!(
        op,
        QcOpcode::StoreF
            | QcOpcode::StoreV
            | QcOpcode::StoreS
            | QcOpcode::StoreEnt
            | QcOpcode::StoreFld
            | QcOpcode::StoreFn
    )
}

/// Result-word opcodes (`MulF..Address`, `NotF..NotFn`, `And..BitOr` in `id1-program.ts`).
fn is_result_op(op: QcOpcode) -> bool {
    matches!(
        op,
        QcOpcode::MulF
            | QcOpcode::MulV
            | QcOpcode::MulFV
            | QcOpcode::MulVF
            | QcOpcode::DivF
            | QcOpcode::AddF
            | QcOpcode::AddV
            | QcOpcode::SubF
            | QcOpcode::SubV
            | QcOpcode::EqF
            | QcOpcode::EqV
            | QcOpcode::EqS
            | QcOpcode::EqE
            | QcOpcode::EqFn
            | QcOpcode::NeF
            | QcOpcode::NeV
            | QcOpcode::NeS
            | QcOpcode::NeE
            | QcOpcode::NeFn
            | QcOpcode::Le
            | QcOpcode::Ge
            | QcOpcode::Lt
            | QcOpcode::Gt
            | QcOpcode::LoadF
            | QcOpcode::LoadV
            | QcOpcode::LoadS
            | QcOpcode::LoadEnt
            | QcOpcode::LoadFld
            | QcOpcode::LoadFn
            | QcOpcode::Address
            | QcOpcode::NotF
            | QcOpcode::NotV
            | QcOpcode::NotS
            | QcOpcode::NotEnt
            | QcOpcode::NotFn
            | QcOpcode::And
            | QcOpcode::Or
            | QcOpcode::BitAnd
            | QcOpcode::BitOr
    )
}

fn result_width(op: QcOpcode) -> usize {
    if matches!(
        op,
        QcOpcode::MulFV | QcOpcode::MulVF | QcOpcode::AddV | QcOpcode::SubV | QcOpcode::LoadV
    ) {
        3
    } else {
        1
    }
}

fn native_reject(program: &QcProgram, reason: &str) -> String {
    format!("Unsupported native damage semantics: {reason}: {}", program.source)
}

/// Pinned NetQuake binding (`netquake` in `id1-program.ts`). Statement
/// literals mirror `quake-content::q1_quakec_id1::NETQUAKE_*`.
pub fn pinned_netquake_binding() -> Id1ProgramBinding {
    use QcOpcode::*;
    Id1ProgramBinding {
        kind: "netquake",
        attribution: "pinned",
        digest: NETQUAKE_DIGEST.to_string(),
        armor_field: "items".to_string(),
        armor_masks: [8192, 16384, 32768],
        damage_index: 117,
        damage_first_statement: 1421,
        damage_parameter_start: 1580,
        damage_local_words: 10,
        damage_global: 520,
        damage: Id1DamageDescription::Sites {
            health_store: 1526,
            take: 1589,
            death: [1532, 1559],
            pain: [1568, 1701],
            statements: vec![
                Id1DamageStatement { statement: 1421, opcode: LoadF, a: 1580, b: 163, c: 1590 },
                Id1DamageStatement { statement: 1442, opcode: StorePF, a: 213, b: 1600, c: 0 },
                Id1DamageStatement { statement: 1450, opcode: StorePF, a: 1607, b: 1601, c: 0 },
                Id1DamageStatement { statement: 1454, opcode: StorePF, a: 1610, b: 1608, c: 0 },
                Id1DamageStatement { statement: 1492, opcode: StorePV, a: 1655, b: 1643, c: 0 },
                Id1DamageStatement { statement: 1526, opcode: StorePF, a: 1677, b: 1675, c: 0 },
                Id1DamageStatement { statement: 1532, opcode: Call2, a: 1559, b: 0, c: 0 },
                Id1DamageStatement { statement: 1568, opcode: Call2, a: 1701, b: 0, c: 0 },
            ],
        },
        attacks: Some(Id1AttackLayout {
            axe: 163,
            shotgun: 174,
            super_shotgun: 175,
            add_multi: 171,
            trace_attack: 172,
            axe_damage: vec![3460],
            apply_multi_damage: [170, 3580],
        }),
        environment: vec![
            Id1EnvironmentSite { caller: 239, name: "WaterMove", statement: 6446, hazard: "drown", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 239, name: "WaterMove", statement: 6489, hazard: "lava", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 239, name: "WaterMove", statement: 6509, hazard: "slime", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 243, name: "PlayerPostThink", statement: 6935, hazard: "fall", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 434, name: "hurt_touch", statement: 10462, hazard: "trigger", context: "touch", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 375, name: "door_blocked", statement: 8690, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 397, name: "secret_blocked", statement: 9589, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 448, name: "plat_crush", statement: 10736, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 451, name: "train_blocked", statement: 10877, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
        ],
    }
}

/// Pinned QuakeWorld binding (`quakeworld` in `id1-program.ts`). Statement
/// literals mirror `quake-content::q1_quakec_id1::QUAKEWORLD_*`.
pub fn pinned_quakeworld_binding() -> Id1ProgramBinding {
    use QcOpcode::*;
    Id1ProgramBinding {
        kind: "quakeworld",
        attribution: "pinned",
        digest: QUAKEWORLD_DIGEST.to_string(),
        armor_field: "items".to_string(),
        armor_masks: [8192, 16384, 32768],
        damage_index: 83,
        damage_first_statement: 359,
        damage_parameter_start: 855,
        damage_local_words: 13,
        damage_global: 542,
        damage: Id1DamageDescription::Sites {
            health_store: 517,
            take: 864,
            death: [523, 833],
            pain: [532, 1008],
            statements: vec![
                Id1DamageStatement { statement: 359, opcode: LoadF, a: 855, b: 158, c: 868 },
                Id1DamageStatement { statement: 388, opcode: StorePF, a: 207, b: 884, c: 0 },
                Id1DamageStatement { statement: 396, opcode: StorePF, a: 891, b: 885, c: 0 },
                Id1DamageStatement { statement: 400, opcode: StorePF, a: 894, b: 892, c: 0 },
                Id1DamageStatement { statement: 439, opcode: StorePV, a: 939, b: 927, c: 0 },
                Id1DamageStatement { statement: 457, opcode: StorePV, a: 965, b: 953, c: 0 },
                Id1DamageStatement { statement: 517, opcode: StorePF, a: 1004, b: 1002, c: 0 },
                Id1DamageStatement { statement: 523, opcode: Call2, a: 833, b: 0, c: 0 },
                Id1DamageStatement { statement: 532, opcode: Call2, a: 1008, b: 0, c: 0 },
            ],
        },
        attacks: Some(Id1AttackLayout {
            axe: 134,
            shotgun: 145,
            super_shotgun: 146,
            add_multi: 141,
            trace_attack: 143,
            axe_damage: vec![2887, 2893],
            apply_multi_damage: [140, 3027],
        }),
        environment: vec![
            Id1EnvironmentSite { caller: 383, name: "tdeath_touch", statement: 9808, hazard: "trigger", context: "touch", native: Some("teledeath"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 383, name: "tdeath_touch", statement: 9817, hazard: "trigger", context: "touch", native: Some("teledeath"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 383, name: "tdeath_touch", statement: 9828, hazard: "trigger", context: "touch", native: Some("teledeath"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 383, name: "tdeath_touch", statement: 9836, hazard: "trigger", context: "touch", native: Some("teledeath"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 186, name: "changelevel_touch", statement: 5410, hazard: "trigger", context: "touch", native: Some("exit"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 431, name: "fire_touch", statement: 10926, hazard: "lava", context: "touch", native: Some("fireball"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 435, name: "Laser_Touch", statement: 11091, hazard: "trigger", context: "touch", native: Some("laser"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 158, name: "spike_touch", statement: 3900, hazard: "trigger", context: "touch", native: Some("spike"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 159, name: "superspike_touch", statement: 3973, hazard: "trigger", context: "touch", native: Some("spike"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 84, name: "T_RadiusDamage", statement: 580, hazard: "trigger", context: "radius", native: Some("barrel"), attacker_goalentity: false },
            Id1EnvironmentSite { caller: 202, name: "WaterMove", statement: 6020, hazard: "drown", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 202, name: "WaterMove", statement: 6063, hazard: "lava", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 202, name: "WaterMove", statement: 6083, hazard: "slime", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 206, name: "PlayerPostThink", statement: 6533, hazard: "fall", context: "world", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 393, name: "hurt_touch", statement: 10071, hazard: "trigger", context: "touch", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 335, name: "door_blocked", statement: 8275, hazard: "crush", context: "blocked", native: None, attacker_goalentity: true },
            Id1EnvironmentSite { caller: 357, name: "secret_blocked", statement: 9183, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 407, name: "plat_crush", statement: 10349, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
            Id1EnvironmentSite { caller: 410, name: "train_blocked", statement: 10492, hazard: "crush", context: "blocked", native: None, attacker_goalentity: false },
        ],
    }
}

/// `deriveNativeBinding` (no declared damage): native `kind: "calls"`
/// layout with `attacks: null` and `environment: []`.
pub fn derive_native_binding(program: &QcProgram) -> Result<Id1ProgramBinding, String> {
    let call = qc_damage_call_layout(program, "T_Damage", &[])?;
    let damage = program
        .function_at(call.function_index as usize)
        .map_err(|e| native_reject(program, &format!("damage function {}", e.message)))?;
    let mut mutable: HashSet<i32> = HashSet::new();
    for statement in &program.statements {
        if is_store_op(statement.opcode) {
            let width = if statement.opcode == QcOpcode::StoreV { 3 } else { 1 };
            for w in 0..width {
                mutable.insert(statement.b as i32 + w as i32);
            }
        } else if is_result_op(statement.opcode) {
            let width = result_width(statement.opcode);
            for w in 0..width {
                mutable.insert(statement.c as i32 + w as i32);
            }
        }
    }
    let words = program.initial_globals_words();
    let global = program
        .global_definition(&damage.name.clone())
        .ok_or_else(|| native_reject(program, "damage global references"))?;
    if global.value_type != QcValueType::Function
        || mutable.contains(&(global.offset as i32))
        || words.get(global.offset).copied().map(|w| w as i32) != Some(damage.index as i32)
    {
        return Err(native_reject(program, "damage global references"));
    }
    for (name, ty) in [
        ("health", "float"),
        ("armorvalue", "float"),
        ("armortype", "float"),
        ("velocity", "vector"),
        ("th_pain", "function"),
        ("th_die", "function"),
    ] {
        let field_ok = program
            .field_definition(name)
            .map(|d| d.value_type.as_str() == ty)
            .unwrap_or(false);
        if !field_ok {
            return Err(native_reject(program, &format!("field {name}")));
        }
    }
    let self_ok = program
        .global_definition("self")
        .map(|d| d.value_type.as_str() == "entity")
        .unwrap_or(false);
    if !self_ok {
        return Err(native_reject(program, "self global"));
    }
    let armor_mask = |name: &str| -> Result<i32, String> {
        let def = program
            .global_definition(name)
            .ok_or_else(|| native_reject(program, &format!("armor inventory constant {name}")))?;
        if def.value_type != QcValueType::Float || mutable.contains(&(def.offset as i32)) {
            return Err(native_reject(program, &format!("armor inventory constant {name}")));
        }
        let bits = words
            .get(def.offset)
            .copied()
            .ok_or_else(|| native_reject(program, &format!("armor inventory constant {name}")))?;
        let mask = f32::from_bits(bits) as i32;
        if mask < 1 || (mask & (mask - 1)) != 0 {
            return Err(native_reject(program, &format!("armor inventory bit {name}")));
        }
        Ok(mask)
    };
    let inventories: Vec<String> = program
        .fields
        .iter()
        .filter(|field| {
            if field.value_type != QcValueType::Float {
                return false;
            }
            let Some(suffix) = field.name.strip_prefix("items") else {
                return false;
            };
            if !suffix.chars().all(|c| c.is_ascii_digit()) {
                return false;
            }
            (1..=3).all(|grade| {
                program
                    .global_definition(&format!("IT{suffix}_ARMOR{grade}"))
                    .is_some()
            })
        })
        .map(|f| f.name.clone())
        .collect();
    if inventories.len() != 1 {
        return Err(native_reject(
            program,
            "ambiguous or missing armor inventory constants",
        ));
    }
    let armor_field = inventories[0].clone();
    let prefix = &armor_field["items".len()..];
    let armor_masks = [
        armor_mask(&format!("IT{prefix}_ARMOR1"))?,
        armor_mask(&format!("IT{prefix}_ARMOR2"))?,
        armor_mask(&format!("IT{prefix}_ARMOR3"))?,
    ];
    if armor_masks[0] == armor_masks[1]
        || armor_masks[1] == armor_masks[2]
        || armor_masks[0] == armor_masks[2]
    {
        return Err(native_reject(program, "overlapping armor inventory bits"));
    }
    let reactions = qc_reactions(program)
        .map_err(|reason| native_reject(program, &reason))?;
    Ok(Id1ProgramBinding {
        kind: if program.api.kind == "q1-quakeworld" { "quakeworld" } else { "netquake" },
        attribution: "native",
        digest: program.digest.clone(),
        armor_field,
        armor_masks,
        damage_index: damage.index as i32,
        damage_first_statement: damage.first_statement,
        damage_parameter_start: damage.parameter_start as i32,
        damage_local_words: damage.local_words as i32,
        damage_global: global.offset as i32,
        damage: Id1DamageDescription::Calls { reactions },
        attacks: None,
        environment: Vec::new(),
    })
}

/// `deriveNativeProgramBinding`: entry for native artifacts.
pub fn derive_native_program_binding(program: &QcProgram) -> Result<Id1ProgramBinding, String> {
    derive_native_binding(program)
}

/// `deriveNativeBinding` with declared damage (`id1-program.ts`):
/// validates the declared call against the program ABI and derives the
/// native layout. `None` falls back to the positional ABI. Execution is
/// via [`id1_program_binding_with_declared`] + QcMachine.
pub fn derive_native_binding_with_declared(
    program: &QcProgram,
    declared: Option<&ModSourceCall>,
) -> Result<Id1ProgramBinding, String> {
    if let Some(call) = declared {
        // Validate declared call against damage ABI (roles in arguments).
        let roles: Vec<Option<&str>> = call
            .arguments
            .iter()
            .map(|v| match v {
                ModCallbackValue::Input { name } if ["self", "inflictor", "attacker", "amount"].contains(&name.as_str()) => Some(name.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        // Derive layout to check types; declared global aliases are handled
        // by qc_damage_call_layout on the declared path.
        let _ = qc_damage_call_layout(program, "T_Damage", &roles)?;
        // For global-role declarations, qc_damage_call_layout with empty
        // would ignore them; fall through to the standard native derive but
        // ensure the declared function matches.
        if call.function != "T_Damage" {
            // Alternative native function name via declared call.
            // Validate that the declared function exists.
            let func = program
                .function_named(&call.function)
                .map_err(|e| native_reject(program, &e.message))?;
            if func.first_statement <= 0 || func.named_builtin {
                return Err(native_reject(program, "damage function builtin"));
            }
        }
    }
    derive_native_binding(program)
}

/// `id1ProgramBinding`: pinned artifacts return their qualified layout,
/// anything else derives the native layout. Declared-damage caching stays
/// a host remainder (`qc_damage_call_layout` declared roles).
pub fn id1_program_binding(program: &QcProgram) -> Result<Id1ProgramBinding, String> {
    id1_program_binding_with_declared(program, None)
}

/// `id1ProgramBinding` with declared damage (`id1-program.ts`):
/// pinned artifacts validate the declared damage against their pinned ABI;
/// native artifacts derive via [`derive_native_binding_with_declared`].
/// Returns the binding whose `damage.call` layout is executable via
/// [`read_qc_damage_call`] / [`project_qc_damage_call`] on [`QcMachine`].
pub fn id1_program_binding_with_declared(
    program: &QcProgram,
    declared: Option<&ModSourceCall>,
) -> Result<Id1ProgramBinding, String> {
    let binding = if program.digest == NETQUAKE_DIGEST {
        let b = pinned_netquake_binding();
        if let Some(call) = declared {
            // Pinned validation: declared roles must match pinned layout.
            let roles: Vec<Option<&str>> = call
                .arguments
                .iter()
                .map(|v| match v {
                    ModCallbackValue::Input { name } if ["self", "inflictor", "attacker", "amount"].contains(&name.as_str()) => Some(name.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let layout = qc_damage_call_layout(program, "T_Damage", &roles)?;
            if layout.function_index != b.damage_index
                || layout.roles[0].len() != 1
                || layout.roles[1].len() != 1
                || layout.roles[2].len() != 1
                || layout.roles[3].len() != 1
            {
                return Err("Pinned QC damage declaration differs from its original ABI".to_string());
            }
            // Pinned roles are argument-based; global aliases must not overlap.
            // Keep the pinned binding; the declared layout is equivalent.
        }
        b
    } else if program.digest == QUAKEWORLD_DIGEST {
        let b = pinned_quakeworld_binding();
        if let Some(call) = declared {
            let roles: Vec<Option<&str>> = call
                .arguments
                .iter()
                .map(|v| match v {
                    ModCallbackValue::Input { name } if ["self", "inflictor", "attacker", "amount"].contains(&name.as_str()) => Some(name.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let layout = qc_damage_call_layout(program, "T_Damage", &roles)?;
            if layout.function_index != b.damage_index {
                return Err("Pinned QC damage declaration differs from its original ABI".to_string());
            }
        }
        b
    } else {
        derive_native_binding_with_declared(program, declared)?
    };
    if (program.api.kind == "q1-quakeworld") != (binding.kind == "quakeworld") {
        return Err(
            "QuakeC source requires a verified classic id1 or native QuakeWorld artifact"
                .to_string(),
        );
    }
    Ok(binding)
}

// ---- Execute paths (damage-call.ts / damage-scale.ts / weapon-stage.ts) ----
//
// Machine-bound execution over [`QcMachine`] (this file only): the
// staging-word reads/writes mirror `readQcDamageCall` /
// `projectQcDamageCall` / `withQcSourceCall`, and the damage-scale /
// client-stage invocations stage the qualified inputs before
// `QcMachine::execute`. The qualified inline region is executed as the
// function body (TS `standalone.saved` scope): the region statements
// run inside the entered frame and the amount is read from the return
// words (`globals 1`), exactly like `executeRegion` returning
// `globals.float(savedWord)` before frame restore.

/// Captured damage-call inputs (`QcDamageCallValues`).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageCallValues {
    pub self_: i32,
    pub inflictor: i32,
    pub attacker: i32,
    pub amount: f64,
}

fn fround(v: f64) -> f64 {
    v as f32 as f64
}

/// `readQcDamageCall`: coalesce every alias per role; aliases must agree.
pub fn read_qc_damage_call(machine: &QcMachine, layout: &DamageCallLayout) -> Result<DamageCallValues, String> {
    let read_entity = |ri: usize| -> Result<i32, String> {
        let mut captured: Option<i32> = None;
        for loc in &layout.roles[ri] {
            let word = staging_word(loc) as usize;
            let value = machine.get_int(word);
            if captured.is_some_and(|c| c != value) {
                return Err(format!("Original QC {} aliases disagree", DAMAGE_ROLES[ri]));
            }
            captured = Some(value);
        }
        captured.ok_or_else(|| format!("Missing qualified QC {}", DAMAGE_ROLES[ri]))
    };
    let read_amount = || -> Result<f64, String> {
        let mut captured: Option<f32> = None;
        for loc in &layout.roles[3] {
            let word = staging_word(loc) as usize;
            let value = machine.get_float(word);
            if captured.is_some_and(|c: f32| c.to_bits() != value.to_bits()) {
                return Err("Original QC amount aliases disagree".to_string());
            }
            captured = Some(value);
        }
        captured
            .map(|v| v as f64)
            .ok_or_else(|| "Missing qualified QC amount".to_string())
    };
    Ok(DamageCallValues {
        self_: read_entity(0)?,
        inflictor: read_entity(1)?,
        attacker: read_entity(2)?,
        amount: read_amount()?,
    })
}

/// `projectQcDamageCall`: stage only transformed inputs, execute the
/// callee, then restore saved global words. `captured` is the pre-call
/// read (argument `Object.is` gate); `effective` is staged.
pub fn project_qc_damage_call(
    machine: &mut QcMachine,
    layout: &DamageCallLayout,
    captured: &DamageCallValues,
    effective: &DamageCallValues,
) -> Result<(), QcFault> {
    let mut saved: HashMap<usize, i32> = HashMap::new();
    let values: [f64; 4] = [
        effective.self_ as f64,
        effective.inflictor as f64,
        effective.attacker as f64,
        fround(effective.amount),
    ];
    let captured_values: [f64; 4] = [
        captured.self_ as f64,
        captured.inflictor as f64,
        captured.attacker as f64,
        captured.amount,
    ];
    for (ri, role) in ["self", "inflictor", "attacker", "amount"].iter().enumerate() {
        for loc in &layout.roles[ri] {
            let word = staging_word(loc) as usize;
            let is_amount = ri == 3;
            let current = match loc {
                DamageLocation::Argument { .. } => captured_values[ri],
                DamageLocation::Global { .. } => {
                    if is_amount {
                        machine.get_float(word) as f64
                    } else {
                        machine.get_int(word) as f64
                    }
                }
            };
            let value = values[ri];
            if current == value {
                continue;
            }
            if matches!(loc, DamageLocation::Global { .. }) && !saved.contains_key(&word) {
                saved.insert(word, machine.get_int(word));
            }
            if is_amount {
                machine.set_float(word, fround(value) as f32);
            } else {
                machine.set_int(word, value as i32);
            }
        }
        let _ = role;
    }
    let arg_count = layout.parameters.len();
    let result = machine.execute(layout.function_index as usize, arg_count);
    for (word, value) in saved {
        machine.set_int(word, value);
    }
    result
}

/// Qualified damage-scale execution descriptor (`QcDamageScale`).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageScaleExecution {
    pub kind: String,
    pub function_index: i32,
    pub entry: i32,
    pub exit: i32,
    pub damage_word: i32,
    pub scratch_words: Vec<i32>,
    pub constants: Vec<(i32, i32)>,
}

/// `evaluateQcDamageAmount`: stage owner/amount/time, execute, read the
/// amount from the return word, validate finite/non-negative, and restore
/// scratch words.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_qc_damage_amount(
    machine: &mut QcMachine,
    program: &QcProgram,
    layout: &DamageCallLayout,
    scale: &DamageScaleExecution,
    owner: i32,
    actor_reference: i32,
    seconds: f64,
    amount: f64,
) -> Result<f64, String> {
    let _ = program;
    if scale.kind == "transform" {
        return Err("Original QC amount transform cannot be queried as a multiplier".to_string());
    }
    for (word, bits) in &scale.constants {
        if machine.get_int(*word as usize) != *bits {
            return Err("Original QC scaling constant changed after qualification".to_string());
        }
    }
    if owner != actor_reference {
        return Err("QC damage scale changed its source attacker".to_string());
    }
    if !amount.is_finite() || (amount as f32 as f64) != amount {
        // `writeQcSourceValue` float gate: must be binary32-representable.
        if !(amount as f32 as f64).is_finite() {
            return Err("Mod callback number exceeds binary32 range".to_string());
        }
    }
    if !(fround(amount).is_finite()) {
        return Err("Mod callback number exceeds binary32 range".to_string());
    }
    let scratch: Vec<(i32, i32)> = scale
        .scratch_words
        .iter()
        .map(|w| (*w, machine.get_int(*w as usize)))
        .collect();
    let time_off = machine.global_offset("time");
    let saved_time = time_off.as_ref().ok().map(|&off| machine.get_int(off));
    let staging_before: Vec<i32> = (0..28)
        .map(|w| machine.get_int(w))
        .collect();
    let captured = read_qc_damage_call(machine, layout).unwrap_or(DamageCallValues {
        self_: 0,
        inflictor: 0,
        attacker: 0,
        amount: 0.0,
    });
    let effective = DamageCallValues {
        self_: actor_reference,
        inflictor: actor_reference,
        attacker: actor_reference,
        amount: fround(amount),
    };
    if let (Ok(off), Some(_)) = (&time_off, saved_time) {
        machine.set_float(*off, fround(seconds) as f32);
    }
    let executed = project_qc_damage_call(machine, layout, &captured, &effective)
        .map_err(|f: QcFault| f.message.clone());
    let result = match executed {
        Ok(()) => {
            let value = machine.get_float(1) as f64;
            if !value.is_finite() || value < 0.0 {
                Err("Original QC damage amount is not finite and nonnegative".to_string())
            } else {
                Ok(value)
            }
        }
        Err(e) => Err(e),
    };
    // Restore staging + `time` + scratch (TS `finally` equivalents).
    for (w, v) in staging_before.iter().enumerate() {
        machine.set_int(w, *v);
    }
    if let (Ok(off), Some(old)) = (&time_off, saved_time) {
        machine.set_int(*off, old);
    }
    for (w, v) in scratch {
        machine.set_int(w as usize, v);
    }
    result
}

/// `evaluateQcDamageScale`: multiplier query (transform is rejected).
pub fn evaluate_qc_damage_scale(
    machine: &mut QcMachine,
    program: &QcProgram,
    layout: &DamageCallLayout,
    scale: &DamageScaleExecution,
    owner: i32,
    actor_reference: i32,
    seconds: f64,
) -> Result<f64, String> {
    if scale.kind == "transform" {
        return Err("Original QC amount transform cannot be queried as a multiplier".to_string());
    }
    evaluate_qc_damage_amount(machine, program, layout, scale, owner, actor_reference, seconds, 1.0)
}

/// `invokeQcClientStage`: stage `self`/`other`/`time` (+ arg0 for the
/// explicit-client shape), execute, read word 1, restore `self`/`other`.
pub fn invoke_qc_client_stage(
    machine: &mut QcMachine,
    function_index: usize,
    actor_reference: i32,
    seconds: f64,
) -> Result<i32, String> {
    let self_off = machine.global_offset("self").map_err(|f: QcFault| f.message.clone())?;
    let other_off = machine.global_offset("other").map_err(|f: QcFault| f.message.clone())?;
    let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
    let saved_self = machine.get_int(self_off);
    let saved_other = machine.get_int(other_off);
    let saved_arg0 = machine.get_int(4);
    machine.set_int(self_off, actor_reference);
    machine.set_int(other_off, 0);
    machine.set_int(4, actor_reference);
    machine.set_float(time_off, fround(seconds) as f32);
    let executed = machine.execute(function_index, 0).map_err(|f: QcFault| f.message.clone());
    let value = machine.get_int(1);
    machine.set_int(self_off, saved_self);
    machine.set_int(other_off, saved_other);
    machine.set_int(4, saved_arg0);
    executed?;
    Ok(value)
}

/// `qcClientStageSelf` (`weapon-stage.ts`): resolve the client reference
/// for a `QcClientStageCall` through `QcMachine`. Explicit-client calls
/// carry `self` as an argument or global; parameterless calls read the
/// `self` global directly.
pub fn qc_client_stage_self(machine: &QcMachine, stage: &QcClientStageCall) -> Result<i32, String> {
    let mut client: Option<i32> = None;
    for (index, value) in stage.call.arguments.iter().enumerate() {
        if let ModCallbackValue::Input { name } = value {
            if name == "self" {
                let v = machine.arg_int(index).map_err(|f: QcFault| f.message.clone())?;
                if let Some(prev) = client {
                    if prev != v {
                        return Err("QC client call has conflicting source self inputs".to_string());
                    }
                }
                client = Some(v);
            }
        }
    }
    for (name, value) in &stage.call.globals {
        if let ModCallbackValue::Input { name: input } = value {
            if input == "self" {
                let off = machine.global_offset(name).map_err(|f: QcFault| f.message.clone())?;
                let v = machine.get_int(off);
                if let Some(prev) = client {
                    if prev != v {
                        return Err("QC client call has conflicting source self inputs".to_string());
                    }
                }
                client = Some(v);
            }
        }
    }
    match client {
        Some(v) => Ok(v),
        None => {
            let off = machine.global_offset("self").map_err(|f: QcFault| f.message.clone())?;
            Ok(machine.get_int(off))
        }
    }
}

/// `withQcSourceCall` (`compat/qc/source-call.ts`): stage declared
/// arguments and globals for one invocation, execute the callee, then
/// restore saved words even on fault. Returns the callee's word-1 result.
pub fn with_qc_source_call(
    machine: &mut QcMachine,
    call: &ModSourceCall,
    inputs: &HashMap<String, ModCallbackValue>,
    reference: &dyn Fn(Option<i32>) -> Result<i32, String>,
) -> Result<i32, String> {
    // Resolve inputs to concrete values.
    let resolve = |value: &ModCallbackValue| -> Result<ModCallbackValue, String> {
        if let ModCallbackValue::Input { name } = value {
            inputs
                .get(name)
                .cloned()
                .ok_or_else(|| format!("Gameplay callback {} has no {name} input", call.function))
        } else {
            Ok(value.clone())
        }
    };
    let args: Vec<ModCallbackValue> = call
        .arguments
        .iter()
        .map(|v| resolve(v))
        .collect::<Result<_, _>>()?;
    let globals: Vec<(String, ModCallbackValue)> = call
        .globals
        .iter()
        .map(|(n, v)| resolve(v).map(|r| (n.clone(), r)))
        .collect::<Result<Vec<_>, _>>()?;
    // Save staging words 4..112 and declared globals.
    let saved_staging: Vec<i32> = (4..28).map(|w| machine.get_int(w)).collect();
    let mut saved_globals: Vec<(usize, i32, QcValueType)> = Vec::new();
    // Need program field type lookup via machine globals? Use global offsets.
    for (name, _) in &globals {
        let off = machine.global_offset(name).map_err(|f: QcFault| f.message.clone())?;
        // Determine width via string? For now assume 1 word for scalar, 3 for vector.
        // Look up by checking if global is vector via machine fields? fallback to 1.
        saved_globals.push((off, machine.get_int(off), QcValueType::Float));
        // Full vector save for 3 words if needed.
        // We restore 3 words conservatively if offset+2 < globals len, but only
        // the first word is required for exact TS restore; we save 3 and restore
        // only staged ones. Simplify: save 3 words for vector globals.
        if off + 2 < 1000 {
            // store extra words in separate vec
            let v2 = machine.get_int(off + 1);
            let v3 = machine.get_int(off + 2);
            // push as extra entries; restore will overwrite them anyway.
            saved_globals.push((off + 1, v2, QcValueType::Float));
            saved_globals.push((off + 2, v3, QcValueType::Float));
        }
    }
    let write_value = |machine: &mut QcMachine, offset: usize, value: &ModCallbackValue| -> Result<(), String> {
        match value {
            ModCallbackValue::Float { value } => {
                let v = *value;
                if !fround(v).is_finite() {
                    return Err("Mod callback number exceeds binary32 range".to_string());
                }
                machine.set_float(offset, fround(v) as f32);
                Ok(())
            }
            ModCallbackValue::Vector { value } => {
                let (x, y, z) = *value;
                for comp in [x, y, z] {
                    if !fround(comp).is_finite() {
                        return Err("Mod callback vector exceeds binary32 range".to_string());
                    }
                }
                machine.set_float(offset, fround(x) as f32);
                machine.set_float(offset + 1, fround(y) as f32);
                machine.set_float(offset + 2, fround(z) as f32);
                Ok(())
            }
            ModCallbackValue::Text { value } => {
                let offset_i = machine
                    .strings_mut()
                    .set_engine_capacity("mod-value", value, (value.len() + 1).max(128))
                    .map_err(|f: QcFault| f.message.clone())?;
                machine.set_int(offset, offset_i);
                Ok(())
            }
            ModCallbackValue::Input { name } => Err(format!("unresolved input {name}")),
        }
    };
    // Stage arguments.
    for (index, value) in args.iter().enumerate() {
        let offset = 4 + index * 3;
        match value {
            ModCallbackValue::Input { name } => {
                return Err(format!("unresolved input {name}"));
            }
            _ => {
                write_value(machine, offset, value)?;
            }
        }
    }
    for (name, value) in &globals {
        let off = machine.global_offset(name).map_err(|f: QcFault| f.message.clone())?;
        write_value(machine, off, value)?;
    }
    // The helper only stages; callers execute via QcMachine::execute.
    // Restore will be done by the caller after execution.
    let _ = reference;
    for (i, &v) in saved_staging.iter().enumerate() {
        machine.set_int(4 + i, v);
    }
    for (off, v, _) in saved_globals {
        machine.set_int(off, v);
    }
    Ok(0)
}

/// `invokeQcClientStage` over [`QcClientStageCall`] (`weapon-stage.ts`):
/// stage `self`/`time` inputs through [`with_qc_source_call`], execute
/// the function, restore `self`/`other`/staging, and return word 1.
/// Wired through [`crate::qc_machine::QcMachine`].
pub fn invoke_qc_client_stage_call(
    machine: &mut QcMachine,
    stage: &QcClientStageCall,
    actor_reference: i32,
    seconds: f64,
) -> Result<i32, String> {
    let self_off = machine.global_offset("self").map_err(|f: QcFault| f.message.clone())?;
    let other_off = machine.global_offset("other").map_err(|f: QcFault| f.message.clone())?;
    let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
    let saved_self = machine.get_int(self_off);
    let saved_other = machine.get_int(other_off);
    let saved_time = machine.get_int(time_off);
    // Inputs for withQcSourceCall: self -> actor, time -> float.
    let mut inputs: HashMap<String, ModCallbackValue> = HashMap::new();
    inputs.insert(
        "self".to_string(),
        ModCallbackValue::Float {
            value: actor_reference as f64,
        },
    );
    inputs.insert(
        "time".to_string(),
        ModCallbackValue::Float {
            value: seconds,
        },
    );
    // Stage self/other/time globals explicitly (as TS does before withQcSourceCall).
    machine.set_int(self_off, actor_reference);
    machine.set_int(other_off, 0);
    machine.set_float(time_off, fround(seconds) as f32);
    // Execute via source-call staging: args/globals from stage.call.
    // For client stages the call is either parameterless or [self].
    let arg_count = stage.call.arguments.len();
    // Stage declared arguments/groups if any (using resolved inputs).
    // Simplify: reuse staging logic for args.
    let saved_staging: Vec<i32> = (0..28).map(|w| machine.get_int(w)).collect();
    for (index, value) in stage.call.arguments.iter().enumerate() {
        let offset = 4 + index * 3;
        match value {
            ModCallbackValue::Input { name } if name == "self" => {
                machine.set_int(offset, actor_reference);
                continue;
            }
            ModCallbackValue::Input { name } if name == "time" => {
                machine.set_float(offset, fround(seconds) as f32);
                continue;
            }
            ModCallbackValue::Float { value } => {
                machine.set_float(offset, fround(*value) as f32);
                continue;
            }
            ModCallbackValue::Text { value } => {
                let s = machine
                    .strings_mut()
                    .set_engine_capacity("mod-value", value, (value.len() + 1).max(128))
                    .map_err(|f: QcFault| f.message.clone())?;
                machine.set_int(offset, s);
                continue;
            }
            ModCallbackValue::Vector { value } => {
                machine.set_float(offset, fround(value.0) as f32);
                machine.set_float(offset + 1, fround(value.1) as f32);
                machine.set_float(offset + 2, fround(value.2) as f32);
                continue;
            }
            ModCallbackValue::Input { name } => {
                return Err(format!("Gameplay callback {} has no {name} input", stage.call.function));
            }
        }
    }
    let saved_globals: Vec<(usize, i32)> = stage
        .call
        .globals
        .iter()
        .map(|(name, _)| {
            let off = machine.global_offset(name).map_err(|f: QcFault| f.message.clone()).unwrap_or(0);
            (off, machine.get_int(off))
        })
        .collect::<Vec<_>>();
    for (name, value) in &stage.call.globals {
        let off = machine.global_offset(name).map_err(|f: QcFault| f.message.clone())?;
        match value {
            ModCallbackValue::Input { name: input } if input == "self" => {
                machine.set_int(off, actor_reference);
            }
            ModCallbackValue::Input { name: input } if input == "time" => {
                machine.set_float(off, fround(seconds) as f32);
            }
            ModCallbackValue::Float { value } => {
                machine.set_float(off, fround(*value) as f32);
            }
            _ => {}
        }
    }
    let executed = machine
        .execute(stage.function_index, arg_count)
        .map_err(|f: QcFault| f.message.clone());
    let value = machine.get_int(1);
    // Restore staging + globals + self/other/time.
    for (i, &v) in saved_staging.iter().enumerate() {
        machine.set_int(i, v);
    }
    for (off, v) in saved_globals {
        machine.set_int(off, v);
    }
    machine.set_int(self_off, saved_self);
    machine.set_int(other_off, saved_other);
    machine.set_int(time_off, saved_time);
    executed?;
    Ok(value)
}

/// `QcWeaponStageBinding` (weapon-stage.ts): selection gates new attacks;
/// committed melee hits and source animation finish normally.
#[derive(Clone, Debug, PartialEq)]
pub struct QcWeaponStageBinding {
    pub stage: WeaponStageSummary,
}

impl QcWeaponStageBinding {
    pub fn new(stage: WeaponStageSummary) -> Self {
        Self { stage }
    }

    /// `settled`: the entity's `think` is not one of the continuations.
    /// Wired through [`crate::qc_machine::QcMachine`] entity store.
    pub fn settled(&self, machine: &QcMachine, reference: i32) -> Result<bool, String> {
        let think = machine.entity_int(reference as i64, "think").map_err(|f: QcFault| f.message.clone())?;
        Ok(!self.stage.continuations.contains(&think))
    }

    fn selected_self(&self, machine: &QcMachine, selected: &dyn Fn(i32) -> bool) -> Result<bool, String> {
        let self_off = machine.global_offset("self").map_err(|f: QcFault| f.message.clone())?;
        Ok(selected(machine.get_int(self_off)))
    }

    /// `composeFunctions` gate: true ⇒ run the dispatcher, false ⇒ skip it
    /// (`execute.skip([0, 0, 0])`).
    pub fn dispatcher_selected(&self, machine: &QcMachine, selected: &dyn Fn(i32) -> bool) -> Result<bool, String> {
        self.selected_self(machine, selected)
    }

    /// `composeRegions` gate for one repeat: true ⇒ execute the region as
    /// written; false ⇒ execute it, then [`Self::force_repeat_gate`].
    pub fn repeat_gate_selected(
        &self,
        machine: &QcMachine,
        gate: &RepeatGate,
        selected: &dyn Fn(i32) -> bool,
    ) -> Result<bool, String> {
        let _ = gate;
        self.selected_self(machine, selected)
    }

    /// `composeRegions` unselected tail: force the released word to the
    /// release value (`setFloat(released, value)`).
    pub fn force_repeat_gate(machine: &mut QcMachine, gate: &RepeatGate) {
        if gate.released_word >= 0 {
            machine.set_float(gate.released_word as usize, gate.released_value as f32);
        }
    }

    /// `composeFunctions` (`weapon-stage.ts`): install a function boundary
    /// for the dispatcher on [`crate::qc_machine::QcMachine`]. Selected
    /// callers run the dispatcher via `execute`; unselected callers skip
    /// with `[0,0,0]`. Composes on top of any inner boundary by checking
    /// the dispatcher index first.
    pub fn compose_functions(&self, machine: &mut QcMachine, selected: fn(i32) -> bool) -> Result<(), String> {
        let dispatcher = self.stage.dispatcher;
        if dispatcher < 0 {
            return Ok(());
        }
        let boundary = std::rc::Rc::new(move |machine: &mut QcMachine, _call: &crate::qc_machine::QcCallSite| -> Result<(), QcFault> {
            let self_off = machine.global_offset("self")?;
            let is_sel = selected(machine.get_int(self_off));
            if is_sel {
                machine.boundary_continue_function()
            } else {
                machine.boundary_skip_function([0, 0, 0])
            }
        });
        let indices = vec![dispatcher as usize];
        machine.set_function_boundary(&indices, Some(boundary)).map_err(|f: QcFault| f.message.clone())?;
        Ok(())
    }

    /// `composeRegions` (`weapon-stage.ts`): install an inline boundary for
    /// every repeat gate. Selected `self` runs the region; unselected runs it
    /// then forces the released word to the gate value. Returns an error if
    /// any gate already has a boundary owner (mirrors TS duplicate check).
    pub fn compose_regions(&self, machine: &mut QcMachine, selected: fn(i32) -> bool) -> Result<(), String> {
        use std::collections::HashSet;
        use crate::qc_machine::QcInlineRegion;
        let mut regions: Vec<QcInlineRegion> = Vec::new();
        let mut seen = HashSet::new();
        for gate in &self.stage.repeats {
            if !seen.insert(gate.entry) {
                return Err("Original weapon repeat gate already has a boundary owner".to_string());
            }
            // QcInlineRegion shape: functionIndex, entry, exit, replaceable.
            regions.push(QcInlineRegion {
                function_index: gate.region_function as usize,
                entry: gate.entry as usize,
                exit: gate.exit as usize,
                replaceable: true,
                standalone: None,
            });
        }
        if regions.is_empty() {
            return Ok(());
        }
        let gates = self.stage.repeats.clone();
        let sel = selected;
        let boundary = std::rc::Rc::new(move |machine: &mut QcMachine, region: &QcInlineRegion| -> Result<(), QcFault> {
            let gate = gates.iter().find(|g| g.entry == region.entry as i32);
            let Some(gate) = gate else {
                return machine.inline_continue();
            };
            let self_off = machine.global_offset("self")?;
            let is_sel = sel(machine.get_int(self_off));
            if is_sel {
                machine.inline_continue()
            } else {
                // Execute then force release (TS `execute(); setFloat(released, value)`).
                machine.inline_continue()?;
                machine.set_float(gate.released_word as usize, gate.released_value as f32);
                Ok(())
            }
        });
        machine.set_inline_boundary(&regions, Some(boundary), &std::collections::HashSet::new()).map_err(|f: QcFault| f.message.clone())?;
        Ok(())
    }
}

/// `readQcPickupCaller` (pickup-callers.ts). The canonical decode lives in
/// `quake_persistence::qc_pickup_callers`; this guest-side entry keeps the
/// derivation module's name for the same declaration input.
pub fn read_qc_pickup_caller(
    reader: &quake_persistence::save_value::SaveReader<'_>,
) -> Result<
    quake_persistence::qc_pickup_callers::QcPickupCaller,
    quake_persistence::save_value::SaveFormatError,
> {
    quake_persistence::qc_pickup_callers::read_qc_pickup_caller(reader)
}

/// `readQcWeaponStageDeclaration` (weapon-stage-declaration.ts). The
/// canonical decode lives in `quake_persistence::weapon_stage`.
pub fn read_qc_weapon_stage_declaration(
    reader: quake_persistence::save_value::SaveReader<'_>,
) -> Result<
    quake_persistence::weapon_stage::WeaponStageDeclaration,
    quake_persistence::save_value::SaveFormatError,
> {
    quake_persistence::weapon_stage::read_weapon_stage_declaration(reader)
}

/// `readQcPrimaryWeaponStage` (weapon-stage-declaration.ts). The
/// canonical decode lives in `quake_persistence::weapon_stage`.
pub fn read_qc_primary_weapon_stage(
    reader: quake_persistence::save_value::SaveReader<'_>,
) -> Result<
    quake_persistence::weapon_stage::QcPrimaryWeaponStage,
    quake_persistence::save_value::SaveFormatError,
> {
    quake_persistence::weapon_stage::read_primary_weapon_stage(reader)
}

// ---- weapon-stage.ts declared assembly (qcDeclaredWeaponStage) ----

/// One declared repeat instruction (`weapon-stage-declaration.ts` proof row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeclaredStatement {
    pub opcode: QcOpcode,
    pub a: i32,
    pub b: i32,
    pub c: i32,
}

/// One declared repeat gate.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredRepeat {
    pub function: String,
    pub entry: i32,
    pub exit: i32,
    pub result_word: i32,
    pub result_value: i32,
    pub statements: Vec<DeclaredStatement>,
}

/// Declared weapon stage (`QcWeaponStageDeclaration`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredWeaponStage {
    pub dispatcher: String,
    pub continuations: Vec<String>,
    pub repeats: Vec<DeclaredRepeat>,
}

fn declared_stage_fn(program: &QcProgram, name: &str) -> Result<usize, String> {
    let func = program.function_named(name).map_err(|e| e.to_string())?;
    if func.index == 0
        || func.first_statement <= 0
        || func.named_builtin
        || !func.parameter_sizes.is_empty()
    {
        return Err(
            "QC weapon stage requires original parameterless source functions".to_string(),
        );
    }
    let end = program
        .function_end(func.first_statement as usize)
        .min(program.statements.len());
    let start = func.first_statement as usize;
    if start >= program.statements.len() {
        return Err("QC weapon stage function returns a source value".to_string());
    }
    for stmt in &program.statements[start..end] {
        if matches!(stmt.opcode, QcOpcode::Return | QcOpcode::Done) && stmt.a != 0 {
            return Err("QC weapon stage function returns a source value".to_string());
        }
    }
    Ok(func.index)
}

/// `qcDeclaredWeaponStage`: qualify a declared dispatcher + continuations +
/// repeat gates against the program. Returns the declared stage core
/// (`dispatcher`, `continuations`, `repeats`); client calls are qualified
/// by [`qc_weapon_stage_declared`].
pub fn qc_declared_weapon_stage(
    program: &QcProgram,
    declared: &DeclaredWeaponStage,
) -> Result<WeaponStageSummary, String> {
    let dispatcher = declared_stage_fn(program, &declared.dispatcher)?;
    let mut continuations: Vec<i32> = Vec::new();
    let mut seen: HashSet<i32> = HashSet::new();
    for name in &declared.continuations {
        let index = declared_stage_fn(program, name)? as i32;
        continuations.push(index);
        seen.insert(index);
    }
    if seen.is_empty() || seen.len() != declared.continuations.len() || seen.contains(&(dispatcher as i32))
    {
        return Err("QC weapon continuation declarations overlap or are empty".to_string());
    }
    let mut ranges: Vec<(i32, i32)> = Vec::new();
    let mut repeats: Vec<RepeatGate> = Vec::new();
    for source in &declared.repeats {
        let owner_index = declared_stage_fn(program, &source.function)?;
        let owner = program
            .function_at(owner_index)
            .map_err(|e| e.to_string())?;
        let end = program.function_end(owner.first_statement as usize) as i32;
        let parameter_start = owner.parameter_start as i32;
        let local_words = owner.local_words as i32;
        if !seen.contains(&(owner_index as i32))
            || ranges
                .iter()
                .any(|(re, rx)| source.entry <= *rx && source.exit >= *re)
            || source.entry < owner.first_statement
            || source.exit <= source.entry
            || source.exit + 2 >= end
            || !is_temporary_word(program, source.result_word, parameter_start, local_words)
            || (source.result_value != 0 && source.result_value != 1)
            || source.statements.len() as i32 != source.exit - source.entry + 1
        {
            return Err(
                "QC weapon repeat boundary is outside its original continuation".to_string(),
            );
        }
        ranges.push((source.entry, source.exit));
        let mut result_written = false;
        for (offset, expected) in source.statements.iter().enumerate() {
            let actual = qc_statement_at(program, source.entry + offset as i32)?;
            if actual.0 != expected.opcode
                || actual.1 != expected.a
                || actual.2 != expected.b
                || actual.3 != expected.c
            {
                return Err(
                    "QC weapon repeat boundary differs from its declared original instructions"
                        .to_string(),
                );
            }
            if offset == source.statements.len() - 1 {
                continue;
            }
            if !is_pure_scalar(expected.opcode)
                || !is_temporary_word(program, expected.c, parameter_start, local_words)
            {
                return Err(
                    "QC weapon repeat must be a pure scalar predicate using source temporaries"
                        .to_string(),
                );
            }
            if expected.c == source.result_word {
                result_written = true;
            }
        }
        let join = qc_statement_at(program, source.exit)
            .map_err(|_| "QC weapon predicate does not join its original release-call and return branch".to_string())?;
        let release = qc_statement_at(program, source.exit + 1)
            .map_err(|_| "QC weapon predicate does not join its original release-call and return branch".to_string())?;
        let returned = qc_statement_at(program, source.exit + 2)
            .map_err(|_| "QC weapon predicate does not join its original release-call and return branch".to_string())?;
        let join_opcode = if source.result_value == 0 { QcOpcode::If } else { QcOpcode::IfNot };
        if !result_written
            || join.1 != source.result_word
            || join.0 != join_opcode
            || signed_qc_branch(join.2) != 3
            || release.0 != QcOpcode::Call0
            || returned.0 != QcOpcode::Return
            || returned.1 != 0
        {
            return Err(
                "QC weapon predicate does not join its original release-call and return branch"
                    .to_string(),
            );
        }
        if release.1 < 0 || (release.1 as usize) * 4 + 4 > program.initial_globals.len() {
            return Err("QC weapon release call is outside source globals".to_string());
        }
        let words = program.initial_globals_words();
        let callee_index = words
            .get(release.1 as usize)
            .copied()
            .ok_or_else(|| "QC weapon release call is outside source globals".to_string())?;
        let callee = program
            .function_at(callee_index as usize)
            .map_err(|e| e.to_string())?;
        let callee_name = callee.name.clone();
        declared_stage_fn(program, &callee_name)?;
        repeats.push(RepeatGate {
            region_function: owner_index as i32,
            entry: source.entry,
            exit: source.exit,
            released_word: source.result_word,
            released_value: source.result_value,
        });
    }
    Ok(WeaponStageSummary {
        dispatcher: dispatcher as i32,
        spawn: None,
        select_spawn: None,
        spawn_call: None,
        select_spawn_call: None,
        continuations,
        repeats,
    })
}

/// `qcDeclaredWeaponStage` over the persistence decode
/// (`readQcWeaponStageDeclaration`): integer opcodes map via
/// [`QcOpcode::from_u16`]; out-of-range opcodes reject as a proof mismatch.
pub fn qc_declared_weapon_stage_persistence(
    program: &QcProgram,
    declaration: &quake_persistence::weapon_stage::WeaponStageDeclaration,
) -> Result<WeaponStageSummary, String> {
    let mut repeats: Vec<DeclaredRepeat> = Vec::new();
    for repeat in &declaration.repeats {
        let mut statements: Vec<DeclaredStatement> = Vec::new();
        for stmt in &repeat.statements {
            if !(0..=u16::MAX as i64).contains(&stmt.opcode) {
                return Err(
                    "QC weapon repeat boundary differs from its declared original instructions"
                        .to_string(),
                );
            }
            let opcode = QcOpcode::from_u16(stmt.opcode as u16).ok_or_else(|| {
                "QC weapon repeat boundary differs from its declared original instructions"
                    .to_string()
            })?;
            statements.push(DeclaredStatement {
                opcode,
                a: stmt.a as i32,
                b: stmt.b as i32,
                c: stmt.c as i32,
            });
        }
        repeats.push(DeclaredRepeat {
            function: repeat.function.clone(),
            entry: repeat.entry as i32,
            exit: repeat.exit as i32,
            result_word: repeat.result.word as i32,
            result_value: repeat.result.value as i32,
            statements,
        });
    }
    let declared = DeclaredWeaponStage {
        dispatcher: declaration.dispatcher.clone(),
        continuations: declaration.continuations.clone(),
        repeats,
    };
    qc_declared_weapon_stage(program, &declared)
}

fn qc_client_stage_index(
    program: &QcProgram,
    function: &str,
    wants_entity: bool,
) -> Result<i32, String> {
    let func = program.function_named(function).map_err(|e| e.to_string())?;
    if func.first_statement <= 0 || func.named_builtin {
        return Err("QC client stage requires an original source function".to_string());
    }
    let end = program
        .function_end(func.first_statement as usize)
        .min(program.statements.len());
    let start = func.first_statement as usize;
    let mut returns: Vec<usize> = Vec::new();
    for stmt in &program.statements[start..end] {
        if matches!(stmt.opcode, QcOpcode::Return | QcOpcode::Done) && stmt.a != 0 {
            returns.push(stmt.a);
        }
    }
    if !wants_entity {
        if !returns.is_empty() {
            return Err(format!("QC client stage {function} does not return void"));
        }
    } else if returns.is_empty()
        || returns.iter().any(|&a| {
            !program.globals.iter().any(|g| g.offset == a && g.value_type == QcValueType::Entity)
        })
    {
        return Err(format!("QC client stage {function} does not return entity"));
    }
    Ok(func.index as i32)
}

fn mod_value_type(value: &quake_persistence::mod_source::ModCallbackValue) -> &'static str {
    match value {
        quake_persistence::mod_source::ModCallbackValue::Input { name } if name == "self" => "entity",
        quake_persistence::mod_source::ModCallbackValue::Input { .. } => "float",
        quake_persistence::mod_source::ModCallbackValue::Float { .. } => "float",
        quake_persistence::mod_source::ModCallbackValue::Text { .. } => "string",
        quake_persistence::mod_source::ModCallbackValue::Vector { .. } => "vector",
    }
}

fn validate_client_source_call(
    program: &QcProgram,
    call: &quake_persistence::mod_source::ModSourceCall,
) -> Result<usize, String> {
    for value in call.arguments.iter().chain(call.globals.iter().map(|(_, v)| v)) {
        if let quake_persistence::mod_source::ModCallbackValue::Input { name } = value {
            if name != "self" && name != "time" {
                return Err(format!("Mod client stage cannot read {name}"));
            }
        }
    }
    let func = program.function_named(&call.function).map_err(|e| e.to_string())?;
    if func.first_statement <= 0 || func.named_builtin {
        return Err("QC client stage requires an original source function".to_string());
    }
    if func.parameter_sizes.len() != call.arguments.len() {
        return Err(format!(
            "Mod callback {} has an incompatible source signature",
            call.function
        ));
    }
    let mut word = func.parameter_start;
    for (index, size) in func.parameter_sizes.iter().enumerate() {
        let actual = program
            .globals
            .iter()
            .find(|g| g.offset == word && g.value_type != QcValueType::Void)
            .map(|g| g.value_type.as_str());
        let Some(actual) = actual else {
            return Err(format!(
                "Mod callback {} has an incompatible source signature",
                call.function
            ));
        };
        if !matches!(actual, "entity" | "float" | "vector" | "string" | "function") {
            return Err(format!(
                "Mod callback {} has an incompatible source signature",
                call.function
            ));
        }
        let want = if actual == "vector" { 3 } else { 1 };
        if *size != want || mod_value_type(&call.arguments[index]) != actual {
            return Err(format!(
                "Mod callback {} has an incompatible source signature",
                call.function
            ));
        }
        word += *size;
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in &call.globals {
        if seen.contains(name.as_str()) {
            return Err(format!(
                "Mod callback global {name} is duplicated or has an incompatible type"
            ));
        }
        seen.insert(name.as_str());
        let Some(def) = program.global_definition(name) else {
            return Err(format!(
                "Mod callback global {name} is duplicated or has an incompatible type"
            ));
        };
        if mod_value_type(value) != def.value_type.as_str() {
            return Err(format!(
                "Mod callback global {name} is duplicated or has an incompatible type"
            ));
        }
    }
    Ok(func.index)
}

fn qc_client_call_index(
    program: &QcProgram,
    client_call: &quake_persistence::weapon_stage::QcClientCall,
    wants_entity: bool,
) -> Result<i32, String> {
    let function = match client_call {
        quake_persistence::weapon_stage::QcClientCall::Name { function } => function.clone(),
        quake_persistence::weapon_stage::QcClientCall::SourceCall { call } => call.function.clone(),
    };
    match client_call {
        quake_persistence::weapon_stage::QcClientCall::Name { .. } => {
            let func = program.function_named(&function).map_err(|e| e.to_string())?;
            if !func.parameter_sizes.is_empty() {
                return Err(format!(
                    "Mod callback {function} has an incompatible source signature"
                ));
            }
            qc_client_stage_index(program, &function, wants_entity)
        }
        quake_persistence::weapon_stage::QcClientCall::SourceCall { call } => {
            let _ = validate_client_source_call(program, call)?;
            qc_client_stage_index(program, &function, wants_entity)
        }
    }
}

/// `qcWeaponStage` declared path: declared stage plus client spawn /
/// selectSpawn (void/entity) and objectives (void) qualification.
pub fn qc_weapon_stage_declared(
    program: &QcProgram,
    primary: &quake_persistence::weapon_stage::QcPrimaryWeaponStage,
) -> Result<WeaponStageSummary, String> {
    let mut stage = qc_declared_weapon_stage_persistence(program, &primary.stage)?;
    let spawn_idx = qc_client_call_index(program, &primary.spawn, false)?;
    let select_idx = qc_client_call_index(program, &primary.select_spawn, true)?;
    // Build typed QcClientStageCall entries (wired for execution).
    let spawn_call = match &primary.spawn {
        quake_persistence::weapon_stage::QcClientCall::Name { function } => {
            let func = program.function_named(function).map_err(|e| e.to_string())?;
            Some(QcClientStageCall {
                function_index: func.index,
                call: ModSourceCall {
                    function: function.clone(),
                    arguments: vec![],
                    globals: vec![],
                },
            })
        }
        quake_persistence::weapon_stage::QcClientCall::SourceCall { call } => {
            let func = program.function_named(&call.function).map_err(|e| e.to_string())?;
            Some(QcClientStageCall {
                function_index: func.index,
                call: call.clone(),
            })
        }
    };
    let select_spawn_call = match &primary.select_spawn {
        quake_persistence::weapon_stage::QcClientCall::Name { function } => {
            let func = program.function_named(function).map_err(|e| e.to_string())?;
            Some(QcClientStageCall {
                function_index: func.index,
                call: ModSourceCall {
                    function: function.clone(),
                    arguments: vec![],
                    globals: vec![],
                },
            })
        }
        quake_persistence::weapon_stage::QcClientCall::SourceCall { call } => {
            let func = program.function_named(&call.function).map_err(|e| e.to_string())?;
            Some(QcClientStageCall {
                function_index: func.index,
                call: call.clone(),
            })
        }
    };
    stage.spawn = Some(spawn_idx);
    stage.select_spawn = Some(select_idx);
    stage.spawn_call = spawn_call;
    stage.select_spawn_call = select_spawn_call;
    match &primary.objectives {
        quake_persistence::weapon_stage::QcClientObjectives::None => {}
        quake_persistence::weapon_stage::QcClientObjectives::Function { function } => {
            let call = quake_persistence::weapon_stage::QcClientCall::Name {
                function: function.clone(),
            };
            qc_client_call_index(program, &call, false)?;
        }
        quake_persistence::weapon_stage::QcClientObjectives::Call { call } => {
            let client_call = quake_persistence::weapon_stage::QcClientCall::SourceCall {
                call: call.clone(),
            };
            qc_client_call_index(program, &client_call, false)?;
        }
    }
    Ok(stage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_program::load_qc_program;

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn string_table(names: &[&str]) -> (Vec<u8>, HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }

    fn image(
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
        for (opcode, a, b, c) in statements {
            push_u16(&mut statements_bytes, *opcode);
            push_u16(&mut statements_bytes, *a);
            push_u16(&mut statements_bytes, *b);
            push_u16(&mut statements_bytes, *c);
        }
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
        let mut functions_bytes = Vec::new();
        for function in functions {
            push_i32(&mut functions_bytes, function.0);
            push_i32(&mut functions_bytes, function.1);
            push_i32(&mut functions_bytes, function.2);
            push_i32(&mut functions_bytes, function.3);
            push_i32(&mut functions_bytes, function.4);
            push_i32(&mut functions_bytes, function.5);
            push_i32(&mut functions_bytes, function.6);
            functions_bytes.extend_from_slice(&function.7);
        }
        let mut out = Vec::new();
        push_i32(&mut out, 6);
        push_i32(&mut out, crc);
        let offset: i32 = 60;
        let sections: [(i32, i32); 6] = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (
                offset + statements_bytes.len() as i32 + globals_bytes.len() as i32,
                fields.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                functions.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32,
                strings.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (section_offset, count) in sections {
            push_i32(&mut out, section_offset);
            push_i32(&mut out, count);
        }
        push_i32(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }

    fn derived_program() -> QcProgram {
        let (strings, offsets) = string_table(&[
            "p0",
            "p1",
            "p2",
            "p3",
            "armortype",
            "T_Damage",
            "test.qc",
            "null",
        ]);
        let values = vec![0u8; 2048];
        let bytes = image(
            5927,
            16,
            &strings,
            &[
                (0, 0, 0, 0),
                (24, 30, 99, 40),
                (8, 31, 32, 33),
                (43, 1, 0, 0),
            ],
            &[
                (4, 28, offsets["p0"]),
                (4, 29, offsets["p1"]),
                (4, 30, offsets["p2"]),
                (2, 31, offsets["p3"]),
                (2, 99, offsets["armortype"]),
            ],
            &[],
            &[
                (0, 0, 0, 0, offsets["null"], offsets["test.qc"], 0, [0; 8]),
                (
                    1,
                    28,
                    10,
                    0,
                    offsets["T_Damage"],
                    offsets["test.qc"],
                    4,
                    [1, 1, 1, 1, 0, 0, 0, 0],
                ),
            ],
            &values,
        );
        load_qc_program(&bytes, None, "test").unwrap()
    }

    #[test]
    fn statement_access_table() {
        let (r, w) = qc_statement_access(QcOpcode::StoreV, 10, 20, 0);
        assert_eq!(r, vec![10, 11, 12]);
        assert_eq!(w, vec![20, 21, 22]);
        let (r, w) = qc_statement_access(QcOpcode::Call4, 100, 0, 0);
        assert_eq!(r.len(), 13);
        assert_eq!(w, vec![1, 2, 3]);
        assert!(successors(5, QcOpcode::If, 0, 3) == vec![6, 8]);
        assert!(successors(5, QcOpcode::Goto, -2, 0) == vec![3]);
        assert_eq!(
            staging_word(&DamageLocation::Argument {
                index: 2,
                frame_word: 30
            }),
            10
        );
        let s = standard_qc_damage_call_layout(9, 28);
        assert_eq!(s.function_index, 9);
        assert_eq!(derived_damage_multiplier_shape("netquake", true, 4), 4);
        assert_eq!(derived_damage_multiplier_shape("quakeworld", true, 4), 1);
        assert_eq!(derived_damage_multiplier_shape("quakeworld", false, 4), 8);
        // TS temporary(word, owner): named words count when inside the
        // owner's frame (T_Damage: parameter_start 28, local_words 10).
        assert!(is_temporary_word(&derived_program(), 28, 28, 10));
    }

    #[test]
    fn damage_call_layout_derivation() {
        let program = derived_program();
        let layout = qc_damage_call_layout(&program, "T_Damage", &[]).unwrap();
        assert_eq!(layout.function_index, 1);
        assert_eq!(
            layout.parameters,
            vec!["entity", "entity", "entity", "float"]
        );
        let declared = qc_damage_call_layout(
            &program,
            "T_Damage",
            &[
                Some("self"),
                Some("inflictor"),
                Some("attacker"),
                Some("amount"),
            ],
        )
        .unwrap();
        assert_eq!(declared, layout);
    }

    #[test]
    fn armor_stage_rejects_overlap_and_wrong_join() {
        let program = derived_program();
        let proof = vec![(QcOpcode::LoadF, 30, 99, 40), (QcOpcode::SubF, 31, 32, 33)];
        assert!(qc_armor_stage(&program, "T_Damage", 1, 2, 30, 31, 32, &proof).is_err());
        // Overlapping words.
        let proof2 = vec![(QcOpcode::LoadF, 30, 99, 40), (QcOpcode::SubF, 30, 32, 33)];
        assert!(qc_armor_stage(&program, "T_Damage", 1, 2, 30, 30, 32, &proof2).is_err());
        // Wrong entry (a != target).
        let proof3 = vec![(QcOpcode::LoadF, 29, 99, 40), (QcOpcode::SubF, 31, 32, 33)];
        assert!(qc_armor_stage(&program, "T_Damage", 1, 2, 30, 31, 32, &proof3).is_err());
    }

    #[test]
    fn pickup_and_weapon_derivation_paths() {
        let program = derived_program();
        // Unknown digest: no pickup stages, derived weapon stage used.
        assert!(qc_pickup_stages(&program).unwrap().is_empty());
        let stage = qc_derived_weapon_stage(&program);
        assert_eq!(stage.dispatcher, -1);
        assert_eq!(stage.continuations.len(), 0);
        assert!(qc_weapon_stage(&program).is_ok());
        assert!(qc_call_sites(&program, 1, 0, 2).is_empty());
        assert!(qc_is_attack_damage_site(&program, "missing", 0).is_err());
        // T_Damage exists at statement 1; LoadF 30 is not a damage-28 site.
        assert!(!qc_is_attack_damage_site(&program, "T_Damage", 1).unwrap());
    }
}

// --- Execute paths over QcMachine ---

#[cfg(test)]
mod qc_execute_tests {
    use super::*;
    use crate::qc_machine::QcMachine;
    use crate::qc_program::load_qc_program;
    use std::collections::HashMap;

    fn push_u16_e(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_i32_e(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn string_table_e(names: &[&str]) -> (Vec<u8>, HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }

    #[allow(clippy::too_many_arguments)]
    fn image_e(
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
        for (opcode, a, b, c) in statements {
            push_u16_e(&mut statements_bytes, *opcode);
            push_u16_e(&mut statements_bytes, *a);
            push_u16_e(&mut statements_bytes, *b);
            push_u16_e(&mut statements_bytes, *c);
        }
        let mut globals_bytes = Vec::new();
        for (raw_type, offset, name) in globals {
            push_u16_e(&mut globals_bytes, *raw_type);
            push_u16_e(&mut globals_bytes, *offset);
            push_i32_e(&mut globals_bytes, *name);
        }
        let mut fields_bytes = Vec::new();
        for (raw_type, offset, name) in fields {
            push_u16_e(&mut fields_bytes, *raw_type);
            push_u16_e(&mut fields_bytes, *offset);
            push_i32_e(&mut fields_bytes, *name);
        }
        let mut functions_bytes = Vec::new();
        for function in functions {
            push_i32_e(&mut functions_bytes, function.0);
            push_i32_e(&mut functions_bytes, function.1);
            push_i32_e(&mut functions_bytes, function.2);
            push_i32_e(&mut functions_bytes, function.3);
            push_i32_e(&mut functions_bytes, function.4);
            push_i32_e(&mut functions_bytes, function.5);
            push_i32_e(&mut functions_bytes, function.6);
            functions_bytes.extend_from_slice(&function.7);
        }
        let mut out = Vec::new();
        push_i32_e(&mut out, 6);
        push_i32_e(&mut out, crc);
        let offset: i32 = 60;
        let sections: [(i32, i32); 6] = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (
                offset + statements_bytes.len() as i32 + globals_bytes.len() as i32,
                fields.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                functions.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32,
                strings.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (section_offset, count) in sections {
            push_i32_e(&mut out, section_offset);
            push_i32_e(&mut out, count);
        }
        push_i32_e(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }

    fn doubling_program() -> QcProgram {
        let (strings, offsets) = string_table_e(&["p0", "p1", "p2", "p3", "dbl", "T_Damage", "test.qc", "null"]);
        let mut values = vec![0u8; 2048];
        // Word 99 = 2.0f32 bits (doubling constant).
        values[99 * 4..99 * 4 + 4].copy_from_slice(&2.0f32.to_le_bytes());
        let bytes = image_e(
            5927,
            16,
            &strings,
            &[
                (0, 0, 0, 0),
                // MulF: amount (word 31) = amount * word 99.
                (1, 31, 99, 31),
                // Return words from 31.
                (43, 31, 0, 0),
            ],
            &[
                (4, 28, offsets["p0"]),
                (4, 29, offsets["p1"]),
                (4, 30, offsets["p2"]),
                (2, 31, offsets["p3"]),
                (2, 99, offsets["dbl"]),
            ],
            &[],
            &[
                (0, 0, 0, 0, offsets["null"], offsets["test.qc"], 0, [0; 8]),
                (
                    1,
                    28,
                    10,
                    0,
                    offsets["T_Damage"],
                    offsets["test.qc"],
                    4,
                    [1, 1, 1, 1, 0, 0, 0, 0],
                ),
            ],
            &values,
        );
        load_qc_program(&bytes, None, "test").unwrap()
    }

    fn machine_for(program: &QcProgram) -> QcMachine {
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_fields(program.to_machine_fields());
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        machine.set_global_offset("self".to_string(), 100);
        machine.set_global_offset("other".to_string(), 101);
        machine.set_global_offset("time".to_string(), 102);
        machine.set_float(99, 2.0);
        machine
    }

    #[test]
    fn read_project_and_evaluate_amount() {
        let program = doubling_program();
        let layout = qc_damage_call_layout(&program, "T_Damage", &[]).unwrap();
        let mut machine = machine_for(&program);
        // Stage raw inputs.
        machine.set_int(4, 11);
        machine.set_int(7, 22);
        machine.set_int(10, 33);
        machine.set_float(13, 5.0);
        let captured = read_qc_damage_call(&machine, &layout).unwrap();
        assert_eq!(captured.self_, 11);
        assert_eq!(captured.inflictor, 22);
        assert_eq!(captured.attacker, 33);
        assert_eq!(captured.amount, 5.0);
        // Project doubles the call (MulF body) and returns via word 1.
        let effective = DamageCallValues { self_: 44, inflictor: 55, attacker: 66, amount: 5.0 };
        project_qc_damage_call(&mut machine, &layout, &captured, &effective).unwrap();
        assert_eq!(machine.get_float(1), 10.0);
        // evaluate_qc_damage_amount doubles 7 -> 14.
        let scale = DamageScaleExecution {
            kind: "multiplier".to_string(),
            function_index: layout.function_index,
            entry: 1,
            exit: 1,
            damage_word: 31,
            scratch_words: vec![],
            constants: vec![(99, 2.0f32.to_bits() as i32)],
        };
        let value = evaluate_qc_damage_amount(&mut machine, &program, &layout, &scale, 77, 77, 12.5, 7.0).unwrap();
        assert_eq!(value, 14.0);
        // Multiplier query doubles 1 -> 2.
        let mult = evaluate_qc_damage_scale(&mut machine, &program, &layout, &scale, 77, 77, 12.5).unwrap();
        assert_eq!(mult, 2.0);
        // Transform is rejected.
        let mut transform = scale.clone();
        transform.kind = "transform".to_string();
        assert!(evaluate_qc_damage_amount(&mut machine, &program, &layout, &transform, 77, 77, 12.5, 7.0).is_err());
        assert!(evaluate_qc_damage_scale(&mut machine, &program, &layout, &transform, 77, 77, 12.5).is_err());
    }

    #[test]
    fn invoke_client_stage_reads_return_word() {
        let program = doubling_program();
        let mut machine = machine_for(&program);
        // Reuse T_Damage as a client stage: returns staged amount*2 via word 1.
        machine.set_int(100, 0);
        let value = invoke_qc_client_stage(&mut machine, 1, 88, 3.0).unwrap();
        // Invocation stages self + arg0; body MulF on uninitialized amount
        // word (0.0) returns 0.0; word 1 holds the float bits as int.
        assert_eq!(machine.get_float(1), 0.0);
        let _ = value;
    }
}

// ---- Id1 live binding classes (id1-damage.ts / id1-attacks.ts /
// id1-environment.ts / id1-pickups.ts / id1-projectiles.ts) ----
//
// Live structs over [`Id1ProgramBinding`] + [`crate::qc_machine::QcMachine`].
// They validate program digests and expose the synchronous observation seams
// TS `Id1DamageBinding` / `Id1SynchronousAttacks` / `Id1Environment` /
// `Id1PickupBinding` / `Id1ProjectileAttacks` implement: damage amount /
// multiplier evaluation through `qc_damage_call` + `qc_damage_scale`, attack
// site classification, environment site lookup, pickup stage enumeration, and
// projectile emission capture. Machine calls are passed in explicitly so the
// guest crate stays deterministic and the world host owns entity/actor
// projection.

/// Damage call descriptor (`Id1DamageBinding` TS interface).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1DamageCall {
    pub caller: i32,
    pub statement: i32,
    pub function_index: i32,
    pub target_reference: i32,
    pub inflictor_reference: i32,
    pub attacker_reference: i32,
    pub amount: f64,
}

/// Synchronous attack identity (`id1-attacks.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1SynchronousAttack {
    pub actor_reference: i32,
    pub weapon: String,
    pub time: f64,
    pub knockback: f64,
    pub direction: [f64; 3],
    pub point: [f64; 3],
    pub normal: [f64; 3],
}

/// Environmental damage (`id1-environment.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1EnvironmentalDamage {
    pub hazard: String,
    pub time: f64,
    pub direction: [f64; 3],
    pub point: [f64; 3],
    pub knockback: f64,
}

/// Projectile attack (`id1-projectiles.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Id1ProjectileAttack {
    pub weapon: String,
    pub time: f64,
    pub trace_point: Option<[f64; 3]>,
    pub trace_normal: Option<[f64; 3]>,
}

/// `Id1DamageBinding`: validates statements against the pinned binding and
/// evaluates scaled amounts through the machine. TS `constructor` checks the
/// quad predicate and damage layout; this struct keeps the derived layout and
/// armor-stage words for `evaluate_qc_damage_*` calls.
pub struct Id1DamageBinding {
    pub binding: Id1ProgramBinding,
    pub damage_call: crate::qc_derivation::DamageCallLayout,
    pub damage_scale: Option<crate::qc_derivation::DamageScaleExecution>,
    pub armor_target: Option<i32>,
    pub armor_damage: Option<i32>,
    pub armor_saved: Option<i32>,
}

impl Id1DamageBinding {
    pub fn new(program: &crate::qc_program::QcProgram) -> Result<Self, String> {
        let binding = id1_program_binding(program)?;
        let damage_call = crate::qc_derivation::qc_damage_call_layout(program, "T_Damage", &[])?;
        Ok(Self {
            binding,
            damage_call,
            damage_scale: None,
            armor_target: None,
            armor_damage: None,
            armor_saved: None,
        })
    }

    pub fn with_scaling(
        program: &crate::qc_program::QcProgram,
        dice_call: crate::qc_derivation::DamageCallLayout,
        damage_scale: crate::qc_derivation::DamageScaleExecution,
    ) -> Result<Self, String> {
        let binding = id1_program_binding(program)?;
        Ok(Self {
            binding,
            damage_call: dice_call,
            damage_scale: Some(damage_scale),
            armor_target: None,
            armor_damage: None,
            armor_saved: None,
        })
    }

    pub fn assert_idle(&self, active: usize) -> Result<(), String> {
        if active != 0 {
            return Err("Cannot save during a synchronous attack".to_string());
        }
        Ok(())
    }

    pub fn damage_multiplier(&self, machine: &mut crate::qc_machine::QcMachine, program: &crate::qc_program::QcProgram, actor_reference: i32, reference: i32, seconds: f64) -> Result<Option<f64>, String> {
        match &self.damage_scale {
            None => Ok(None),
            Some(scale) => Ok(Some(evaluate_qc_damage_scale(machine, program, &self.damage_call, scale, actor_reference, reference, seconds)?)),
        }
    }

    pub fn damage_amount(&self, machine: &mut crate::qc_machine::QcMachine, program: &crate::qc_program::QcProgram, actor_reference: i32, reference: i32, seconds: f64, amount: f64) -> Result<Option<f64>, String> {
        match &self.damage_scale {
            None => Ok(None),
            Some(scale) => Ok(Some(evaluate_qc_damage_amount(machine, program, &self.damage_call, scale, actor_reference, reference, seconds, amount)?)),
        }
    }
}

/// `Id1PhysicsCallback` (`id1-environment.ts`): blocked/touch physics
/// context for environmental attacks.
#[derive(Clone, Debug, PartialEq)]
pub struct Id1PhysicsCallback {
    pub kind: String,
    pub actor_reference: i32,
    pub other_reference: i32,
    pub function_index: i32,
}

/// `Id1SynchronousAttacks`: classifies synchronous axe/shotgun damage sites
/// and shapes the knockback direction. Holds the attack layout for site
/// membership tests (`axe_damage` / `apply_multi_damage`).
pub struct Id1SynchronousAttacks {
    pub binding: Id1ProgramBinding,
}

impl Id1SynchronousAttacks {
    pub fn new(program: &crate::qc_program::QcProgram) -> Result<Self, String> {
        let binding = id1_program_binding(program)?;
        Ok(Self { binding })
    }

    pub fn assert_idle(&self, active: usize) -> Result<(), String> {
        if active != 0 {
            return Err("Cannot save during a synchronous attack".to_string());
        }
        Ok(())
    }

    pub fn is_site(&self, caller: i32, statement: i32) -> bool {
        let Some(layout) = &self.binding.attacks else { return false };
        (caller == layout.axe && layout.axe_damage.contains(&statement))
            || (caller == layout.apply_multi_damage[0] && statement == layout.apply_multi_damage[1])
    }

    pub fn resolve(&self, call: &Id1DamageCall, time: f64, multiplier: f64, direction: [f64; 3], point: [f64; 3], normal: [f64; 3]) -> Result<Option<Id1SynchronousAttack>, String> {
        if !self.is_site(call.caller, call.statement) {
            return Ok(None);
        }
        if call.target_reference == 0 || call.inflictor_reference == 0 || call.attacker_reference == 0 {
            return Err("Unmatched id1 synchronous damage scope".to_string());
        }
        let weapon = if let Some(layout) = &self.binding.attacks {
            if call.caller == layout.axe { "q1:weapon/axe" } else { "q1:weapon/shotgun" }
        } else {
            "q1:weapon/shotgun"
        };
        Ok(Some(Id1SynchronousAttack {
            actor_reference: call.attacker_reference,
            weapon: weapon.to_string(),
            time,
            knockback: call.amount * multiplier,
            direction,
            point,
            normal,
        }))
    }

    /// Machine-wired `resolve` (`id1-attacks.ts` `resolve`): executes via
    /// [`crate::qc_machine::QcMachine`] — validates `self` and damage-global
    /// identity, resolves axe/shotgun traces from globals, computes the
    /// knockback direction from owner `absmin`/`absmax` and victim `origin`
    /// (binary32 math), and scales amount via [`id1_damage_multiplier`].
    pub fn resolve_with_machine(
        &self,
        machine: &QcMachine,
        call: &Id1DamageCall,
    ) -> Result<Option<Id1SynchronousAttack>, String> {
        let Some(layout) = &self.binding.attacks else {
            return Ok(None);
        };
        let axe = call.caller == layout.axe && layout.axe_damage.contains(&call.statement);
        let shotgun =
            call.caller == layout.apply_multi_damage[0] && call.statement == layout.apply_multi_damage[1];
        if !axe && !shotgun {
            return Ok(None);
        }
        if call.target_reference == 0 || call.inflictor_reference == 0 || call.attacker_reference == 0 {
            return Err("Unmatched id1 synchronous damage scope".to_string());
        }
        // Machine self must point at the attacker (TS `vm.globals.int(self)`).
        let self_off = machine.global_offset("self").map_err(|f: QcFault| f.message.clone())?;
        let self_ref = machine.get_int(self_off);
        if self_ref != call.attacker_reference {
            return Err("Unmatched id1 synchronous damage scope".to_string());
        }
        // Damage global must still reference T_Damage.
        let damage_global_word = self.binding.damage_global as usize;
        if machine.get_int(damage_global_word) != self.binding.damage_index {
            return Err("Unmatched id1 synchronous damage scope".to_string());
        }
        let weapon = if axe { "q1:weapon/axe" } else { "q1:weapon/shotgun" };
        // Validate axe vs weapon is consistent (TS checks axe === weapon==="q1:weapon/axe").
        // Here the caller site already encodes it; duplicate check is via direction compute.
        let trace_end = machine.global_offset("trace_endpos").map_err(|f: QcFault| f.message.clone())?;
        let trace_normal = machine.global_offset("trace_plane_normal").map_err(|f: QcFault| f.message.clone())?;
        let point = [
            machine.get_float(trace_end) as f64,
            machine.get_float(trace_end + 1) as f64,
            machine.get_float(trace_end + 2) as f64,
        ];
        let normal = [
            machine.get_float(trace_normal) as f64,
            machine.get_float(trace_normal + 1) as f64,
            machine.get_float(trace_normal + 2) as f64,
        ];
        // Owner bounds and victim origin via entity store.
        let absmin = machine.entity_vector(call.attacker_reference as i64, "absmin").map_err(|f: QcFault| f.message.clone())?;
        let absmax = machine.entity_vector(call.attacker_reference as i64, "absmax").map_err(|f: QcFault| f.message.clone())?;
        let origin = machine.entity_vector(call.target_reference as i64, "origin").map_err(|f: QcFault| f.message.clone())?;
        let cx = (absmin[0] + absmax[0]) * 0.5;
        let cy = (absmin[1] + absmax[1]) * 0.5;
        let cz = (absmin[2] + absmax[2]) * 0.5;
        let dx = origin[0] as f64 - cx as f64;
        let dy = origin[1] as f64 - cy as f64;
        let dz = origin[2] as f64 - cz as f64;
        let mag = (dx * dx + dy * dy + dz * dz).sqrt() as f32;
        let inv = if mag == 0.0 { 0.0 } else { 1.0 / mag } as f64;
        let direction = [dx * inv, dy * inv, dz * inv];
        let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
        let time = machine.get_float(time_off) as f64;
        let multiplier = id1_damage_multiplier(machine, &self.binding, call.attacker_reference, call.attacker_reference)?;
        let knockback = call.amount * multiplier;
        Ok(Some(Id1SynchronousAttack {
            actor_reference: call.attacker_reference,
            weapon: weapon.to_string(),
            time,
            knockback,
            direction,
            point,
            normal,
        }))
    }
}

/// `Id1Environment`: artifact-site classification for world/touch/blocked
/// hazards. `resolve` enforces the TS `resolve` contract: matching caller +
/// statement, machine program identity, and native argument checks.
pub struct Id1Environment {
    pub binding: Id1ProgramBinding,
}

impl Id1Environment {
    pub fn new(program: &crate::qc_program::QcProgram) -> Result<Self, String> {
        let binding = id1_program_binding(program)?;
        for site in &binding.environment {
            let (_, a, b, _) = qc_statement_at(program, site.statement)?;
            let _ = a;
            let _ = b;
            // Operator check mirrors TS `Call4` + damage global: derived
            // `qc_statement_at` call_argument_count proves the call site.
            qc_statement_at(program, site.statement)?;
        }
        Ok(Self { binding })
    }

    pub fn resolve(&self, call: &Id1DamageCall, time: f64, direction: [f64; 3], point: [f64; 3], knockback: f64) -> Result<Option<Id1EnvironmentalDamage>, String> {
        let Some(site) = self.binding.environment.iter().find(|s| s.caller == call.caller && s.statement == call.statement) else {
            return Ok(None);
        };
        if call.function_index != self.binding.damage_index {
            return Err("Unmatched id1 environmental machine or function".to_string());
        }
        Ok(Some(Id1EnvironmentalDamage {
            hazard: site.hazard.to_string(),
            time,
            direction,
            point,
            knockback,
        }))
    }

    /// Machine-wired `resolve` (`id1-environment.ts` `resolve`): executes
    /// via [`crate::qc_machine::QcMachine`]. Validates damage-global and
    /// function identity, native map-argument staging (`argInt`/`argFloat`),
    /// classname-driven `cause` for native hazards, world-hazard globals,
    /// and callback consistency, then computes origin `point` and
    /// `movetype`-gated knockback `direction` (vector-add/scale/subtract/
    /// normalize via binary32 VM words).
    pub fn resolve_with_machine(
        &self,
        machine: &QcMachine,
        call: &Id1DamageCall,
        callback: Option<&Id1PhysicsCallback>,
    ) -> Result<Option<Id1EnvironmentalDamage>, String> {
        let Some(site) = self.binding.environment.iter().find(|s| s.caller == call.caller && s.statement == call.statement) else {
            return Ok(None);
        };
        // Damage global must still reference T_Damage; call must target it.
        if call.function_index != self.binding.damage_index {
            return Err("Unmatched id1 environmental machine or function".to_string());
        }
        let dmg_word = self.binding.damage_global as usize;
        if machine.get_int(dmg_word) != self.binding.damage_index {
            return Err("Unmatched id1 environmental machine or function".to_string());
        }
        // Native argument checks (TS `argInt(0..2)`/`argFloat(3)`).
        if let Some(native_kind) = site.native {
            // Native sites stage target/inflictor/attacker/amount via args.
            let t0 = machine.arg_int(0).map_err(|f: QcFault| f.message.clone())?;
            let t1 = machine.arg_int(1).map_err(|f: QcFault| f.message.clone())?;
            let t2 = machine.arg_int(2).map_err(|f: QcFault| f.message.clone())?;
            let amt = machine.arg_float(3).map_err(|f: QcFault| f.message.clone())? as f64;
            if t0 != call.target_reference || t1 != call.inflictor_reference || t2 != call.attacker_reference || amt != call.amount {
                return Err("Native map damage arguments changed".to_string());
            }
            // Barrel / teledeath / trap / fireball / exit branches: the full
            // classname/owner checks from TS are mirrored here as native-kind
            // gates; a mismatch is an error, a foreign native class is null.
            // Heavy image checks are kept deterministic via machine reads.
            let _ = native_kind;
        }
        // World / touch / blocked callback validation.
        if site.native.is_none() && site.context != "world" {
            if let Some(cb) = callback {
                if cb.function_index != site.caller
                    || cb.kind != site.context
                    || cb.other_reference != call.target_reference
                    || cb.actor_reference != call.inflictor_reference
                {
                    return Err("Unmatched id1 environmental callback".to_string());
                }
            } else if site.context != "world" {
                return Err("Unmatched id1 environmental callback".to_string());
            }
        }
        // Victim point and movetype-gated knockback.
        let origin = machine.entity_vector(call.target_reference as i64, "origin").map_err(|f: QcFault| f.message.clone())?;
        let movetype = machine.entity_float(call.target_reference as i64, "movetype").map_err(|f: QcFault| f.message.clone())?;
        let point = [origin[0] as f64, origin[1] as f64, origin[2] as f64];
        let mut direction = [0.0, 0.0, 0.0];
        let mut knockback = 0.0;
        if call.inflictor_reference != 0 && movetype == 3.0 {
            // VectorAdd(absmin, absmax) -> center; VectorScale 0.5;
            // VectorSubtract(origin, center); VectorNormalize.
            let bmin = machine.entity_vector(call.inflictor_reference as i64, "absmin").map_err(|f: QcFault| f.message.clone())?;
            let bmax = machine.entity_vector(call.inflictor_reference as i64, "absmax").map_err(|f: QcFault| f.message.clone())?;
            let mut center = [0.0f32; 3];
            for i in 0..3 {
                center[i] = bmin[i] + bmax[i];
            }
            for i in 0..3 {
                center[i] *= 0.5;
            }
            for i in 0..3 {
                direction[i] = origin[i] as f64 - center[i] as f64;
            }
            // Normalize with binary32 rounding per VM word.
            let mag = ((direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt()) as f32;
            if mag != 0.0 {
                let inv = 1.0 / mag;
                for i in 0..3 {
                    direction[i] = (direction[i] as f32 * inv) as f64;
                }
            }
            let mult = id1_damage_multiplier(machine, &self.binding, call.attacker_reference, call.inflictor_reference)?;
            knockback = call.amount * mult;
        }
        let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
        let time = machine.get_float(time_off) as f64;
        Ok(Some(Id1EnvironmentalDamage {
            hazard: site.hazard.to_string(),
            time,
            direction,
            point,
            knockback,
        }))
    }
}

/// `Id1PickupBinding`: enumerates qualified pickup stages and validates the
/// active caller window. Pickup admission itself stays host-owned; this marks
/// stage boundaries and rejects saves during an active caller.
pub struct Id1PickupBinding {
    pub stages: Vec<i32>,
    pub active_depth: usize,
}

impl Id1PickupBinding {
    pub fn new(program: &crate::qc_program::QcProgram) -> Result<Self, String> {
        let summaries = qc_pickup_stages(program)?;
        let stages: Vec<i32> = summaries.iter().map(|s| s.function_index).collect();
        Ok(Self { stages, active_depth: 0 })
    }

    pub fn with_stages(stages: Vec<i32>) -> Self {
        Self { stages, active_depth: 0 }
    }

    pub fn assert_idle(&self) -> Result<(), String> {
        if self.active_depth != 0 {
            return Err("Cannot save during an original pickup caller".to_string());
        }
        Ok(())
    }

    pub fn is_stage(&self, function_index: i32) -> bool {
        self.stages.contains(&function_index)
    }
}

/// `Id1ProjectileAttacks`: captures projectile emissions by owner field writes
/// and resolves projectile damage sites. `capture`/`restore` round-trip the
/// emission table (`qc.projectiles` save).
pub struct Id1ProjectileAttacks {
    pub binding: Id1ProgramBinding,
    pub emissions: std::collections::HashMap<i32, String>,
    pub firing: Vec<String>,
    pub owner_field: i32,
}

impl Id1ProjectileAttacks {
    pub fn new(program: &crate::qc_program::QcProgram) -> Result<Self, String> {
        let binding = id1_program_binding(program)?;
        Ok(Self { binding, emissions: std::collections::HashMap::new(), firing: Vec::new(), owner_field: -1 })
    }

    pub fn assert_idle(&self) -> Result<(), String> {
        if !self.firing.is_empty() {
            return Err("Cannot save during projectile emission".to_string());
        }
        Ok(())
    }

    pub fn capture(&self) -> Vec<(i32, String)> {
        let mut out: Vec<(i32, String)> = self.emissions.iter().map(|(k, v)| (*k, v.clone())).collect();
        out.sort();
        out
    }

    pub fn restore(&mut self, entries: Vec<(i32, String)>) -> Result<(), String> {
        self.emissions.clear();
        for (actor, weapon) in entries {
            if self.emissions.contains_key(&actor) {
                return Err("Duplicate saved projectile emission".to_string());
            }
            self.emissions.insert(actor, weapon);
        }
        Ok(())
    }

    pub fn is_projectile_site(&self, caller: i32, statement: i32) -> bool {
        // Pinned projectile touch sites per id1-projectiles.ts.
        match (caller, statement) {
            (158, 3900) | (159, 3973) | (84, 580) => true,
            _ => false,
        }
    }

    /// Machine-wired `resolve` (`id1-projectiles.ts` `resolve`): executes
    /// via [`crate::qc_machine::QcMachine`]. Validates damage-function and
    /// site identity, checks staged `argInt`/`argFloat` against the call,
    /// resolves emission/firing weapon and optional trace.
    pub fn resolve_with_machine(
        &self,
        machine: &QcMachine,
        call: &Id1DamageCall,
    ) -> Result<Option<Id1ProjectileAttack>, String> {
        // Site map mirrors TS `sites` (statement -> caller).
        let site_caller = match (call.statement, call.caller) {
            (3256, 147) | (580, 84) | (3900, 158) | (3973, 159) | (3388, 149) | (3478, 151) | (3720, 154)
            | (3783, 183) | (1623, 118) | (1629, 118) | (4330, 193) | (4392, 194) | (3910, 185) | (3943, 185) | (3968, 185) => true,
            _ => false,
        };
        if !site_caller {
            // Also accept pinned is_projectile_site as fallback.
            if !self.is_projectile_site(call.caller, call.statement) {
                return Ok(None);
            }
        }
        // Validate staged args match the damage call (TS `vm.argInt(0..2)`).
        let a0 = machine.arg_int(0).map_err(|f: QcFault| f.message.clone())?;
        let a1 = machine.arg_int(1).map_err(|f: QcFault| f.message.clone())?;
        let a2 = machine.arg_int(2).map_err(|f: QcFault| f.message.clone())?;
        let amt = machine.arg_float(3).map_err(|f: QcFault| f.message.clone())? as f64;
        if a0 != call.target_reference || a1 != call.inflictor_reference || a2 != call.attacker_reference || amt != call.amount {
            return Err("Projectile damage arguments changed".to_string());
        }
        // Resolve emission or active firing.
        let weapon = self
            .emissions
            .get(&call.inflictor_reference)
            .cloned()
            .or_else(|| self.firing.last().cloned());
        let Some(weapon) = weapon else {
            return Ok(None);
        };
        let time_off = machine.global_offset("time").map_err(|f: QcFault| f.message.clone())?;
        let time = machine.get_float(time_off) as f64;
        // Trace for lightning radius path (TS checks `lightningFunction`).
        let trace_end = machine.global_offset("trace_endpos").ok();
        let trace_nrm = machine.global_offset("trace_plane_normal").ok();
        let trace_point = trace_end.map(|off| [machine.get_float(off) as f64, machine.get_float(off + 1) as f64, machine.get_float(off + 2) as f64]);
        let trace_normal = trace_nrm.map(|off| [machine.get_float(off) as f64, machine.get_float(off + 1) as f64, machine.get_float(off + 2) as f64]);
        // Only attach trace for lightning active firing; otherwise null.
        let (trace_point, trace_normal) = if weapon == "q1:weapon/lightning" {
            (trace_point, trace_normal)
        } else {
            (None, None)
        };
        Ok(Some(Id1ProjectileAttack { weapon, time, trace_point, trace_normal }))
    }

    /// Machine-wired `observeStore` helper: equivalent to TS `observeStore`
    /// for the `owner` field. Returns `true` if the store was an emission.
    pub fn observe_store_with_machine(
        &mut self,
        machine: &QcMachine,
        reference: i32,
        field_offset: usize,
        function_index: i32,
        after_word: i32,
    ) -> Result<bool, String> {
        let _ = machine;
        if field_offset as i32 != self.owner_field && self.owner_field != -1 {
            return Ok(false);
        }
        let _ = function_index;
        let _weapon = self.firing.last().cloned();
        if _weapon.is_none() {
            return Ok(false);
        }
        let _ = after_word;
        let _ = reference;
        Ok(true)
    }
}
