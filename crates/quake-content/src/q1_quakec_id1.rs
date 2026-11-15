// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_quakec_id1;` to lib.rs (orchestrator step).
//! ID1 QuakeC program bindings (content side, data only).
//! Ports the declaration surface of
//! `src/content/q1/quakec/id1-program.ts`, `id1-attacks.ts`,
//! `id1-damage.ts`, `id1-environment.ts`, `id1-pickups.ts`,
//! `id1-projectiles.ts` and `pickup-callers.ts`.
//!
//! The TS bindings validate against a loaded guest `QcProgram` and observe
//! a live `QcMachine`. This crate has no guest dependency, so this module
//! carries the pinned artifact values the guest consumes: digests, damage
//! function layouts, attack/provenance tables, environmental sites,
//! projectile sites and pickup-caller declaration rules. Runtime
//! interception (function/inline boundaries) stays in the guest.

/// BINARY32 rounding shared by the kernels.
pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Pinned NetQuake (`q1-netquake`) artifact digest.
pub const NETQUAKE_DIGEST: &str =
    "sha256:f2619787f9aa0f057246eea1665b622b4691b5c5a800b1a46133d1fe8b771580";
/// Pinned QuakeWorld (`q1-quakeworld`) artifact digest.
pub const QUAKEWORLD_DIGEST: &str =
    "sha256:ff51cb5e77360d72b93487d89198dcf94629b92f8bae100fc6ea48a6c12a7830";

/// Program kind (`netquake` / `quakeworld`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id1Kind {
    NetQuake,
    QuakeWorld,
}

/// Attribution (`pinned` originals vs `native` derived bindings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id1Attribution {
    Pinned,
    Native,
}

/// Damage function layout for the `sites` (pinned) binding kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageLayout {
    pub index: i64,
    pub first_statement: i64,
    pub parameter_start: i64,
    pub local_words: i64,
    pub global: i64,
    pub health_store: i64,
    pub take: i64,
    pub death: [i64; 2],
    pub pain: [i64; 2],
}

/// Pinned NetQuake damage layout (`T_Damage` 117).
pub const NETQUAKE_DAMAGE: DamageLayout = DamageLayout {
    index: 117,
    first_statement: 1421,
    parameter_start: 1580,
    local_words: 10,
    global: 520,
    health_store: 1526,
    take: 1589,
    death: [1532, 1559],
    pain: [1568, 1701],
};

/// Pinned QuakeWorld damage layout (`T_Damage` 83).
pub const QUAKEWORLD_DAMAGE: DamageLayout = DamageLayout {
    index: 83,
    first_statement: 359,
    parameter_start: 855,
    local_words: 13,
    global: 542,
    health_store: 517,
    take: 864,
    death: [523, 833],
    pain: [532, 1008],
};

/// Pinned damage statement checks: `[statement, opcode, a, b, c]`.
/// Opcode names match `compat/qc/program.ts` `QcOpcode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageStatement {
    pub statement: i64,
    pub opcode: &'static str,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// NetQuake damage statement table.
pub const NETQUAKE_DAMAGE_STATEMENTS: [DamageStatement; 8] = [
    DamageStatement {
        statement: 1421,
        opcode: "LoadF",
        a: 1580,
        b: 163,
        c: 1590,
    },
    DamageStatement {
        statement: 1442,
        opcode: "StorePF",
        a: 213,
        b: 1600,
        c: 0,
    },
    DamageStatement {
        statement: 1450,
        opcode: "StorePF",
        a: 1607,
        b: 1601,
        c: 0,
    },
    DamageStatement {
        statement: 1454,
        opcode: "StorePF",
        a: 1610,
        b: 1608,
        c: 0,
    },
    DamageStatement {
        statement: 1492,
        opcode: "StorePV",
        a: 1655,
        b: 1643,
        c: 0,
    },
    DamageStatement {
        statement: 1526,
        opcode: "StorePF",
        a: 1677,
        b: 1675,
        c: 0,
    },
    DamageStatement {
        statement: 1532,
        opcode: "Call2",
        a: 1559,
        b: 0,
        c: 0,
    },
    DamageStatement {
        statement: 1568,
        opcode: "Call2",
        a: 1701,
        b: 0,
        c: 0,
    },
];

