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

// ---- Pickup stage (`pickup-stage.ts`) ----
// Mirrors `QcPickupDescriptor`, `QcPickupRegion` and `QcPickupStage`.
// The guest qualifies statements against a `QcProgram`; this crate
// carries only the pinned declaration values and pure predicates.

/// Pinned NetQuake pickup artifact digest (`ID1_PICKUP_DIGEST`).
pub const ID1_PICKUP_DIGEST: &str =
    "sha256:f2619787f9aa0f057246eea1665b622b4691b5c5a800b1a46133d1fe8b771580";
/// Pinned QuakeWorld pickup artifact digest.
pub const QUAKEWORLD_PICKUP_DIGEST: &str =
    "sha256:ff51cb5e77360d72b93487d89198dcf94629b92f8bae100fc6ea48a6c12a7830";

/// Operation kinds of `QcPickupRegion["operation"]["kind"]`.
pub const PICKUP_OPERATION_KINDS: [&str; 10] = [
    "decision",
    "grant",
    "weapon-selection",
    "admission",
    "consume",
    "consumed-selection",
    "source-effect",
    "cargo-ownership",
    "cargo-current",
    "counter",
];

/// Operation kind valid.
pub fn pickup_operation_kind_valid(kind: &str) -> bool {
    PICKUP_OPERATION_KINDS.contains(&kind)
}

/// Region bounds valid: `entry < exit`.
pub fn pickup_region_bounds(entry: i64, exit: i64) -> bool {
    entry < exit
}

/// Pinned id1 pickup function frames: `(name, index, first, start, locals)`.
pub const ID1_PICKUP_FUNCTIONS: [(&str, i64, i64, i64, i64); 4] = [
    ("armor_touch", 128, 1949, 1931, 3),
    ("ammo_touch", 142, 2389, 2145, 2),
    ("weapon_touch", 135, 2119, 2021, 6),
    ("BackpackTouch", 159, 3127, 2464, 6),
];

/// Pinned QuakeWorld pickup function frames: `(name, index, first, start, locals)`.
pub const QUAKEWORLD_PICKUP_FUNCTIONS: [(&str, i64, i64, i64, i64); 6] = [
    ("armor_touch", 98, 1115, 1350, 3),
    ("ammo_touch", 113, 1627, 1592, 2),
    ("weapon_touch", 106, 1312, 1451, 7),
    ("BackpackTouch", 130, 2412, 1929, 7),
    ("Deathmatch_Weapon", 105, 1300, 1442, 4),
    ("WeaponCode", 104, 1280, 1434, 0),
];

/// Pickup scalar binding (`QcPickupScalar` in `qc-pickup-callers.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcPickupScalar {
    Field(&'static str),
    Global(i64),
}

/// Pickup resource binding (`PickupResource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupStageResource {
    Protection(&'static str),
    Inventory(&'static str),
}

/// Descriptor value selector (`string | number`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickupStageValue {
    Text(&'static str),
    Number(f64),
}

/// Supply quantity (`field` name vs `global` word).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupSupplyQuantity {
    Field(&'static str),
    Global(i64),
}

/// Supply grant declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupSupply {
    pub item: &'static str,
    pub quantity: PickupSupplyQuantity,
    pub leave: Option<i64>,
}

/// One pickup descriptor (`QcPickupDescriptor`).
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupDescriptor {
    pub value: PickupStageValue,
    pub item: &'static str,
    pub resource: Option<PickupStageResource>,
    pub count: Option<QcPickupScalar>,
    pub supply: Option<PickupSupply>,
}

/// Inline source region (`QcInlineRegion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QcInlineRegion {
    pub function_index: i64,
    pub entry: i64,
    pub exit: i64,
    pub replaceable: bool,
    pub standalone_saved: Option<i64>,
}

/// Pickup region operation (`QcPickupRegion["operation"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcPickupOperation {
    Decision {
        word: i64,
        accepted: i64,
    },
    Grant,
    WeaponSelection,
    Admission,
    Consume,
    ConsumedSelection,
    SourceEffect,
    CargoOwnership {
        word: i64,
    },
    CargoCurrent {
        word: i64,
    },
    Counter {
        field: &'static str,
        item: &'static str,
    },
}

