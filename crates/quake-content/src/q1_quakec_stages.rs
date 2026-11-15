// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_quakec_stages;` to lib.rs (orchestrator step).
//! QuakeC inline-stage declarations (content side, data only).
//! Ports the pure declaration surface of
//! `src/content/q1/quakec/armor-stage.ts`, `damage-scale.ts`,
//! `weapon-stage.ts` and `weapon-stage-declaration.ts`.
//!
//! The TS modules qualify byte-code regions against a loaded `QcProgram`
//! (guest crate) and expose machine-bound bindings. This crate must not
//! depend on the guest, so this module keeps only the artifact-pinned
//! declaration values and the pure predicates the guest needs to qualify
//! its own program: opcode access words, original armor regions, damage
//! scale kinds, weapon families and repeat-gate shapes. No `QcProgram`,
//! `QcMachine` or `ModSourceCall` types appear here; the guest maps these
//! values onto its own types.

/// BINARY32 rounding shared by the kernels.
pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Standard ABI builtins that write only the reserved return words.
/// Mirrors `returnOnlyBuiltins` in `armor-stage.ts`.
pub const RETURN_ONLY_BUILTINS: [i32; 9] = [-7, -9, -12, -13, -36, -37, -38, -43, -51];

/// True when a builtin index is a return-only ABI builtin.
pub fn is_return_only_builtin(index: i32) -> bool {
    RETURN_ONLY_BUILTINS.contains(&index)
}

/// Source-level frame temporaries start at word 28 (reserved ABI words).
pub const FIRST_FRAME_WORD: i64 = 28;
/// Armor flag masks are 23-bit source values (`0x7fffff`).
pub const ARMOR_FLAG_MASK_MAX: i64 = 0x7fffff;

/// An original regular-armor region: `[digest, entry, exit, target, damage, saved]`.
/// Mirrors `originals` in `armor-stage.ts` (`T_Damage` armor skip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmorRegion {
    pub digest: &'static str,
    pub entry: i64,
    pub exit: i64,
    pub target: i64,
    pub damage: i64,
    pub saved: i64,
}

/// Original regular-armor regions across the pinned id1 artifacts.
pub const ORIGINAL_ARMOR_REGIONS: [ArmorRegion; 11] = [
    ArmorRegion {
        digest: "sha256:f2619787f9aa0f057246eea1665b622b4691b5c5a800b1a46133d1fe8b771580",
        entry: 1431,
        exit: 1455,
        target: 1580,
        damage: 1583,
        saved: 1588,
    },
    ArmorRegion {
        digest: "sha256:ff51cb5e77360d72b93487d89198dcf94629b92f8bae100fc6ea48a6c12a7830",
        entry: 377,
        exit: 401,
        target: 855,
        damage: 858,
        saved: 863,
    },
    ArmorRegion {
        digest: "sha256:35a2fdc3acb04bdafe8d0269f5327cd1d5b47971f1ef024429f1572d3201dc82",
        entry: 2008,
        exit: 2032,
        target: 2061,
        damage: 2064,
        saved: 2069,
    },
    ArmorRegion {
        digest: "sha256:f3610ade82495b6b064f3ba5894d9f40ac9406f92c5f24a1946e87138b4fdf0a",
        entry: 5145,
        exit: 5171,
        target: 3678,
        damage: 3681,
        saved: 3686,
    },
    ArmorRegion {
        digest: "sha256:36616cd101dfdb1cf1cabfd02c9c50a6bb6b69eaff7d61000f44eeff4291be12",
        entry: 3060,
        exit: 3086,
        target: 2397,
        damage: 2400,
        saved: 2405,
    },
    ArmorRegion {
        digest: "sha256:f9a2d64e84a6530281c016f1a5557924370fdd9a1a10eb6e785d491352ffacf0",
        entry: 1317,
        exit: 1337,
        target: 3662,
        damage: 3665,
        saved: 3670,
    },
    ArmorRegion {
        digest: "sha256:39418aa9a7cfcccbc3c195cd757c9f6a20c0b10ba40ce74333de4277144dcb16",
        entry: 1913,
        exit: 1933,
        target: 4598,
        damage: 4601,
        saved: 4606,
    },
    ArmorRegion {
        digest: "sha256:b828d7dd7150688e5b562cb4ab65f0ec208cebe97804d39f18fd69b7664627ac",
        entry: 4932,
        exit: 4954,
        target: 5553,
        damage: 5556,
        saved: 5561,
    },
    ArmorRegion {
        digest: "sha256:88b440d1d73ebfcab39d94e78309ba9856012e181b6c66df2cf31018b6563a13",
        entry: 2493,
        exit: 2515,
        target: 1936,
        damage: 1939,
        saved: 1944,
    },
    ArmorRegion {
        digest: "sha256:1f410f927c1b634f74f538becf8c1c2d04cbdfd3a74759c8fafc425b5fdcb2c0",
        entry: 2484,
        exit: 2504,
        target: 4443,
        damage: 4446,
        saved: 4451,
    },
    ArmorRegion {
        digest: "sha256:9ed7d5be3f348f02bd009519be7161baaf41a9e8e77eb769d187afab997f3dd9",
        entry: 2573,
        exit: 2593,
        target: 6214,
        damage: 6217,
        saved: 6222,
    },
];