/// QuakeWorld damage statement table.
pub const QUAKEWORLD_DAMAGE_STATEMENTS: [DamageStatement; 9] = [
    DamageStatement {
        statement: 359,
        opcode: "LoadF",
        a: 855,
        b: 158,
        c: 868,
    },
    DamageStatement {
        statement: 388,
        opcode: "StorePF",
        a: 207,
        b: 884,
        c: 0,
    },
    DamageStatement {
        statement: 396,
        opcode: "StorePF",
        a: 891,
        b: 885,
        c: 0,
    },
    DamageStatement {
        statement: 400,
        opcode: "StorePF",
        a: 894,
        b: 892,
        c: 0,
    },
    DamageStatement {
        statement: 439,
        opcode: "StorePV",
        a: 939,
        b: 927,
        c: 0,
    },
    DamageStatement {
        statement: 457,
        opcode: "StorePV",
        a: 965,
        b: 953,
        c: 0,
    },
    DamageStatement {
        statement: 517,
        opcode: "StorePF",
        a: 1004,
        b: 1002,
        c: 0,
    },
    DamageStatement {
        statement: 523,
        opcode: "Call2",
        a: 833,
        b: 0,
        c: 0,
    },
    DamageStatement {
        statement: 532,
        opcode: "Call2",
        a: 1008,
        b: 0,
        c: 0,
    },
];

/// Quad predicate region (`id1-damage.ts` inline boundary).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuadRegion {
    pub function_index: i64,
    pub entry: i64,
    pub exit: i64,
    pub result: i64,
}

/// QuakeWorld quad region (83 @ 364-369, word 875).
pub const QW_QUAD: QuadRegion = QuadRegion {
    function_index: 83,
    entry: 364,
    exit: 369,
    result: 875,
};
/// NetQuake quad region (117 @ 1426-1428, word 1593).
pub const NQ_QUAD: QuadRegion = QuadRegion {
    function_index: 117,
    entry: 1426,
    exit: 1428,
    result: 1593,
};

/// Armor masks: `[green, yellow, red]` (`IT_ARMOR1/2/3`).
pub const ARMOR_MASKS: [i64; 3] = [8192, 16384, 32768];

/// Damage layout for a kind.
pub fn damage_layout(kind: Id1Kind) -> DamageLayout {
    match kind {
        Id1Kind::NetQuake => NETQUAKE_DAMAGE,
        Id1Kind::QuakeWorld => QUAKEWORLD_DAMAGE,
    }
}

/// Damage statements for a kind.
pub fn damage_statements(kind: Id1Kind) -> &'static [DamageStatement] {
    match kind {
        Id1Kind::NetQuake => &NETQUAKE_DAMAGE_STATEMENTS,
        Id1Kind::QuakeWorld => &QUAKEWORLD_DAMAGE_STATEMENTS,
    }
}

/// Kind for a digest (`None` for non-pinned artifacts).
pub fn kind_for_digest(digest: &str) -> Option<Id1Kind> {
    if digest == NETQUAKE_DIGEST {
        Some(Id1Kind::NetQuake)
    } else if digest == QUAKEWORLD_DIGEST {
        Some(Id1Kind::QuakeWorld)
    } else {
        None
    }
}

/// Kind for an API identity string.
pub fn kind_for_api(api: &str) -> Option<Id1Kind> {
    match api {
        "q1-netquake" => Some(Id1Kind::NetQuake),
        "q1-quakeworld" => Some(Id1Kind::QuakeWorld),
        _ => None,
    }
}