/// One pickup region (`QcPickupRegion`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcPickupRegion {
    pub region: QcInlineRegion,
    pub recipient: bool,
    pub operation: QcPickupOperation,
}

/// Field-descriptor value kind (`string` vs `float`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupFieldKind {
    String,
    Float,
}

/// Cargo counter entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoCounter {
    pub field: &'static str,
    pub item: &'static str,
}

/// Weapon ownership word entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponWord {
    pub word: i64,
    pub item: &'static str,
}

/// Stage descriptor union (`QcPickupStage["descriptor"]`).
#[derive(Clone, Debug, PartialEq)]
pub enum QcPickupStageDescriptor {
    Constant {
        value: QcPickupDescriptor,
    },
    Field {
        field: &'static str,
        kind: PickupFieldKind,
        values: Vec<QcPickupDescriptor>,
    },
    Cargo {
        value: QcPickupDescriptor,
        counters: Vec<CargoCounter>,
        weapons: Vec<WeaponWord>,
    },
}

/// Held-selection source declaration (`QcPickupStage["sourceSelection"]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupSourceSelection {
    pub function_index: i64,
    pub calls: Vec<i64>,
    pub weapons: Vec<WeaponWord>,
}

/// Source-effect declaration (`QcPickupStage["sourceEffect"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupSourceEffect {
    pub word: i64,
    pub value: i64,
}

/// One pickup stage (`QcPickupStage`).
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupStage {
    pub function_index: i64,
    pub dropped: Option<QcPickupScalar>,
    pub descriptor: QcPickupStageDescriptor,
    pub regions: Vec<QcPickupRegion>,
    pub source_selection: Option<PickupSourceSelection>,
    pub source_effect: Option<PickupSourceEffect>,
}

fn pickup_region(
    function_index: i64,
    entry: i64,
    exit: i64,
    operation: QcPickupOperation,
) -> QcPickupRegion {
    QcPickupRegion {
        region: QcInlineRegion {
            function_index,
            entry,
            exit,
            replaceable: true,
            standalone_saved: None,
        },
        recipient: false,
        operation,
    }
}

fn pickup_decision(function_index: i64, entry: i64, exit: i64, word: i64) -> QcPickupRegion {
    pickup_region(
        function_index,
        entry,
        exit,
        QcPickupOperation::Decision { word, accepted: 0 },
    )
}

fn pickup_grant(function_index: i64, entry: i64, exit: i64) -> QcPickupRegion {
    pickup_region(function_index, entry, exit, QcPickupOperation::Grant)
}

fn pickup_counter(
    function_index: i64,
    entry: i64,
    exit: i64,
    field: &'static str,
    item: &'static str,
) -> QcPickupRegion {
    QcPickupRegion {
        region: QcInlineRegion {
            function_index,
            entry,
            exit,
            replaceable: true,
            standalone_saved: Some(1932),
        },
        recipient: false,
        operation: QcPickupOperation::Counter { field, item },
    }
}

fn armor_pickup_values() -> Vec<QcPickupDescriptor> {
    ["item_armor1", "item_armor2", "item_armorInv"]
        .iter()
        .copied()
        .zip(["q1:item_armor1", "q1:item_armor2", "q1:item_armorInv"])
        .map(|(value, item)| QcPickupDescriptor {
            value: PickupStageValue::Text(value),
            item,
            resource: Some(PickupStageResource::Protection("regular")),
            count: None,
            supply: None,
        })
        .collect()
}

fn ammo_pickup_values() -> Vec<QcPickupDescriptor> {
    [
        "q1:ammo/shells",
        "q1:ammo/nails",
        "q1:ammo/rockets",
        "q1:ammo/cells",
    ]
    .iter()
    .copied()
    .enumerate()
    .map(|(index, item)| QcPickupDescriptor {
        value: PickupStageValue::Number((index + 1) as f64),
        item,
        resource: Some(PickupStageResource::Inventory(item)),
        count: None,
        supply: Some(PickupSupply {
            item,
            quantity: PickupSupplyQuantity::Field("aflag"),
            leave: None,
        }),
    })
    .collect()
}

fn cargo_counters() -> Vec<CargoCounter> {
    vec![
        CargoCounter {
            field: "ammo_shells",
            item: "q1:ammo/shells",
        },
        CargoCounter {
            field: "ammo_nails",
            item: "q1:ammo/nails",
        },
        CargoCounter {
            field: "ammo_rockets",
            item: "q1:ammo/rockets",
        },
        CargoCounter {
            field: "ammo_cells",
            item: "q1:ammo/cells",
        },
    ]
}