/// An original regular-armor call-site scale: `[digest, caller, statement, scale]`
/// (LavaMen `superlavaspike_touch` half-scale pin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegularScaleSite {
    pub digest: &'static str,
    pub caller: &'static str,
    pub statement: i64,
    pub scale: f64,
}

/// Original regular-armor scale sites.
pub const ORIGINAL_REGULAR_SCALES: [RegularScaleSite; 2] = [
    RegularScaleSite {
        digest: "sha256:f3610ade82495b6b064f3ba5894d9f40ac9406f92c5f24a1946e87138b4fdf0a",
        caller: "superlavaspike_touch",
        statement: 32005,
        scale: 0.5,
    },
    RegularScaleSite {
        digest: "sha256:b828d7dd7150688e5b562cb4ab65f0ec208cebe97804d39f18fd69b7664627ac",
        caller: "superlavaspike_touch",
        statement: 31488,
        scale: 0.5,
    },
];

/// Look up an original armor region by digest.
pub fn armor_region(digest: &str) -> Option<ArmorRegion> {
    ORIGINAL_ARMOR_REGIONS
        .iter()
        .find(|r| r.digest == digest)
        .copied()
}

/// Armor flag mask valid (integer within `[0, 0x7fffff]`).
pub fn armor_flag_mask_valid(mask: i64) -> bool {
    (0..=ARMOR_FLAG_MASK_MAX).contains(&mask)
}

/// Frame words for a region must be distinct.
pub fn armor_words_distinct(target: i64, damage: i64, saved: i64) -> bool {
    target != damage && target != saved && damage != saved
}

/// Local frame-word check: `parameter_start <= word < parameter_start + local_words`.
pub fn local_word_in_frame(word: i64, parameter_start: i64, local_words: i64) -> bool {
    word >= parameter_start && word < parameter_start + local_words
}

// ---- QC statement access (`qcStatementAccess` in armor-stage.ts) ----
// Opcodes are string names so this crate needs no guest opcode enum.
// Read/write words follow the TS table exactly.

/// Vector opcodes whose A operand is 3 words.
fn vector_a(op: &str) -> bool {
    matches!(op, "MulV" | "MulVF" | "AddV" | "SubV" | "EqV" | "NeV")
}
/// Vector opcodes whose B operand is 3 words.
fn vector_b(op: &str) -> bool {
    matches!(op, "MulV" | "MulFV" | "AddV" | "SubV" | "EqV" | "NeV")
}
/// Vector opcodes whose C (result) is 3 words.
fn vector_result(op: &str) -> bool {
    matches!(op, "MulFV" | "MulVF" | "AddV" | "SubV" | "LoadV")
}