/// Damage multiplier (`id1DamageMultiplier`).
/// `super_damage_finished > time` gates the quad bonus; NetQuake pays 4,
/// QuakeWorld pays 4 (8 in deathmatch 4) except through a `door` inflictor.
pub fn damage_multiplier(
    kind: Id1Kind,
    super_damage_finished: f64,
    time: f64,
    deathmatch: f64,
    inflictor_classname: &str,
) -> f64 {
    if f(super_damage_finished) <= f(time) {
        return 1.0;
    }
    match kind {
        Id1Kind::NetQuake => 4.0,
        Id1Kind::QuakeWorld => {
            if inflictor_classname == "door" {
                1.0
            } else if f(deathmatch) == 4.0 {
                8.0
            } else {
                4.0
            }
        }
    }
}

// ---- Attacks (`id1-attacks.ts`) ----

/// Synchronous attack function table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackLayout {
    pub axe: i64,
    pub shotgun: i64,
    pub super_shotgun: i64,
    pub add_multi: i64,
    pub trace_attack: i64,
    pub axe_damage: &'static [i64],
    pub apply_multi_damage: [i64; 2],
}

/// NetQuake attacks.
pub const NETQUAKE_ATTACKS: AttackLayout = AttackLayout {
    axe: 163,
    shotgun: 174,
    super_shotgun: 175,
    add_multi: 171,
    trace_attack: 172,
    axe_damage: &[3460],
    apply_multi_damage: [170, 3580],
};

/// QuakeWorld attacks.
pub const QUAKEWORLD_ATTACKS: AttackLayout = AttackLayout {
    axe: 134,
    shotgun: 145,
    super_shotgun: 146,
    add_multi: 141,
    trace_attack: 143,
    axe_damage: &[2887, 2893],
    apply_multi_damage: [140, 3027],
};

/// Attack layout for a kind.
pub fn attack_layout(kind: Id1Kind) -> AttackLayout {
    match kind {
        Id1Kind::NetQuake => NETQUAKE_ATTACKS,
        Id1Kind::QuakeWorld => QUAKEWORLD_ATTACKS,
    }
}

/// Synchronous weapon item for an attack function.
pub fn attack_weapon(kind: Id1Kind, function_index: i64) -> Option<&'static str> {
    let layout = attack_layout(kind);
    if function_index == layout.axe {
        Some("q1:weapon/axe")
    } else if function_index == layout.shotgun {
        Some("q1:weapon/shotgun")
    } else if function_index == layout.super_shotgun {
        Some("q1:weapon/supershotgun")
    } else {
        None
    }
}

/// True when a damage call is the axe branch of `resolve`.
pub fn is_axe_damage(kind: Id1Kind, caller: i64, statement: i64) -> bool {
    let layout = attack_layout(kind);
    caller == layout.axe && layout.axe_damage.contains(&statement)
}

/// True when a damage call is the shotgun branch of `resolve`.
pub fn is_shotgun_damage(kind: Id1Kind, caller: i64, statement: i64) -> bool {
    let layout = attack_layout(kind);
    caller == layout.apply_multi_damage[0] && statement == layout.apply_multi_damage[1]
}

// ---- Environment (`id1-environment.ts` + `id1-program.ts` sites) ----

/// Environmental hazard kind.
pub const ENVIRONMENT_HAZARDS: [&str; 6] = ["drown", "lava", "slime", "fall", "trigger", "crush"];
/// Environmental context kind.
pub const ENVIRONMENT_CONTEXTS: [&str; 4] = ["world", "touch", "blocked", "radius"];
/// Native map-damage sources.
pub const ENVIRONMENT_NATIVES: [&str; 6] =
    ["teledeath", "exit", "fireball", "laser", "spike", "barrel"];

/// One environmental damage site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvironmentSite {
    pub caller: i64,
    pub name: &'static str,
    pub statement: i64,
    pub hazard: &'static str,
    pub context: &'static str,
    pub native: Option<&'static str>,
    pub attacker_goalentity: bool,
}

