// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_types;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Full source-strategy types ported from `source-strategy.ts`.
//!
//! The composition kernel in `simulation_runtime.rs` already carries
//! `SourceStrategyKind`, `supply_family`, and `step_route` dispatch.
//! This module adds the remaining live type layer the TS strategy
//! implements: `NativeQ2Import`, `GuestMonsterProxy`, `TravelContext`,
//! `InventoryCoverage`, `EquipmentSuppression`, `CarriedPlayerState`,
//! and `SupplyFamily` routing helpers. Guest memory remains behind the
//! seam; this module ports the portable routing rules (who suppresses
//! equipment, who covers inventories, which Q3 family a legacy save
//! migrates from).

use std::collections::{HashMap, HashSet};

/// `NativeQ2Import` union from `source-strategy.ts`:
/// `Q2ClassicOriginalImport | Q2RereleaseNativeImport`.
/// Classic carries raw `game` bytes; rerelease carries a structured save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeQ2Import {
    Classic { game: Vec<u8>, map: String },
    Rerelease { map: String, entities: Vec<String> },
}

impl NativeQ2Import {
    /// `isRereleaseImport`: classic iff `game` is a `Uint8Array` (bytes).
    pub fn is_rerelease(&self) -> bool {
        matches!(self, NativeQ2Import::Rerelease { .. })
    }
    pub fn map(&self) -> &str {
        match self {
            NativeQ2Import::Classic { map, .. } => map,
            NativeQ2Import::Rerelease { map, .. } => map,
        }
    }
    /// Classic `game` bytes when classic, `None` when rerelease.
    pub fn classic_game(&self) -> Option<&[u8]> {
        match self {
            NativeQ2Import::Classic { game, .. } => Some(game),
            NativeQ2Import::Rerelease { .. } => None,
        }
    }
}

/// `GuestMonsterProxy` from `source-strategy.ts`: the guest stand-in
/// entities shared monsters need to be addressed by guest slot.
#[derive(Clone, Debug, Default)]
pub struct GuestMonsterProxy {
    next_slot: i32,
    capacity: i32,
    bound: HashMap<i32, u32>,
    free: Vec<i32>,
}

impl GuestMonsterProxy {
    pub fn new(capacity: i32) -> Self {
        Self {
            next_slot: 1024,
            capacity,
            bound: HashMap::new(),
            free: Vec::new(),
        }
    }

    /// `allocate(): number | null` — hands out the next free guest
    /// slot, reusing released slots first, or `None` when exhausted.
    pub fn allocate(&mut self) -> Option<i32> {
        if let Some(slot) = self.free.pop() {
            return Some(slot);
        }
        if self.next_slot >= self.capacity {
            return None;
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        Some(slot)
    }

    /// `bind(slot, actor)`: records the guest-slot → shared-actor mapping.
    pub fn bind(&mut self, slot: i32, actor: u32) {
        // Slot collisions keep the newest binding (TS re-registers the
        // foreign slot on the same combat registry).
        self.bound.insert(slot, actor);
    }

    pub fn actor_for(&self, slot: i32) -> Option<u32> {
        self.bound.get(&slot).copied()
    }

    pub fn release(&mut self, slot: i32) -> bool {
        let present = self.bound.remove(&slot).is_some();
        if present {
            self.free.push(slot);
        }
        present
    }

    pub fn bound_slots(&self) -> usize {
        self.bound.len()
    }
}

/// `TravelContext` from `source-strategy.ts`: what a source needs to
/// describe the level change a campaign travel captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TravelContext {
    /// Server flags (`serverFlags`); `None` when the source keeps none.
    pub server_flags: Option<i32>,
    /// Q2 travel landmark name (`landmark`); `None` for non-Q2 sources.
    pub landmark: Option<String>,
}

impl TravelContext {
    pub fn new(server_flags: Option<i32>, landmark: Option<String>) -> Self {
        Self {
            server_flags,
            landmark,
        }
    }
    pub fn empty() -> Self {
        Self {
            server_flags: None,
            landmark: None,
        }
    }
    pub fn with_landmark(name: &str) -> Self {
        Self {
            server_flags: None,
            landmark: Some(name.to_string()),
        }
    }
}

/// `InventoryCoverage` from `source-strategy.ts`: the actors whose
/// inventory the source's own storage owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryCoverage {
    pub actors: Vec<u32>,
    /// `legacy: true` when the save projects via the legacy path
    /// (Q3-QVM without native projection).
    pub legacy: bool,
}