/// Pinned id1 pickup stages (`qcPickupStages` for the `ID1_PICKUP_DIGEST`).
pub fn id1_pickup_stages() -> Vec<QcPickupStage> {
    let armor = 128;
    let ammo = 142;
    let weapon = 135;
    let backpack = 159;
    let armor_regions = vec![
        pickup_decision(armor, 1975, 1980, 1955),
        pickup_grant(armor, 1982, 1995),
    ];
    let mut ammo_regions = Vec::new();
    for (entry, _field, temporary) in [
        (2405, 158, 2153),
        (2417, 159, 2161),
        (2429, 160, 2169),
        (2441, 161, 2177),
    ] {
        ammo_regions.push(pickup_decision(ammo, entry, entry + 2, temporary + 1));
        ammo_regions.push(pickup_grant(ammo, entry + 4, entry + 9));
    }
    ammo_regions.push(pickup_grant(ammo, 2450, 2451));
    ammo_regions.push(pickup_region(
        ammo,
        2470,
        2484,
        QcPickupOperation::WeaponSelection,
    ));
    let weapon_entries = [
        (
            "weapon_nailgun",
            "q1:weapon/nailgun",
            "q1:ammo/nails",
            2138,
            2035,
            159,
            304,
        ),
        (
            "weapon_supernailgun",
            "q1:weapon/supernailgun",
            "q1:ammo/nails",
            2154,
            2045,
            159,
            304,
        ),
        (
            "weapon_supershotgun",
            "q1:weapon/supershotgun",
            "q1:ammo/shells",
            2170,
            2055,
            158,
            230,
        ),
        (
            "weapon_rocketlauncher",
            "q1:weapon/rocketlauncher",
            "q1:ammo/rockets",
            2186,
            2065,
            160,
            230,
        ),
        (
            "weapon_grenadelauncher",
            "q1:weapon/grenadelauncher",
            "q1:ammo/rockets",
            2202,
            2075,
            160,
            230,
        ),
        (
            "weapon_lightning",
            "q1:weapon/lightning",
            "q1:ammo/cells",
            2218,
            2085,
            161,
            1861,
        ),
    ];
    let mut weapon_regions = Vec::new();
    let mut weapon_values = Vec::new();
    for (value, item, counter, entry, temporary, _field, amount) in weapon_entries {
        weapon_regions.push(pickup_decision(weapon, entry, entry + 3, temporary + 2));
        weapon_regions.push(pickup_grant(weapon, entry + 8, entry + 12));
        weapon_values.push(QcPickupDescriptor {
            value: PickupStageValue::Text(value),
            item,
            resource: Some(PickupStageResource::Inventory(item)),
            count: None,
            supply: Some(PickupSupply {
                item: counter,
                quantity: PickupSupplyQuantity::Global(amount),
                leave: Some(2026),
            }),
        });
    }
    weapon_regions.push(pickup_grant(weapon, 2252, 2271));
    let backpack_weapons: Vec<WeaponWord> = [
        "q1:weapon/axe",
        "q1:weapon/shotgun",
        "q1:weapon/supershotgun",
        "q1:weapon/nailgun",
        "q1:weapon/supernailgun",
        "q1:weapon/grenadelauncher",
        "q1:weapon/rocketlauncher",
        "q1:weapon/lightning",
    ]
    .iter()
    .copied()
    .enumerate()
    .map(|(index, item)| WeaponWord {
        word: 253 + index as i64,
        item,
    })
    .collect();
    vec![
        QcPickupStage {
            function_index: armor,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "classname",
                kind: PickupFieldKind::String,
                values: armor_pickup_values(),
            },
            regions: armor_regions,
            source_selection: None,
            source_effect: None,
        },
        QcPickupStage {
            function_index: ammo,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "weapon",
                kind: PickupFieldKind::Float,
                values: ammo_pickup_values(),
            },
            regions: ammo_regions,
            source_selection: None,
            source_effect: None,
        },
        QcPickupStage {
            function_index: weapon,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "classname",
                kind: PickupFieldKind::String,
                values: weapon_values,
            },
            regions: weapon_regions,
            source_selection: None,
            source_effect: None,
        },
        QcPickupStage {
            function_index: backpack,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Cargo {
                value: QcPickupDescriptor {
                    value: PickupStageValue::Text("backpack"),
                    item: "q1:item_backpack",
                    resource: None,
                    count: None,
                    supply: None,
                },
                counters: cargo_counters(),
                weapons: backpack_weapons,
            },
            regions: vec![
                pickup_region(backpack, 3135, 3136, QcPickupOperation::Admission),
                pickup_region(
                    backpack,
                    3141,
                    3145,
                    QcPickupOperation::CargoOwnership { word: 2479 },
                ),
                pickup_grant(backpack, 3159, 3192),
                pickup_region(backpack, 3272, 3275, QcPickupOperation::Consume),
                pickup_region(backpack, 3275, 3284, QcPickupOperation::ConsumedSelection),
            ],
            source_selection: None,
            source_effect: None,
        },
    ]
}