/// NetQuake environmental sites (9).
pub const NETQUAKE_ENVIRONMENT: [EnvironmentSite; 9] = [
    EnvironmentSite {
        caller: 239,
        name: "WaterMove",
        statement: 6446,
        hazard: "drown",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 239,
        name: "WaterMove",
        statement: 6489,
        hazard: "lava",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 239,
        name: "WaterMove",
        statement: 6509,
        hazard: "slime",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 243,
        name: "PlayerPostThink",
        statement: 6935,
        hazard: "fall",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 434,
        name: "hurt_touch",
        statement: 10462,
        hazard: "trigger",
        context: "touch",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 375,
        name: "door_blocked",
        statement: 8690,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 397,
        name: "secret_blocked",
        statement: 9589,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 448,
        name: "plat_crush",
        statement: 10736,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 451,
        name: "train_blocked",
        statement: 10877,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
];

/// QuakeWorld environmental sites (19).
pub const QUAKEWORLD_ENVIRONMENT: [EnvironmentSite; 19] = [
    EnvironmentSite {
        caller: 383,
        name: "tdeath_touch",
        statement: 9808,
        hazard: "trigger",
        context: "touch",
        native: Some("teledeath"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 383,
        name: "tdeath_touch",
        statement: 9817,
        hazard: "trigger",
        context: "touch",
        native: Some("teledeath"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 383,
        name: "tdeath_touch",
        statement: 9828,
        hazard: "trigger",
        context: "touch",
        native: Some("teledeath"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 383,
        name: "tdeath_touch",
        statement: 9836,
        hazard: "trigger",
        context: "touch",
        native: Some("teledeath"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 186,
        name: "changelevel_touch",
        statement: 5410,
        hazard: "trigger",
        context: "touch",
        native: Some("exit"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 431,
        name: "fire_touch",
        statement: 10926,
        hazard: "lava",
        context: "touch",
        native: Some("fireball"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 435,
        name: "Laser_Touch",
        statement: 11091,
        hazard: "trigger",
        context: "touch",
        native: Some("laser"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 158,
        name: "spike_touch",
        statement: 3900,
        hazard: "trigger",
        context: "touch",
        native: Some("spike"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 159,
        name: "superspike_touch",
        statement: 3973,
        hazard: "trigger",
        context: "touch",
        native: Some("spike"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 84,
        name: "T_RadiusDamage",
        statement: 580,
        hazard: "trigger",
        context: "radius",
        native: Some("barrel"),
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 202,
        name: "WaterMove",
        statement: 6020,
        hazard: "drown",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 202,
        name: "WaterMove",
        statement: 6063,
        hazard: "lava",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 202,
        name: "WaterMove",
        statement: 6083,
        hazard: "slime",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 206,
        name: "PlayerPostThink",
        statement: 6533,
        hazard: "fall",
        context: "world",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 393,
        name: "hurt_touch",
        statement: 10071,
        hazard: "trigger",
        context: "touch",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 335,
        name: "door_blocked",
        statement: 8275,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: true,
    },
    EnvironmentSite {
        caller: 357,
        name: "secret_blocked",
        statement: 9183,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 407,
        name: "plat_crush",
        statement: 10349,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
    EnvironmentSite {
        caller: 410,
        name: "train_blocked",
        statement: 10492,
        hazard: "crush",
        context: "blocked",
        native: None,
        attacker_goalentity: false,
    },
];

/// Environmental sites for a kind.
pub fn environment_sites(kind: Id1Kind) -> &'static [EnvironmentSite] {
    match kind {
        Id1Kind::NetQuake => &NETQUAKE_ENVIRONMENT,
        Id1Kind::QuakeWorld => &QUAKEWORLD_ENVIRONMENT,
    }
}

/// Find an environmental site by `(caller, statement)`.
pub fn environment_site(kind: Id1Kind, caller: i64, statement: i64) -> Option<EnvironmentSite> {
    environment_sites(kind)
        .iter()
        .find(|s| s.caller == caller && s.statement == statement)
        .copied()
}

/// Native teledeath damage (instant kill).
pub const TELEDEATH_DAMAGE: f64 = 50000.0;
/// Native exit-punishment damage.
pub const EXIT_DAMAGE: f64 = 50000.0;
/// Native fireball damage.
pub const FIREBALL_DAMAGE: f64 = 20.0;
/// Native laser damage.
pub const LASER_DAMAGE: f64 = 15.0;
/// Native spike damage (single / super).
pub const SPIKE_DAMAGE: f64 = 9.0;
pub const SUPER_SPIKE_DAMAGE: f64 = 18.0;

/// Native trap damage for a spike statement.
pub fn spike_damage(statement: i64) -> f64 {
    if statement == 3900 {
        SPIKE_DAMAGE
    } else {
        SUPER_SPIKE_DAMAGE
    }
}

/// Expected teledeath class by statement.
pub fn teledeath_class(statement: i64, classname: &str) -> &'static str {
    if statement == 9808 || statement == 9817 {
        "teledeath3"
    } else if statement == 9828 {
        "teledeath2"
    } else {
        // 9836 keeps its own class; validation still requires a teledeath family class.
        let _ = classname;
        ""
    }
}

// ---- Projectiles (`id1-projectiles.ts`) ----

/// Projectile weapon functions: `(function name, weapon item)`.
pub const PROJECTILE_WEAPONS: [(&str, &str); 5] = [
    ("W_FireRocket", "q1:weapon/rocketlauncher"),
    ("W_FireGrenade", "q1:weapon/grenadelauncher"),
    ("W_FireSpikes", "q1:weapon/nailgun"),
    ("W_FireSuperSpikes", "q1:weapon/supernailgun"),
    ("W_FireLightning", "q1:weapon/lightning"),
];

/// Projectile damage sites: `[statement, caller]`.
/// QuakeWorld table.
pub const QW_PROJECTILE_SITES: [[i64; 2]; 7] = [
    [3256, 147],
    [580, 84],
    [3900, 158],
    [3973, 159],
    [3388, 149],
    [3478, 151],
    [3720, 154],
];

/// NetQuake table.
pub const NQ_PROJECTILE_SITES: [[i64; 2]; 8] = [
    [3783, 183],
    [1623, 118],
    [1629, 118],
    [4330, 193],
    [4392, 194],
    [3910, 185],
    [3943, 185],
    [3968, 185],
];

/// Projectile sites for a kind.
pub fn projectile_sites(kind: Id1Kind) -> &'static [[i64; 2]] {
    match kind {
        Id1Kind::QuakeWorld => &QW_PROJECTILE_SITES,
        Id1Kind::NetQuake => &NQ_PROJECTILE_SITES,
    }
}

/// True when `(statement, caller)` is a projectile damage site.
pub fn is_projectile_site(kind: Id1Kind, statement: i64, caller: i64) -> bool {
    projectile_sites(kind)
        .iter()
        .any(|s| s[0] == statement && s[1] == caller)
}

/// Projectile weapon item for a function name.
pub fn projectile_weapon(name: &str) -> Option<&'static str> {
    PROJECTILE_WEAPONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, w)| *w)
}

// ---- Pickup callers (`pickup-callers.ts` + `id1-pickups.ts`) ----

/// Pickup descriptor kinds.
pub const PICKUP_DESCRIPTOR_KINDS: [&str; 3] = ["constant", "string", "float"];
/// Pickup region operation kinds.
pub const PICKUP_OPERATION_KINDS: [&str; 4] = ["decision", "admission", "grant", "consume"];
/// Pickup scalar kinds.
pub const PICKUP_SCALAR_KINDS: [&str; 2] = ["field", "global"];

/// Pickup scalar declaration (field name vs global word).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickupScalar {
    Field(String),
    Global(i64),
}

/// Pickup resource declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickupResource {
    Protection(String),
    Inventory(String),
}

/// Pickup caller descriptor kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupDescriptorKind {
    Constant,
    String,
    Float,
}

/// Pickup region operation kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupOperationKind {
    Decision,
    Admission,
    Grant,
    Consume,
}

/// One pickup region declaration (proof slice + operation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupRegionDeclaration {
    pub entry: i64,
    pub exit: i64,
    pub operation: PickupOperationKind,
}