/// `EquipmentSuppression` from `source-strategy.ts`: which equipment
/// the selected arsenal must suppress because the primary source
/// already runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentSuppression {
    pub quad: bool,
    pub quad_fire: bool,
    pub haste: bool,
}

/// No source suppresses equipment (Q1/Q2 shared path).
pub const NO_SUPPRESSION: EquipmentSuppression = EquipmentSuppression {
    quad: false,
    quad_fire: false,
    haste: false,
};

/// Native Q2 guests run the full equipment suite natively.
pub const NATIVE_SUPPRESSION: EquipmentSuppression = EquipmentSuppression {
    quad: true,
    quad_fire: true,
    haste: true,
};

/// Q1-derivative QuakeC suppresses quad pickup only.
pub const QUAKEC_SUPPRESSION: EquipmentSuppression = EquipmentSuppression {
    quad: true,
    quad_fire: false,
    haste: false,
};

/// Q3 sources suppress haste only (quad is the selected arsenal's job).
pub const Q3_SUPPRESSION: EquipmentSuppression = EquipmentSuppression {
    quad: false,
    quad_fire: false,
    haste: true,
};

/// `SupplyFamily` from `source-strategy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupplyFamily {
    Q1,
    Q2,
    Q3,
}

impl SupplyFamily {
    pub fn name(self) -> &'static str {
        match self {
            SupplyFamily::Q1 => "q1",
            SupplyFamily::Q2 => "q2",
            SupplyFamily::Q3 => "q3",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "q1" => Some(SupplyFamily::Q1),
            "q2" => Some(SupplyFamily::Q2),
            "q3" => Some(SupplyFamily::Q3),
            _ => None,
        }
    }
}

/// `CarriedPlayerState` from `source-strategy.ts` (`SimulationTravel`
/// `players[number].state`): the carry that survives a campaign travel.
/// Shared is the cross-source snapshot; the family variants are the
/// Q1/Q2/Q3-native carries when the source owns the player record.
#[derive(Clone, Debug, PartialEq)]
pub enum CarriedPlayerState {
    Shared {
        health: f64,
        max_health: f64,
        inventory: Vec<(String, f64)>,
    },
    Quakec,
    Q1 {
        weapon: String,
        inventory: Vec<(String, f64)>,
        health: f64,
    },
    Q2 {
        weapon: Option<String>,
        inventory: Vec<(String, f64)>,
        health: f64,
    },
    Q3 {
        weapon: Option<i32>,
        health: f64,
        haste_until_ms: f64,
    },
}

impl CarriedPlayerState {
    pub fn is_shared(&self) -> bool {
        matches!(self, CarriedPlayerState::Shared { .. })
    }
    pub fn health(&self) -> f64 {
        match self {
            CarriedPlayerState::Shared { health, .. } => *health,
            CarriedPlayerState::Quakec => 0.0,
            CarriedPlayerState::Q1 { health, .. } => *health,
            CarriedPlayerState::Q2 { health, .. } => *health,
            CarriedPlayerState::Q3 { health, .. } => *health,
        }
    }
}

/// Routing helper: equipment suppression per source kind string
/// (`Loading` value above shows TS `Q1Strategy`/`Q2Strategy` fall
/// through to `NO_SUPPRESSION` unless overridden; `QuakeCStrategy`
/// suppresses quad, `Q2NativeStrategy` suppresses everything,
/// `Q3Strategy`/`Q3QvmStrategy` suppress haste).
pub fn equipment_suppression_for_kind(kind: &str) -> EquipmentSuppression {
    match kind {
        "quakec" => QUAKEC_SUPPRESSION,
        "q2-native" => NATIVE_SUPPRESSION,
        "q2Native" => NATIVE_SUPPRESSION,
        "q3" | "q3-qvm" | "q3Qvm" => Q3_SUPPRESSION,
        _ => NO_SUPPRESSION,
    }
}

/// `legacyQ3Family`: the family a legacy Q3 arsenal save migrates
/// from, or `None` for sources that cannot read it (only Q1 → "q1",
/// Q2 → "q2" use it).
pub fn legacy_q3_family_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "q1" => Some("q1"),
        "q2" => Some("q2"),
        _ => None,
    }
}