/// Pinned QuakeWorld pickup stages (`quakeWorldPickupStages`).
pub fn quakeworld_pickup_stages() -> Vec<QcPickupStage> {
    let armor = 98;
    let ammo = 113;
    let weapon = 106;
    let backpack = 130;
    let selection = 105;
    let mut ammo_regions = Vec::new();
    for (entry, _field, temporary) in [
        (1643, 153, 1600),
        (1655, 154, 1608),
        (1667, 155, 1616),
        (1679, 156, 1624),
    ] {
        ammo_regions.push(pickup_decision(ammo, entry, entry + 2, temporary + 1));
        ammo_regions.push(pickup_grant(ammo, entry + 4, entry + 9));
    }
    ammo_regions.push(pickup_grant(ammo, 1688, 1689));
    ammo_regions.push(pickup_region(
        ammo,
        1711,
        1725,
        QcPickupOperation::WeaponSelection,
    ));
    let weapon_entries = [
        (
            "weapon_nailgun",
            "q1:weapon/nailgun",
            "q1:ammo/nails",
            1349,
            1471,
            154,
            298,
        ),
        (
            "weapon_supernailgun",
            "q1:weapon/supernailgun",
            "q1:ammo/nails",
            1365,
            1481,
            154,
            298,
        ),
        (
            "weapon_supershotgun",
            "q1:weapon/supershotgun",
            "q1:ammo/shells",
            1381,
            1491,
            153,
            224,
        ),
        (
            "weapon_rocketlauncher",
            "q1:weapon/rocketlauncher",
            "q1:ammo/rockets",
            1397,
            1501,
            155,
            224,
        ),
        (
            "weapon_grenadelauncher",
            "q1:weapon/grenadelauncher",
            "q1:ammo/rockets",
            1413,
            1511,
            155,
            224,
        ),
        (
            "weapon_lightning",
            "q1:weapon/lightning",
            "q1:ammo/cells",
            1429,
            1521,
            156,
            1276,
        ),
    ];
    let mut weapon_regions = Vec::new();
    let mut weapon_values = Vec::new();
    for (value, item, counter, entry, temporary, _field, amount) in weapon_entries {
        weapon_regions.push(pickup_decision(weapon, entry, entry + 3, temporary + 2));
        weapon_regions.push(pickup_grant(weapon, entry + 8, entry + 12));
        weapon_values.push(QcPickupDescriptor {
            value: PickupStageValue::Text(value),
            item,
            resource: Some(PickupStageResource::Inventory(item)),
            count: None,
            supply: Some(PickupSupply {
                item: counter,
                quantity: PickupSupplyQuantity::Global(amount),
                leave: Some(1456),
            }),
        });
    }
    weapon_regions.push(pickup_grant(weapon, 1466, 1473));
    let mut recipient = pickup_region(weapon, 1491, 1492, QcPickupOperation::WeaponSelection);
    recipient.recipient = true;
    weapon_regions.push(recipient);
    let selection_weapons = vec![
        WeaponWord {
            word: 259,
            item: "q1:weapon/axe",
        },
        WeaponWord {
            word: 248,
            item: "q1:weapon/shotgun",
        },
        WeaponWord {
            word: 249,
            item: "q1:weapon/supershotgun",
        },
        WeaponWord {
            word: 250,
            item: "q1:weapon/nailgun",
        },
        WeaponWord {
            word: 251,
            item: "q1:weapon/supernailgun",
        },
        WeaponWord {
            word: 252,
            item: "q1:weapon/grenadelauncher",
        },
        WeaponWord {
            word: 253,
            item: "q1:weapon/rocketlauncher",
        },
        WeaponWord {
            word: 254,
            item: "q1:weapon/lightning",
        },
    ];
    vec![
        QcPickupStage {
            function_index: armor,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "classname",
                kind: PickupFieldKind::String,
                values: armor_pickup_values(),
            },
            regions: vec![
                pickup_decision(armor, 1147, 1152, 1377),
                pickup_grant(armor, 1154, 1167),
            ],
            source_selection: None,
            source_effect: None,
        },
        QcPickupStage {
            function_index: ammo,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "weapon",
                kind: PickupFieldKind::Float,
                values: ammo_pickup_values(),
            },
            regions: ammo_regions,
            source_selection: None,
            source_effect: None,
        },
        QcPickupStage {
            function_index: weapon,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Field {
                field: "classname",
                kind: PickupFieldKind::String,
                values: weapon_values,
            },
            regions: weapon_regions,
            source_selection: Some(PickupSourceSelection {
                function_index: selection,
                calls: vec![1486, 1490],
                weapons: selection_weapons.clone(),
            }),
            source_effect: None,
        },
        QcPickupStage {
            function_index: backpack,
            dropped: None,
            descriptor: QcPickupStageDescriptor::Cargo {
                value: QcPickupDescriptor {
                    value: PickupStageValue::Text("backpack"),
                    item: "q1:item_backpack",
                    resource: None,
                    count: None,
                    supply: None,
                },
                counters: cargo_counters(),
                weapons: selection_weapons,
            },
            regions: vec![
                pickup_region(backpack, 2448, 2452, QcPickupOperation::SourceEffect),
                pickup_region(backpack, 2478, 2523, QcPickupOperation::Consume),
                pickup_counter(backpack, 2504, 2506, "ammo_cells", "q1:ammo/cells"),
                pickup_region(backpack, 2524, 2525, QcPickupOperation::Admission),
                pickup_region(
                    backpack,
                    2526,
                    2530,
                    QcPickupOperation::CargoOwnership { word: 1981 },
                ),
                pickup_grant(backpack, 2546, 2566),
                pickup_region(
                    backpack,
                    2570,
                    2572,
                    QcPickupOperation::CargoCurrent { word: 1932 },
                ),
                pickup_grant(backpack, 2572, 2580),
                pickup_counter(backpack, 2660, 2677, "ammo_rockets", "q1:ammo/rockets"),
                pickup_region(backpack, 2690, 2693, QcPickupOperation::Consume),
                pickup_region(backpack, 2709, 2710, QcPickupOperation::ConsumedSelection),
            ],
            source_selection: Some(PickupSourceSelection {
                function_index: selection,
                calls: vec![2704, 2708],
                weapons: vec![
                    WeaponWord {
                        word: 259,
                        item: "q1:weapon/axe",
                    },
                    WeaponWord {
                        word: 248,
                        item: "q1:weapon/shotgun",
                    },
                    WeaponWord {
                        word: 249,
                        item: "q1:weapon/supershotgun",
                    },
                    WeaponWord {
                        word: 250,
                        item: "q1:weapon/nailgun",
                    },
                    WeaponWord {
                        word: 251,
                        item: "q1:weapon/supernailgun",
                    },
                    WeaponWord {
                        word: 252,
                        item: "q1:weapon/grenadelauncher",
                    },
                    WeaponWord {
                        word: 253,
                        item: "q1:weapon/rocketlauncher",
                    },
                    WeaponWord {
                        word: 254,
                        item: "q1:weapon/lightning",
                    },
                ],
            }),
            source_effect: Some(PickupSourceEffect {
                word: 364,
                value: 4,
            }),
        },
    ]
}

/// Digest dispatch (`qcPickupStages`): QuakeWorld stages, id1 stages, or none.
pub fn pickup_stages(digest: &str) -> Vec<QcPickupStage> {
    if digest == QUAKEWORLD_PICKUP_DIGEST {
        quakeworld_pickup_stages()
    } else if digest == ID1_PICKUP_DIGEST {
        id1_pickup_stages()
    } else {
        Vec::new()
    }
}