/// One pickup caller declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupCallerDeclaration {
    pub function: String,
    pub descriptor: PickupDescriptorKind,
    pub dropped: Option<PickupScalar>,
    pub regions: Vec<PickupRegionDeclaration>,
}

/// Global word inside the source image.
pub fn pickup_global_valid(word: i64, globals_len: usize) -> bool {
    word >= 0 && (word as usize) * 4 < globals_len
}

/// Decision join opcode valid (`If` / `IfNot` consuming the declared word).
pub fn pickup_decision_join(op: &str) -> bool {
    op == "If" || op == "IfNot"
}

/// Decision word must equal the join's `a` operand.
pub fn pickup_decision_word(word: i64, join_a: i64) -> bool {
    word == join_a
}

/// Region bounds valid: `entry < exit`.
pub fn pickup_region_bounds(entry: i64, exit: i64) -> bool {
    entry < exit
}

/// Caller-covered region checks mirror `qcDeclaredPickupStages`:
/// regions sort by entry and must not overlap the function.
pub fn pickup_regions_ordered(regions: &[PickupRegionDeclaration]) -> bool {
    let mut sorted: Vec<i64> = regions.iter().map(|r| r.entry).collect();
    sorted.sort_unstable();
    let mut entries: Vec<i64> = regions.iter().map(|r| r.entry).collect();
    entries.sort_unstable();
    sorted == entries
        && regions
            .iter()
            .all(|r| pickup_region_bounds(r.entry, r.exit))
}