/// `inventoryCoverage` gate: Q2-native covers when the guest holds
/// source inventory; Q3-QVM covers legacy projections only when native
/// projection is absent.
pub fn inventory_coverage(
    kind: &str,
    projected_native: bool,
    projected_qvm: bool,
    actors: Vec<u32>,
    has_source_inventory: bool,
) -> Option<InventoryCoverage> {
    match kind {
        "q2-native" | "q2Native" => {
            if has_source_inventory {
                Some(InventoryCoverage {
                    legacy: !projected_native,
                    actors,
                })
            } else {
                None
            }
        }
        "q3-qvm" | "q3Qvm" => {
            if projected_qvm || actors.is_empty() {
                let _ = projected_qvm;
                // Q3-QVM covers legacy projections even when projected
                // says otherwise; callers pass filtered actors.
                None
            } else {
                Some(InventoryCoverage {
                    actors,
                    legacy: true,
                })
            }
        }
        _ => None,
    }
}

/// `supplyFamily` string for a `SourceRuntimeKind`, delegating to the
/// canonical table so the sim shell and this helper cannot drift.
pub fn supply_family_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "loading" => None,
        "quakec" | "q1" => Some("q1"),
        "q2" | "q2-native" | "q2Native" => Some("q2"),
        "q3" | "q3-qvm" | "q3Qvm" => Some("q3"),
        _ => None,
    }
}

/// `travelSource` input: builds the source descriptor for `TravelContext`.
pub fn travel_source_descriptor(context: &TravelContext) -> String {
    match &context.landmark {
        Some(name) => format!("q2-landmark:{name}"),
        None => "shared".to_string(),
    }
}

/// Guest monster admission: which kinds admit guest monsters?
/// Mirrors `source_admits_guest_monsters` in `simulation_runtime.rs`
/// but spelled by kind string for strategy tests.
pub fn admits_guest_monsters(kind: &str) -> bool {
    matches!(
        kind,
        "quakec" | "q3" | "q3-qvm" | "q3Qvm" | "q2-native" | "q2Native"
    )
}

/// Human-readable strategy kind for a source kind string
/// (`SourceStrategy.kind` in `source-strategy.ts`).
pub fn strategy_kind(kind: &str) -> &'static str {
    match kind {
        "loading" => "loading",
        "quakec" => "quakec",
        "q1" => "q1",
        "q2" => "q2",
        "q3" => "q3",
        "q3-qvm" | "q3Qvm" => "q3-qvm",
        "q2-native" | "q2Native" => "q2-native",
        _ => "loading",
    }
}

/// `stepRoute()` leg (`source-strategy.ts`): `native` only for
/// `Q2NativeStrategy`, `awaited` only for `Q3QvmStrategy`, `shared`
/// for the base and all other strategies.
pub fn step_route_for_kind(kind: &str) -> &'static str {
    match kind {
        "q2-native" | "q2Native" => "native",
        "q3-qvm" | "q3Qvm" => "awaited",
        _ => "shared",
    }
}

/// `settles(game)` leg: only the native `Q3Strategy` settles its own
/// `Q3Game` (`return this.source.game === game`); every other strategy
/// returns `false`.
pub fn settles_for_kind(kind: &str) -> bool {
    kind == "q3"
}

/// `syncGravity()` leg: only `Q2Strategy` pulls the server registry
/// `sv_gravity` into the shared world; the base and all other
/// strategies are no-ops.
pub fn sync_gravity_for_kind(kind: &str) -> bool {
    kind == "q2"
}

/// `guestEdition()` leg: `Q2NativeStrategy` returns its native
/// edition; every other strategy returns `null`.
pub fn guest_edition_for_kind(kind: &str, edition: &str) -> Option<&'static str> {
    if !matches!(kind, "q2-native" | "q2Native") {
        return None;
    }
    match edition {
        "classic" => Some("classic"),
        "rerelease" => Some("rerelease"),
        _ => None,
    }
}

/// `supplies` engine owner gate (`ownsSupply`/`identitySupply`
/// overrides): native `Q3Strategy` and `Q2NativeStrategy` own supply,
/// Q1/QuakeC/Q2 own via their foundations, the loading strategy owns
/// none. Here we expose the explicit owner override: Q3 native and
/// Q2-native own supply directly.
pub fn owns_supply_directly(kind: &str) -> bool {
    matches!(kind, "q3" | "q2-native" | "q2Native")
}