/// Word range `[first, first+count)`.
pub fn word_range(first: i64, count: i64) -> Vec<i64> {
    (0..count).map(|i| first + i).collect()
}

/// `qcStatementAccess`: `(read, write)` words for one statement.
pub fn qc_statement_access(op: &str, a: i64, b: i64, c: i64) -> (Vec<i64>, Vec<i64>) {
    if op == "Done" || op == "Return" {
        return (word_range(a, 3), vec![1, 2, 3]);
    }
    if op == "Goto" {
        return (Vec::new(), Vec::new());
    }
    if op == "If" || op == "IfNot" {
        return (vec![a], Vec::new());
    }
    if is_call(op) {
        let n = call_arity(op);
        let mut read = vec![a];
        read.extend(word_range(4, n * 3));
        return (read, vec![1, 2, 3]);
    }
    if op == "State" {
        return (vec![a, b], Vec::new());
    }
    if is_store(op) {
        let w = if op == "StoreV" { 3 } else { 1 };
        return (word_range(a, w), word_range(b, w));
    }
    if is_store_p(op) {
        let w = if op == "StorePV" { 3 } else { 1 };
        let mut read = word_range(a, w);
        read.push(b);
        return (read, Vec::new());
    }
    if is_not(op) {
        let w = if op == "NotV" { 3 } else { 1 };
        return (word_range(a, w), vec![c]);
    }
    let mut read = word_range(a, if vector_a(op) { 3 } else { 1 });
    read.extend(word_range(b, if vector_b(op) { 3 } else { 1 }));
    (read, word_range(c, if vector_result(op) { 3 } else { 1 }))
}

fn is_call(op: &str) -> bool {
    matches!(
        op,
        "Call0" | "Call1" | "Call2" | "Call3" | "Call4" | "Call5" | "Call6" | "Call7" | "Call8"
    )
}
fn call_arity(op: &str) -> i64 {
    match op {
        "Call0" => 0,
        "Call1" => 1,
        "Call2" => 2,
        "Call3" => 3,
        "Call4" => 4,
        "Call5" => 5,
        "Call6" => 6,
        "Call7" => 7,
        "Call8" => 8,
        _ => 0,
    }
}
fn is_store(op: &str) -> bool {
    matches!(
        op,
        "StoreF" | "StoreV" | "StoreS" | "StoreEnt" | "StoreFld" | "StoreFn"
    )
}
fn is_store_p(op: &str) -> bool {
    matches!(
        op,
        "StorePF" | "StorePV" | "StorePS" | "StorePEnt" | "StorePFld" | "StorePFn"
    )
}
fn is_not(op: &str) -> bool {
    matches!(op, "NotF" | "NotV" | "NotS" | "NotEnt" | "NotFn")
}

/// Signed 16-bit branch displacement (`signedQcBranch`).
pub fn signed_qc_branch(word: i64) -> i64 {
    let w = word as i32;
    ((w << 16) >> 16) as i64
}

// ---- Damage scale (`damage-scale.ts`) ----

/// Damage-scale kinds.
pub const DAMAGE_SCALE_KINDS: [&str; 3] = ["multiplier", "identity", "transform"];

/// Damage-scale kind valid.
pub fn damage_scale_kind_valid(kind: &str) -> bool {
    DAMAGE_SCALE_KINDS.contains(&kind)
}

/// Binary scalar opcodes in the scale region classifier.
pub const DAMAGE_BINARY_OPS: [&str; 16] = [
    "AddF", "SubF", "MulF", "DivF", "EqF", "NeF", "EqS", "NeS", "Le", "Ge", "Lt", "Gt", "And",
    "Or", "BitAnd", "BitOr",
];