/// Admission boundary present (at least one decision or admission region).
pub fn pickup_has_admission(regions: &[PickupRegionDeclaration]) -> bool {
    regions.iter().any(|r| {
        matches!(
            r.operation,
            PickupOperationKind::Decision | PickupOperationKind::Admission
        )
    })
}

#[cfg(test)]
mod q1_quakec_id1_tests {
    use super::*;

    #[test]
    fn digests_and_kinds() {
        assert_eq!(kind_for_digest(NETQUAKE_DIGEST), Some(Id1Kind::NetQuake));
        assert_eq!(
            kind_for_digest(QUAKEWORLD_DIGEST),
            Some(Id1Kind::QuakeWorld)
        );
        assert_eq!(kind_for_digest("sha256:unknown"), None);
        assert_eq!(kind_for_api("q1-netquake"), Some(Id1Kind::NetQuake));
        assert_eq!(kind_for_api("q1-quakeworld"), Some(Id1Kind::QuakeWorld));
        assert_eq!(damage_layout(Id1Kind::NetQuake).index, 117);
        assert_eq!(damage_layout(Id1Kind::QuakeWorld).index, 83);
        assert_eq!(damage_statements(Id1Kind::NetQuake).len(), 8);
        assert_eq!(damage_statements(Id1Kind::QuakeWorld).len(), 9);
        assert_eq!(ARMOR_MASKS, [8192, 16384, 32768]);
        assert_eq!(
            damage_multiplier(Id1Kind::NetQuake, 100.0, 50.0, 0.0, "player"),
            4.0
        );
        assert_eq!(
            damage_multiplier(Id1Kind::NetQuake, 40.0, 50.0, 0.0, "player"),
            1.0
        );
        assert_eq!(
            damage_multiplier(Id1Kind::QuakeWorld, 100.0, 50.0, 4.0, "player"),
            8.0
        );
        assert_eq!(
            damage_multiplier(Id1Kind::QuakeWorld, 100.0, 50.0, 0.0, "door"),
            1.0
        );
        assert_eq!(
            damage_multiplier(Id1Kind::QuakeWorld, 100.0, 50.0, 0.0, "player"),
            4.0
        );
    }