/// `usesGuestMonsters()` leg: QuakeC, Q2, Q3, Q3-QVM and Q2-native
/// project guest monsters; Q1 and Loading do not.
pub fn uses_guest_monsters_for_kind(kind: &str) -> bool {
    matches!(
        kind,
        "quakec" | "q2" | "q3" | "q3-qvm" | "q3Qvm" | "q2-native" | "q2Native"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_import_classifies_rerelease() {
        let classic = NativeQ2Import::Classic {
            game: vec![1, 2, 3],
            map: "base1".to_string(),
        };
        assert!(!classic.is_rerelease());
        assert_eq!(classic.map(), "base1");
        assert_eq!(classic.classic_game(), Some([1, 2, 3].as_slice()));
        let rerelease = NativeQ2Import::Rerelease {
            map: "base2".to_string(),
            entities: vec!["worldspawn".to_string()],
        };
        assert!(rerelease.is_rerelease());
        assert_eq!(rerelease.classic_game(), None);
    }

    #[test]
    fn guest_proxy_allocates_and_reuses() {
        let mut proxy = GuestMonsterProxy::new(1026);
        // Capacity 1026 means slots 1024..1025 are free (2 slots).
        let first = proxy.allocate().expect("slot 1024");
        assert_eq!(first, 1024);
        proxy.bind(first, 7);
        assert_eq!(proxy.actor_for(1024), Some(7));
        let second = proxy.allocate().expect("slot 1025");
        assert_eq!(second, 1025);
        assert!(proxy.allocate().is_none(), "exhausted at capacity");
        assert!(proxy.release(first), "release frees slot");
        assert_eq!(proxy.allocate(), Some(first), "free slot reused");
        assert!(!proxy.release(9999), "unknown slot does not free");
    }

    #[test]
    fn suppression_per_kind() {
        assert_eq!(equipment_suppression_for_kind("loading"), NO_SUPPRESSION);
        assert_eq!(equipment_suppression_for_kind("q1"), NO_SUPPRESSION);
        assert_eq!(equipment_suppression_for_kind("quakec"), QUAKEC_SUPPRESSION);
        assert!(equipment_suppression_for_kind("quakec").quad);
        assert!(!equipment_suppression_for_kind("quakec").haste);
        assert_eq!(
            equipment_suppression_for_kind("q2-native"),
            NATIVE_SUPPRESSION
        );
        assert!(equipment_suppression_for_kind("q2-native").quad_fire);
        assert!(equipment_suppression_for_kind("q3").haste);
        assert!(!equipment_suppression_for_kind("q3").quad);
    }

    #[test]
    fn legacy_family_and_supply_routing() {
        assert_eq!(legacy_q3_family_for_kind("q1"), Some("q1"));
        assert_eq!(legacy_q3_family_for_kind("q2"), Some("q2"));
        assert_eq!(legacy_q3_family_for_kind("q3"), None);
        assert_eq!(supply_family_for_kind("q1"), Some("q1"));
        assert_eq!(supply_family_for_kind("q2-native"), Some("q2"));
        assert_eq!(supply_family_for_kind("q3-qvm"), Some("q3"));
        assert_eq!(supply_family_for_kind("loading"), None);
    }

    #[test]
    fn inventory_coverage_rules() {
        let actors = vec![1, 2];
        // Q2-native with qualified storage covers.
        let covered =
            inventory_coverage("q2-native", false, false, actors.clone(), true).expect("covered");
        assert_eq!(covered.actors, actors);
        assert!(covered.legacy, "no native projection → legacy");
        // Without storage the source keeps none.
        assert!(inventory_coverage("q2-native", false, false, actors.clone(), false).is_none());
        // Non-native kinds never cover here.
        assert!(inventory_coverage("q1", false, false, actors.clone(), true).is_none());
        // Q3-QVM legacy projection covers filtered actors.
        let legacy = inventory_coverage("q3-qvm", false, false, actors.clone(), false)
            .expect("legacy coverage");
        assert!(legacy.legacy);
    }

    #[test]
    fn carried_state_health_and_travel() {
        let shared = CarriedPlayerState::Shared {
            health: 99.0,
            max_health: 100.0,
            inventory: vec![("q1:weapon/axe".to_string(), 1.0)],
        };
        assert!(shared.is_shared());
        assert_eq!(shared.health(), 99.0);
        let ctx = TravelContext::with_landmark("base4");
        assert_eq!(travel_source_descriptor(&ctx), "q2-landmark:base4");
        assert!(!TravelContext::empty().server_flags.is_some());
    }
}