/// Pure scalar opcodes allowed in weapon repeat predicates.
pub const PURE_SCALAR_OPS: [&str; 16] = [
    "LoadF", "NotF", "EqF", "NeF", "Le", "Ge", "Lt", "Gt", "And", "Or", "BitAnd", "BitOr", "AddF",
    "SubF", "MulF", "DivF",
];

/// Pure opcode valid.
pub fn pure_scalar_valid(op: &str) -> bool {
    PURE_SCALAR_OPS.contains(&op)
}

/// `isPowerOfTwo` for a positive exactly-representable scale factor.
pub fn is_power_of_two(x: f64) -> bool {
    x > 0.0 && x.log2().fract() == 0.0
}

/// Nonnegative, finite damage amount valid.
pub fn damage_amount_valid(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

// ---- Weapon stage (`weapon-stage.ts`) ----

/// Derived weapon families: `(family, count)`. Probe walks `1..=count+4`
/// and breaks at the first gap past `count`.
pub const WEAPON_FAMILIES: [(&str, usize); 8] = [
    ("shot", 6),
    ("axe", 4),
    ("axeb", 4),
    ("axec", 4),
    ("axed", 4),
    ("nail", 2),
    ("light", 2),
    ("rocket", 6),
];

/// Derived probe ordinal limit (`count + 4`).
pub fn derived_probe_limit(count: usize) -> usize {
    count + 4
}

/// Source-temporary word predicate (`qcTemporaryAnalysis.temporary`):
/// integer word `>= 28` inside the globals image and either unnamed or
/// inside the owner frame. `named` is the caller-supplied named-word set.
pub fn is_temporary_word(
    word: i64,
    globals_len: usize,
    named_contains: bool,
    parameter_start: i64,
    local_words: i64,
) -> bool {
    word >= FIRST_FRAME_WORD
        && (word as usize) * 4 < globals_len
        && (!named_contains || local_word_in_frame(word, parameter_start, local_words))
}

/// Repeat-gate release value: `IfNot` releases on 1, `If` on 0.
pub fn repeat_release_value(op: &str) -> Option<i64> {
    if op == "IfNot" {
        Some(1)
    } else if op == "If" {
        Some(0)
    } else {
        None
    }
}

/// Pinned QuakeWorld dispatcher (`W_WeaponFrame` 170 @ 4618).
pub const QW_DISPATCHER: (i64, i64) = (170, 4618);
/// Pinned NetQuake dispatcher (`W_WeaponFrame` 206 @ 5047).
pub const NQ_DISPATCHER: (i64, i64) = (206, 5047);

/// Pinned client functions: `(index, first_statement, parameter_start, local_words)`.
pub const QW_PUT_CLIENT: (i64, i64, i64, i64) = (193, 5554, 3621, 2);
pub const QW_SELECT_SPAWN: (i64, i64, i64, i64) = (191, 5465, 3585, 9);
pub const NQ_PUT_CLIENT: (i64, i64, i64, i64) = (229, 6083, 4114, 1);
pub const NQ_SELECT_SPAWN: (i64, i64, i64, i64) = (228, 6007, 4093, 3);

/// Pinned continuation family starts: `(family, first_index, first_statements)`.
pub const QW_CONTINUATIONS: [(&str, i64, &[i64]); 8] = [
    ("shot", 217, &[7237, 7242, 7246, 7250, 7254, 7258]),
    ("axe", 223, &[7262, 7266, 7270, 7275]),
    ("axeb", 227, &[7279, 7283, 7287, 7292]),
    ("axec", 231, &[7296, 7300, 7304, 7309]),
    ("axed", 235, &[7313, 7317, 7321, 7326]),
    ("nail", 239, &[7330, 7356]),
    ("light", 241, &[7382, 7405]),
    ("rocket", 243, &[7428, 7433, 7437, 7441, 7445, 7449]),
];
pub const NQ_CONTINUATIONS: [(&str, i64, &[i64]); 8] = [
    ("shot", 249, &[7421, 7429, 7433, 7437, 7441, 7445]),
    ("axe", 255, &[7449, 7453, 7457, 7462]),
    ("axeb", 259, &[7466, 7470, 7474, 7479]),
    ("axec", 263, &[7483, 7487, 7491, 7496]),
    ("axed", 267, &[7500, 7504, 7508, 7513]),
    ("nail", 271, &[7517, 7543]),
    ("light", 273, &[7569, 7594]),
    ("rocket", 275, &[7619, 7627, 7631, 7635, 7639, 7643]),
];

/// One declared repeat-gate instruction proof row.
/// `weapon-stage-declaration.ts` `readQcWeaponStageDeclaration` shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatStatement {
    pub opcode: String,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// One declared repeat gate: `[function, entry, exit, word, value]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatDeclaration {
    pub function: String,
    pub entry: i64,
    pub exit: i64,
    pub word: i64,
    pub value: i64,
    pub statements: Vec<RepeatStatement>,
}