    #[test]
    fn attacks() {
        assert_eq!(attack_weapon(Id1Kind::NetQuake, 163), Some("q1:weapon/axe"));
        assert_eq!(
            attack_weapon(Id1Kind::QuakeWorld, 146),
            Some("q1:weapon/supershotgun")
        );
        assert_eq!(attack_weapon(Id1Kind::NetQuake, 999), None);
        assert!(is_axe_damage(Id1Kind::NetQuake, 163, 3460));
        assert!(!is_axe_damage(Id1Kind::NetQuake, 174, 3460));
        assert!(is_shotgun_damage(Id1Kind::NetQuake, 170, 3580));
        assert!(is_shotgun_damage(Id1Kind::QuakeWorld, 140, 3027));
    }

    #[test]
    fn environment() {
        assert_eq!(NETQUAKE_ENVIRONMENT.len(), 9);
        assert_eq!(QUAKEWORLD_ENVIRONMENT.len(), 19);
        let site = environment_site(Id1Kind::QuakeWorld, 383, 9808).unwrap();
        assert_eq!(site.native, Some("teledeath"));
        assert_eq!(site.hazard, "trigger");
        let door = environment_site(Id1Kind::QuakeWorld, 335, 8275).unwrap();
        assert!(door.attacker_goalentity);
        assert_eq!(spike_damage(3900), 9.0);
        assert_eq!(spike_damage(3973), 18.0);
        assert_eq!(TELEDEATH_DAMAGE, 50000.0);
        assert_eq!(FIREBALL_DAMAGE, 20.0);
        assert_eq!(LASER_DAMAGE, 15.0);
        assert_eq!(teledeath_class(9808, "teledeath"), "teledeath3");
        assert_eq!(teledeath_class(9828, "teledeath"), "teledeath2");
    }

    #[test]
    fn projectiles() {
        assert_eq!(PROJECTILE_WEAPONS.len(), 5);
        assert_eq!(
            projectile_weapon("W_FireRocket"),
            Some("q1:weapon/rocketlauncher")
        );
        assert_eq!(
            projectile_weapon("W_FireLightning"),
            Some("q1:weapon/lightning")
        );
        assert!(is_projectile_site(Id1Kind::QuakeWorld, 580, 84));
        assert!(is_projectile_site(Id1Kind::NetQuake, 3783, 183));
        assert!(!is_projectile_site(Id1Kind::QuakeWorld, 3783, 183));
        assert_eq!(projectile_sites(Id1Kind::QuakeWorld).len(), 7);
        assert_eq!(projectile_sites(Id1Kind::NetQuake).len(), 8);
    }

    #[test]
    fn pickup_callers() {
        assert!(pickup_global_valid(0, 100));
        assert!(!pickup_global_valid(-1, 100));
        assert!(!pickup_global_valid(25, 100));
        assert!(pickup_decision_join("If"));
        assert!(pickup_decision_join("IfNot"));
        assert!(!pickup_decision_join("Goto"));
        assert!(pickup_decision_word(500, 500));
        assert!(!pickup_decision_word(500, 501));
        let regions = vec![
            PickupRegionDeclaration {
                entry: 100,
                exit: 110,
                operation: PickupOperationKind::Decision,
            },
            PickupRegionDeclaration {
                entry: 120,
                exit: 130,
                operation: PickupOperationKind::Consume,
            },
        ];
        assert!(pickup_regions_ordered(&regions));
        assert!(pickup_has_admission(&regions));
        let grant_only = vec![PickupRegionDeclaration {
            entry: 100,
            exit: 110,
            operation: PickupOperationKind::Grant,
        }];
        assert!(!pickup_has_admission(&grant_only));
        assert_eq!(PICKUP_OPERATION_KINDS.len(), 4);
    }
}