/// Declared weapon stage: dispatcher + continuations + repeats.
/// The guest resolves names to function indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponStageDeclaration {
    pub dispatcher: String,
    pub continuations: Vec<String>,
    pub repeats: Vec<RepeatDeclaration>,
}

/// Repeat result value valid (0 or 1).
pub fn repeat_value_valid(value: i64) -> bool {
    value == 0 || value == 1
}

/// Repeat result word valid (source temporary `>= 28`).
pub fn repeat_word_valid(word: i64) -> bool {
    word >= FIRST_FRAME_WORD
}

/// Repeat proof length valid (`statements.len() == exit - entry + 1`).
pub fn repeat_proof_len_valid(repeat: &RepeatDeclaration) -> bool {
    repeat.statements.len() as i64 == repeat.exit - repeat.entry + 1
}

#[cfg(test)]
mod q1_quakec_stages_tests {
    use super::*;

    #[test]
    fn armor_regions() {
        assert_eq!(ORIGINAL_ARMOR_REGIONS.len(), 11);
        assert_eq!(ORIGINAL_REGULAR_SCALES.len(), 2);
        let r =
            armor_region("sha256:f2619787f9aa0f057246eea1665b622b4691b5c5a800b1a46133d1fe8b771580")
                .unwrap();
        assert_eq!(r.entry, 1431);
        assert_eq!(r.exit, 1455);
        assert_eq!(r.target, 1580);
        assert_eq!(r.damage, 1583);
        assert_eq!(r.saved, 1588);
        assert!(is_return_only_builtin(-7));
        assert!(is_return_only_builtin(-51));
        assert!(!is_return_only_builtin(-8));
        assert!(armor_flag_mask_valid(0));
        assert!(armor_flag_mask_valid(0x7fffff));
        assert!(!armor_flag_mask_valid(0x800000));
        assert!(!armor_flag_mask_valid(-1));
        assert!(armor_words_distinct(1, 2, 3));
        assert!(!armor_words_distinct(1, 1, 3));
        assert!(local_word_in_frame(30, 28, 10));
        assert!(!local_word_in_frame(28, 28, 0));
        assert_eq!(ORIGINAL_REGULAR_SCALES[0].scale, 0.5);
    }

    #[test]
    fn statement_access() {
        let (read, write) = qc_statement_access("Done", 100, 0, 0);
        assert_eq!(read, vec![100, 101, 102]);
        assert_eq!(write, vec![1, 2, 3]);
        assert!(qc_statement_access("Goto", 5, 0, 0).0.is_empty());
        assert_eq!(qc_statement_access("If", 7, 3, 0).0, vec![7]);
        let (r, w) = qc_statement_access("StoreF", 10, 20, 0);
        assert_eq!(r, vec![10]);
        assert_eq!(w, vec![20]);
        let (r, w) = qc_statement_access("StoreV", 10, 20, 0);
        assert_eq!(r, vec![10, 11, 12]);
        assert_eq!(w, vec![20, 21, 22]);
        let (r, w) = qc_statement_access("Call4", 100, 0, 0);
        assert_eq!(r.len(), 1 + 12);
        assert_eq!(w, vec![1, 2, 3]);
        assert_eq!(qc_statement_access("State", 1, 2, 0).0, vec![1, 2]);
        assert_eq!(qc_statement_access("NotF", 30, 0, 31).1, vec![31]);
        // Vector arithmetic reads/writes three words.
        let (r, w) = qc_statement_access("AddV", 40, 50, 60);
        assert_eq!(r, vec![40, 41, 42, 50, 51, 52]);
        assert_eq!(w, vec![60, 61, 62]);
        assert_eq!(signed_qc_branch(0xFFFF), -1);
        assert_eq!(signed_qc_branch(3), 3);
        assert_eq!(signed_qc_branch(-2), -2);
    }

    #[test]
    fn damage_scale() {
        assert!(damage_scale_kind_valid("multiplier"));
        assert!(damage_scale_kind_valid("identity"));
        assert!(damage_scale_kind_valid("transform"));
        assert!(!damage_scale_kind_valid("quad"));
        assert_eq!(DAMAGE_BINARY_OPS.len(), 16);
        assert!(pure_scalar_valid("LoadF"));
        assert!(!pure_scalar_valid("StoreF"));
        assert!(is_power_of_two(1.0));
        assert!(is_power_of_two(4.0));
        assert!(!is_power_of_two(3.0));
        assert!(damage_amount_valid(0.0));
        assert!(!damage_amount_valid(-1.0));
    }

    #[test]
    fn weapon_stage() {
        assert_eq!(WEAPON_FAMILIES.len(), 8);
        assert_eq!(derived_probe_limit(6), 10);
        assert!(is_temporary_word(28, 1000, false, 0, 0));
        assert!(!is_temporary_word(27, 1000, false, 0, 0));
        assert!(!is_temporary_word(28, 100, true, 0, 0));
        assert!(is_temporary_word(30, 1000, true, 28, 10));
        assert_eq!(repeat_release_value("IfNot"), Some(1));
        assert_eq!(repeat_release_value("If"), Some(0));
        assert_eq!(repeat_release_value("Goto"), None);
        assert_eq!(QW_DISPATCHER, (170, 4618));
        assert_eq!(NQ_DISPATCHER, (206, 5047));
        assert_eq!(QW_CONTINUATIONS.len(), 8);
        assert_eq!(NQ_CONTINUATIONS.len(), 8);
        assert_eq!(QW_CONTINUATIONS[0].2.len(), 6);
        assert_eq!(NQ_CONTINUATIONS[0].2.len(), 6);
        assert!(repeat_value_valid(0));
        assert!(repeat_value_valid(1));
        assert!(!repeat_value_valid(2));
        assert!(repeat_word_valid(28));
        assert!(!repeat_word_valid(27));
        let decl = RepeatDeclaration {
            function: "player_nail1".to_string(),
            entry: 7522,
            exit: 7524,
            word: 4951,
            value: 1,
            statements: vec![
                RepeatStatement {
                    opcode: "LoadF".to_string(),
                    a: 28,
                    b: 170,
                    c: 4951,
                },
                RepeatStatement {
                    opcode: "NotF".to_string(),
                    a: 4951,
                    b: 0,
                    c: 4952,
                },
                RepeatStatement {
                    opcode: "IfNot".to_string(),
                    a: 4952,
                    b: 3,
                    c: 0,
                },
            ],
        };
        assert!(repeat_proof_len_valid(&decl));
        assert_eq!(WRAP_F, 0.0);
    }

    const WRAP_F: f64 = 0.0;
}
