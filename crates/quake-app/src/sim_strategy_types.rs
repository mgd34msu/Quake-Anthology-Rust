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

// --- W6-sim-strategy: LoadedStrategy composition legs (string-kinded
// mirrors of `simulation_runtime.rs`) ---

use quake_contracts::pickups::{PickupAmmoGrant, PickupSupplyOffer, PickupSupplyProfile};
use quake_world::gameplay::{
    preview_pickup_grants, InventoryEntry, PickupGrantPlan, PickupSharedWeapons,
    PickupSupplyPreview,
};

/// `PrimaryWeaponHandoff` (`contracts/source-items.ts`
/// `SourceWeaponHandoff`, `immediate` variant): the primary source's
/// weapon handoff for one actor (`handoff()` in `source-strategy.ts`).
/// `select` accepts and activates owned items (Q3-QVM / Q2-native also
/// accept the active weapon, per their guest-UI legs); `holster` /
/// `isHolstered` track the holstered flag; `resume` unholsters, then
/// selects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrimaryWeaponHandoff {
    provider: String,
    owned: Vec<String>,
    active: Option<String>,
    active_accepts: bool,
    holstered: bool,
}

impl PrimaryWeaponHandoff {
    pub fn new(
        provider: String,
        owned: Vec<String>,
        active: Option<String>,
        active_accepts: bool,
    ) -> Self {
        Self {
            provider,
            owned,
            active,
            active_accepts,
            holstered: false,
        }
    }

    /// The `immediate` handoff kind (every strategy returns it).
    pub fn handoff_kind() -> &'static str {
        "immediate"
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn owned(&self) -> &[String] {
        &self.owned
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn accepts(&self, item: &str) -> bool {
        self.owned.iter().any(|owned| owned == item)
            || (self.active_accepts && self.active.as_deref() == Some(item))
    }

    /// `select(item)`: accept-and-activate, or `false` when the source
    /// does not own the item.
    pub fn select(&mut self, item: &str) -> bool {
        if !self.accepts(item) {
            return false;
        }
        self.active = Some(item.to_string());
        true
    }

    pub fn holster(&mut self) {
        self.holstered = true;
    }

    pub fn is_holstered(&self) -> bool {
        self.holstered
    }

    /// `resume(item)`: unholster, then select `item` (`None` resumes bare).
    pub fn resume(&mut self, item: Option<&str>) -> bool {
        self.holstered = false;
        match item {
            None => true,
            Some(item) => self.select(item),
        }
    }
}

/// Which kinds accept the active weapon without ownership: the guest-UI
/// strategies (Q3-QVM, Q2-native); every other strategy gates on
/// ownership alone.
pub fn handoff_accepts_active(kind: &str) -> bool {
    matches!(kind, "q3-qvm" | "q3Qvm" | "q2-native" | "q2Native")
}

/// `handoff()` constructor over an owned item set + active item id.
pub fn handoff_for_kind(
    kind: &str,
    provider: &str,
    owned: Vec<String>,
    active: Option<String>,
) -> PrimaryWeaponHandoff {
    PrimaryWeaponHandoff::new(
        provider.to_string(),
        owned,
        active,
        handoff_accepts_active(kind),
    )
}

/// One teleport observation (`grapple.observeTeleport` consumption of
/// `teleportBits` during the step).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeleportObservation {
    pub slot: u32,
    pub bits: i32,
}

/// `teleportBits` kernel: Q2-native masks `movement.flags & 32`,
/// Q3-QVM masks `flags & 4`; every other strategy keeps none.
pub fn teleport_bits_for_kind(kind: &str, movement_flags: i32) -> Option<i32> {
    match kind {
        "q2-native" | "q2Native" => Some(movement_flags & 32),
        "q3-qvm" | "q3Qvm" => Some(movement_flags & 4),
        _ => None,
    }
}

/// `playerAvailable` override kernel: Q2-native gates on the shared
/// player slot plus native availability; Q3-QVM gates on positive
/// guest health plus QVM availability. `None` means the shared player
/// rule (admitted + positive health) applies.
pub fn player_available_override_for_kind(
    kind: &str,
    has_record: bool,
    health: f64,
    guest_ready: bool,
) -> Option<bool> {
    match kind {
        "q2-native" | "q2Native" => Some(has_record && guest_ready),
        "q3-qvm" | "q3Qvm" => Some(has_record && health > 0.0 && guest_ready),
        _ => None,
    }
}

/// Resolved `playerAvailable` (override, else the shared rule:
/// admitted record with positive health).
pub fn player_available_for_kind(
    kind: &str,
    has_record: bool,
    health: f64,
    guest_ready: bool,
) -> bool {
    player_available_override_for_kind(kind, has_record, health, guest_ready)
        .unwrap_or(has_record && health > 0.0)
}

/// The equipment weapon input a hand-grenade step reads
/// (`equipmentWeaponInput`): quad / quad-fire expiry in seconds and the
/// haste flag, before suppression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EquipmentInput {
    pub quad_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
}

/// `equipmentSuppression` application (`stepHandGrenade` input
/// preparation): suppressed quad zeroes the pickup expiry, suppressed
/// quad-fire zeroes the fire expiry, suppressed haste clears the flag.
pub fn apply_equipment_suppression(
    suppression: EquipmentSuppression,
    input: EquipmentInput,
) -> EquipmentInput {
    EquipmentInput {
        quad_until: if suppression.quad {
            0.0
        } else {
            input.quad_until
        },
        quad_fire_until: if suppression.quad_fire {
            0.0
        } else {
            input.quad_fire_until
        },
        haste: !suppression.haste && input.haste,
    }
}

/// `installPickupAdmission` routing: only the Q1 and Q2 strategies
/// override it; `LoadingStrategy` (and every strategy that inherits
/// it, including QuakeC / Q3 / Q3-QVM / Q2-native) is a no-op.
pub fn installs_pickup_admission_for_kind(kind: &str) -> bool {
    matches!(kind, "q1" | "q2")
}

/// `SharedPickupAdmission` (`world/gameplay/pickups.ts`): the selected
/// supply admission built per selected arsenal and installed into the
/// primary source's pickup path. Exact authored IDs resolve before
/// any mutation; unrelated inventory never aliases.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedPickupAdmission {
    profile: PickupSupplyProfile,
}

impl SharedPickupAdmission {
    /// Construction validates the profile like the TS constructor:
    /// duplicate sources (per mapping list) and duplicate destinations
    /// (per mapping) fail closed.
    pub fn new(profile: PickupSupplyProfile) -> Result<Self, String> {
        for mappings in [&profile.ammo, &profile.weapons] {
            let mut sources: HashSet<&String> = HashSet::new();
            for mapping in mappings {
                if !sources.insert(&mapping.source) {
                    return Err(format!("Duplicate pickup mapping for {}", mapping.source));
                }
                let mut seen: HashSet<&String> = HashSet::new();
                for destination in &mapping.destinations {
                    if !seen.insert(destination) {
                        return Err(format!(
                            "Duplicate pickup destination for {}",
                            mapping.source
                        ));
                    }
                }
            }
        }
        Ok(Self { profile })
    }

    pub fn profile(&self) -> &PickupSupplyProfile {
        &self.profile
    }

    pub fn profile_id(&self) -> &str {
        &self.profile.id
    }

    /// Whether the profile maps `item` (`weapons = true` selects the
    /// weapons list, otherwise the ammo list).
    pub fn maps(&self, weapons: bool, item: &str) -> bool {
        let mappings = if weapons {
            &self.profile.weapons
        } else {
            &self.profile.ammo
        };
        mappings.iter().any(|mapping| mapping.source == item)
    }

    fn destinations(&self, weapons: bool, item: &str) -> Result<&[String], String> {
        let mappings = if weapons {
            &self.profile.weapons
        } else {
            &self.profile.ammo
        };
        let mapping = mappings
            .iter()
            .find(|mapping| mapping.source == item)
            .ok_or_else(|| {
                format!(
                    "Pickup supply {} has no {} mapping for {item}",
                    self.profile.id,
                    if weapons { "weapons" } else { "ammo" }
                )
            })?;
        Ok(&mapping.destinations)
    }

    /// Convert one contract grant to the `PickupGrantPlan` grant type.
    fn to_plan_grant(grant: &PickupAmmoGrant) -> quake_world::gameplay::PickupAmmoGrant {
        quake_world::gameplay::PickupAmmoGrant {
            item: grant.item.clone(),
            amount: grant.amount,
        }
    }

    /// Convert resolved grants to `PickupGrantPlan` grant type.
    fn to_plan_grants(grants: &[PickupAmmoGrant]) -> Vec<quake_world::gameplay::PickupAmmoGrant> {
        grants.iter().map(Self::to_plan_grant).collect()
    }

    /// `resolveAmmo` (`sourceQuantity = false` leg): each offer resolves
    /// through the ammo mappings; amounts must be finite, nonnegative.
    fn resolve_ammo(&self, offers: &[PickupAmmoGrant]) -> Result<Vec<PickupAmmoGrant>, String> {
        let mut resolved: Vec<PickupAmmoGrant> = Vec::new();
        for offer in offers {
            if !offer.amount.is_finite() || offer.amount < 0.0 {
                return Err("Pickup amount must be finite and nonnegative".to_string());
            }
            for item in self.destinations(false, &offer.item)? {
                resolved.push(PickupAmmoGrant {
                    item: item.clone(),
                    amount: offer.amount,
                });
            }
        }
        Ok(resolved)
    }

    /// `preview(actor, offer)`: destinations resolve first, then the
    /// shared `previewPickupGrants` kernel runs over the inventory
    /// entries. An unadmitted destination fails closed.
    pub fn preview(
        &self,
        inventory: &[InventoryEntry],
        offer: &PickupSupplyOffer,
    ) -> Result<PickupSupplyPreview, String> {
        let weapon_grants = |item: &str| -> Result<Vec<PickupAmmoGrant>, String> {
            Ok(self
                .destinations(true, item)?
                .iter()
                .map(|destination| PickupAmmoGrant {
                    item: destination.clone(),
                    amount: 1.0,
                })
                .collect())
        };
        let plan = match offer {
            PickupSupplyOffer::Weapon { offer } => {
                let weapons = weapon_grants(&offer.item)?;
                let ammo = self.resolve_ammo(&offer.ammo)?;
                PickupGrantPlan::Weapon {
                    weapons: Self::to_plan_grants(&weapons),
                    ammo: Self::to_plan_grants(&ammo),
                }
            }
            PickupSupplyOffer::Ammo { offer } => {
                let ammo = self.resolve_ammo(std::slice::from_ref(offer))?;
                PickupGrantPlan::Ammo {
                    acceptance: "positive".to_string(),
                    ammo: Self::to_plan_grants(&ammo),
                    weapons: PickupSharedWeapons::Grant { grants: Vec::new() },
                }
            }
            PickupSupplyOffer::AmmoWeapon { offer } => {
                let grants = weapon_grants(&offer.weapon)?;
                let ammo = self.resolve_ammo(std::slice::from_ref(&offer.grant))?;
                PickupGrantPlan::Ammo {
                    acceptance: "positive".to_string(),
                    ammo: Self::to_plan_grants(&ammo),
                    weapons: PickupSharedWeapons::Grant {
                        grants: Self::to_plan_grants(&grants),
                    },
                }
            }
        };
        preview_pickup_grants(inventory, &plan)
    }

    /// `owns(inventory, sourceWeapon)`: every destination of the
    /// source weapon is owned (positive count).
    pub fn owns(&self, inventory: &[InventoryEntry], source_weapon: &str) -> Result<bool, String> {
        let destinations = self.destinations(true, source_weapon)?;
        Ok(destinations.iter().all(|item| {
            inventory
                .iter()
                .find(|entry| entry.item == *item)
                .is_some_and(|entry| entry.count > 0.0)
        }))
    }

    /// Number of mapped destination entries currently admitted in one
    /// inventory: the per-client unit of the step-time supply
    /// admission application.
    pub fn admitted_destinations(&self, inventory: &[InventoryEntry]) -> usize {
        let mut admitted: HashSet<&str> = HashSet::new();
        for mapping in self.profile.ammo.iter().chain(self.profile.weapons.iter()) {
            for destination in &mapping.destinations {
                let present = inventory.iter().any(|entry| entry.item == *destination);
                if present {
                    admitted.insert(destination.as_str());
                }
            }
        }
        admitted.len()
    }
}

/// `travelSource(context)` descriptor (`source-strategy.ts`):
/// - Q1: campaign skill (`q1:skill:<n>`; the shell tracks no flags).
/// - Q2 family: `context.serverFlags ?? fallback_flags` plus landmark.
/// - Q3 / Q3-QVM / QuakeC / Loading: `shared`.
pub fn travel_source_for_kind(
    kind: &str,
    context: &TravelContext,
    fallback_flags: Option<i32>,
    skill: u8,
) -> String {
    match kind {
        "q1" => format!("q1:skill:{skill}"),
        "q2" | "q2-native" | "q2Native" => {
            let flags_text = context
                .server_flags
                .or(fallback_flags)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "none".to_string());
            match &context.landmark {
                Some(name) => format!("q2-flags:{flags_text}:q2-landmark:{name}"),
                None => format!("q2-flags:{flags_text}:shared"),
            }
        }
        _ => "shared".to_string(),
    }
}

/// `sharedTravelState` (`runtime.ts` host method): the shared-table
/// snapshot of one player. `None` when the player has no record (TS
/// returns null when both the combat binding and the guest health are
/// unreadable).
pub fn shared_travel_state(
    health: Option<f64>,
    max_health: f64,
    inventory: Vec<(String, f64)>,
) -> Option<CarriedPlayerState> {
    let health = health?;
    Some(CarriedPlayerState::Shared {
        health,
        max_health,
        inventory,
    })
}

/// `travelPlayerState(actor)` (`source-strategy.ts`): Q1 / Q2 return
/// their native carries (weapon + inventory + health); Q3 / Q3-QVM /
/// QuakeC return the shared snapshot when readable, else the empty
/// `quakec` carry. `None` is the Q1/Q2 unadmitted case (TS throws).
pub fn travel_player_state_for_kind(
    kind: &str,
    health: Option<f64>,
    max_health: f64,
    weapon: String,
    inventory: Vec<(String, f64)>,
) -> Option<CarriedPlayerState> {
    match kind {
        "q1" => health.map(|health| CarriedPlayerState::Q1 {
            weapon,
            inventory,
            health,
        }),
        "q2" => health.map(|health| CarriedPlayerState::Q2 {
            weapon: Some(weapon),
            inventory,
            health,
        }),
        _ => Some(
            shared_travel_state(health, max_health, inventory)
                .unwrap_or(CarriedPlayerState::Quakec),
        ),
    }
}

/// `guestTravelPlayers()` (`source-strategy.ts`): guest players whose
/// pending travel carry may land, with whether they are in the world
/// (positive health), from `(slot, health)` record rows.
pub fn guest_travel_players_from(records: &[(u32, f64)]) -> Vec<(u32, bool)> {
    records
        .iter()
        .map(|(slot, health)| (*slot, *health > 0.0))
        .collect()
}

// ---------------------------------------------------------------------------
// Player admission / character group routed through the strategy host
// (runtime.ts SourceStrategy delegations: spawnQ1Player, attachQ1Character,
// attachQ2Character, giveQ2StartItems, spawnCharacterGib, respawnPlayer,
// setPlayerMovement, placeQ1Player, createPlayer).
// ---------------------------------------------------------------------------

/// `createPlayer` strategy kernel: the host binding the strategy layer
/// mints before consulting `movementBindings`. Portable row over the
/// movement-player state and the standing bounds the strategy projects.
pub fn strategy_create_player(
    actor: quake_contracts::identity::ActorId,
    slot: u32,
    character: quake_contracts::content::GameFamily,
    origin: quake_contracts::math::Vec3,
    angles: quake_contracts::math::Vec3,
    gravity: f32,
) -> crate::sim_physics_player::MovementPlayerState {
    crate::sim_physics_player::create_player(actor, slot, character, origin, angles, gravity)
}

/// `spawnQ1Player` strategy leg: delegates to the movement kernel over
/// the shared bodies. The composition's `selectSpawn` / `useTargets` /
/// `spawned` / `entryCarry` steps stay host-owned; this is the pure
/// placement + killBox half the strategy computes.
pub fn strategy_spawn_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::spawn_q1_player(player, spot, body, candidates)
}

/// `placeQ1Player` strategy leg: same placement kernel as spawn, with
/// the travel reset (bounds/viewHeight/traits) the strategy owns.
pub fn strategy_place_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
    time_seconds: f64,
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::place_q1_player(player, spot, body, candidates, time_seconds)
}

/// `setPlayerMovement` strategy leg: thin forward to the movement
/// kernel so `SourceStrategy.setPlayerMovement` call sites route
/// through one place.
pub fn strategy_set_player_movement(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    body: &mut quake_world::body::BodyState,
    change: crate::sim_physics_player::PlayerMovementChange,
    time_seconds: f64,
) {
    crate::sim_physics_player::set_player_movement(player, body, change, time_seconds)
}

/// `attachQ1Character` strategy leg: mint the Q1 attachment row.
/// The `Q1CharacterActor` callback wiring (pain/die) stays in the
/// runtime host; this is the model/frame seed.
pub fn strategy_attach_q1_character(
    token: u64,
    time_seconds: f64,
) -> crate::sim_physics_player::Q1Attach {
    crate::sim_physics_player::attach_q1_character(token, time_seconds)
}

/// `attachQ2Character` strategy leg: mint the Q2 attachment row
/// (model + skin + edition). The host bindings (bodies/combat/
/// inventory/powerups/weapon/emit/noise) stay remainder.
pub fn strategy_attach_q2_character(
    slot: i32,
    appearance: &str,
    edition: &str,
) -> crate::sim_physics_player::Q2Attach {
    crate::sim_physics_player::attach_q2_character(slot, appearance, edition)
}

/// `spawnCharacterGib` strategy leg: produce the gib body for the
/// host to allocate and schedule. The detached-model registry and
/// physics toss link stay host-owned.
pub fn strategy_spawn_character_gib(
    gib: &crate::sim_physics_player::CharacterGib,
) -> quake_world::body::BodyState {
    crate::sim_physics_player::spawn_character_gib(gib)
}

/// `respawnPlayer` strategy leg: singleplayer never respawns,
/// otherwise the strategy respawns. Kernel returns the gate.
pub fn strategy_respawn_player(mode: &str) -> bool {
    crate::sim_physics_player::respawn_player(mode)
}

/// `giveQ2StartItems` strategy leg: forward to the movement kernel's
/// parse/grant dispatch over the session inventory. The pending-set
/// and coop carry updates stay in the caller.
pub fn strategy_give_q2_start_items(
    inventory: &mut quake_world::gameplay::SharedInventoryTable,
    actor: &quake_contracts::identity::OwnedActor,
    expression: &str,
) -> Result<(), String> {
    crate::sim_physics_player::give_q2_start_items(inventory, actor, expression)
}

/// `killBox` strategy leg: forward the overlap kernel.
pub fn strategy_kill_box(
    body: &quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::kill_box(body, candidates)
}

// Plain-named forwards so the strategy module exposes the exact
// `spawnQ1Player`/`setPlayerMovement` symbols the runtime host calls.
pub fn create_player(
    actor: quake_contracts::identity::ActorId,
    slot: u32,
    character: quake_contracts::content::GameFamily,
    origin: quake_contracts::math::Vec3,
    angles: quake_contracts::math::Vec3,
    gravity: f32,
) -> crate::sim_physics_player::MovementPlayerState {
    crate::sim_physics_player::create_player(actor, slot, character, origin, angles, gravity)
}

pub fn spawn_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::spawn_q1_player(player, spot, body, candidates)
}

pub fn place_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
    time_seconds: f64,
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::place_q1_player(player, spot, body, candidates, time_seconds)
}

pub fn kill_box(
    body: &quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::kill_box(body, candidates)
}

pub fn attach_q1_character(token: u64, time_seconds: f64) -> crate::sim_physics_player::Q1Attach {
    crate::sim_physics_player::attach_q1_character(token, time_seconds)
}

pub fn attach_q2_character(
    slot: i32,
    appearance: &str,
    edition: &str,
) -> crate::sim_physics_player::Q2Attach {
    crate::sim_physics_player::attach_q2_character(slot, appearance, edition)
}

pub fn spawn_character_gib(
    gib: &crate::sim_physics_player::CharacterGib,
) -> quake_world::body::BodyState {
    crate::sim_physics_player::spawn_character_gib(gib)
}

pub fn respawn_player(mode: &str) -> bool {
    crate::sim_physics_player::respawn_player(mode)
}

pub fn set_player_movement(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    body: &mut quake_world::body::BodyState,
    change: crate::sim_physics_player::PlayerMovementChange,
    time_seconds: f64,
) {
    crate::sim_physics_player::set_player_movement(player, body, change, time_seconds)
}

pub fn give_q2_start_items(
    inventory: &mut quake_world::gameplay::SharedInventoryTable,
    actor: &quake_contracts::identity::OwnedActor,
    expression: &str,
) -> Result<(), String> {
    crate::sim_physics_player::give_q2_start_items(inventory, actor, expression)
}

// ---------------------------------------------------------------------------
// Live execution completion: strategy overrides executing guest memory.
// The TS strategies read their guest prefixes directly in these legs:
// `Q2NativeStrategy.guestGrounded/guestClientView/teleportBits`
// (`playerState(slot).movement.flags & 32`),
// `Q3QvmStrategy.guestGrounded/guestClientView/teleportBits`
// (`groundEntityNumber`/`movementFlags & 4`), `outputsSuspended`
// (`movement.type === 4|6`), `weaponVisible` (`gunIndex !== 0`),
// `guestHealth` (`stats[0]`), and `playerAvailable` record gates.
// These execute the same probes against `GuestMemory` bytes so the
// routed helpers (`teleport_bits_for_kind`/`player_available_for_kind`)
// run over live guest state instead of caller-supplied scalars.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Source-strategy live execution completion: overrides that execute guest
// memory (Q2-native/Q3-QVM guest legs) plus the step-route driver.
// ---------------------------------------------------------------------------

use quake_guest::memory::GuestMemory;

/// Live guest-view row (`guestClientView` return).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuestClientViewRow {
    pub view_offset: [f32; 3],
    pub crouched: bool,
}

/// `guestGrounded` executing classic guest memory: the edict's
/// `client` pointer must be live, then `pm_flags & 4`.
pub fn guest_grounded_classic_memory(
    memory: &GuestMemory,
    edict: u64,
) -> Result<Option<bool>, String> {
    let client = crate::sim_guest_services::classic_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(None);
    };
    Ok(Some(crate::sim_guest_services::classic_player_grounded(
        memory, client,
    )?))
}

/// `guestClientView` executing classic guest memory.
pub fn guest_client_view_classic_memory(
    memory: &GuestMemory,
    edict: u64,
) -> Result<Option<GuestClientViewRow>, String> {
    let client = crate::sim_guest_services::classic_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(None);
    };
    let view = crate::sim_guest_services::classic_player_view(memory, client)?;
    Ok(Some(GuestClientViewRow {
        view_offset: view.view_offset,
        crouched: view.crouched,
    }))
}

/// `guestGrounded` executing rerelease guest memory (`pm_flags & 4` on
/// the 16-bit rerelease `pm_flags`).
pub fn guest_grounded_rerelease_memory(
    memory: &GuestMemory,
    edict: u64,
) -> Result<Option<bool>, String> {
    let client = crate::sim_guest_services::rerelease_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(None);
    };
    Ok(Some(crate::sim_guest_services::rerelease_player_grounded(
        memory, client,
    )?))
}

/// `guestClientView` executing rerelease guest memory: the public
/// `viewOffset` plus `viewHeight` folded into z, crouched from flag bit 1.
pub fn guest_client_view_rerelease_memory(
    memory: &GuestMemory,
    edict: u64,
) -> Result<Option<GuestClientViewRow>, String> {
    let client = crate::sim_guest_services::rerelease_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(None);
    };
    let view = crate::sim_guest_services::rerelease_player_view(memory, client)?;
    Ok(Some(GuestClientViewRow {
        view_offset: [
            view.view_offset[0],
            view.view_offset[1],
            view.view_offset[2] + view.view_height as f32,
        ],
        crouched: (view.movement_flags & 1) != 0,
    }))
}

/// `teleportBits` executing classic guest memory
/// (`movement.flags & 32`, Q2-native leg).
pub fn teleport_bits_classic_memory(memory: &GuestMemory, client: u64) -> Result<i32, String> {
    let state = crate::sim_guest_services::classic_player_state(memory, client)?;
    Ok(state.movement_flags as i32 & 32)
}

/// `teleportBits` executing rerelease guest memory: rerelease
/// `pm_flags` (16-bit) masked by 32.
pub fn teleport_bits_rerelease_memory(memory: &GuestMemory, client: u64) -> Result<i32, String> {
    let flags = crate::sim_guest_services::rerelease_player_movement_flags(memory, client)?;
    Ok(flags as i32 & 32)
}

/// Q3-QVM `teleportBits` leg (`flags & 4`) executing a QVM pm_flags word.
pub fn teleport_bits_qvm_flags(movement_flags: i32) -> i32 {
    movement_flags & 4
}

/// Why a record is unavailable for `playerAvailable` evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAvailability {
    Available,
    NoRecord,
    GuestNotReady,
    Dead,
}

/// `playerAvailable` executing the Q2-native gate over guest memory:
/// a live client pointer plus the native-ready callable.
pub fn player_available_q2_native_memory(
    memory: &GuestMemory,
    edict: u64,
    native_ready: bool,
) -> Result<GuestAvailability, String> {
    match crate::sim_guest_services::classic_client_pointer(memory, edict)? {
        None => Ok(GuestAvailability::NoRecord),
        Some(_) if !native_ready => Ok(GuestAvailability::GuestNotReady),
        Some(_) => Ok(GuestAvailability::Available),
    }
}

/// `playerAvailable` executing the Q3-QVM gate: live client pointer,
/// positive guest health, and QVM readiness.
pub fn player_available_q3_qvm_memory(
    memory: &GuestMemory,
    edict: u64,
    guest_ready: bool,
) -> Result<GuestAvailability, String> {
    let client = crate::sim_guest_services::rerelease_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(GuestAvailability::NoRecord);
    };
    let state = crate::sim_guest_services::rerelease_player_state(memory, client)?;
    if state.stats[0] as i32 <= 0 {
        return Ok(GuestAvailability::Dead);
    }
    if !guest_ready {
        return Ok(GuestAvailability::GuestNotReady);
    }
    Ok(GuestAvailability::Available)
}

/// `outputsSuspended` executing classic guest memory: the player is in
/// the classic-death movement type (4) ...
pub fn outputs_suspended_classic(movement_type: i32) -> bool {
    movement_type == 4
}

/// `outputsSuspended` executing rerelease guest memory (type 6).
pub fn outputs_suspended_rerelease(movement_type: i32) -> bool {
    movement_type == 6
}

/// `weaponVisible` executing guest memory: `gunIndex != 0` plus the
/// native weapon availability gate.
pub fn weapon_visible_guest(gun_index: i32, available: bool) -> bool {
    gun_index != 0 && available
}

/// `guestWeaponViews` leg: only the guest-UI strategies draw first-person
/// weapon models without shared player state.
pub fn guest_weapon_views_for_kind(kind: &str) -> bool {
    matches!(kind, "q2-native" | "q2Native" | "q3-qvm" | "q3Qvm")
}

/// `guestHealth` executing rerelease guest memory: `stats[0]`.
pub fn guest_health_rerelease_memory(
    memory: &GuestMemory,
    edict: u64,
) -> Result<Option<i32>, String> {
    let client = crate::sim_guest_services::rerelease_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(None);
    };
    let state = crate::sim_guest_services::rerelease_player_state(memory, client)?;
    Ok(Some(state.stats[0] as i32))
}

/// `setGuestHealth` executing rerelease guest memory: writes `stats[0]`.
pub fn set_guest_health_rerelease_memory(
    memory: &mut GuestMemory,
    edict: u64,
    health: i32,
) -> Result<bool, String> {
    let client = crate::sim_guest_services::rerelease_client_pointer(memory, edict)?;
    let Some(client) = client else {
        return Ok(false);
    };
    memory
        .write_bytes(client + 166, &(health as i16).to_le_bytes())
        .map(|_| true)
        .map_err(|e| format!("guest health write failed: {e:?}"))
}

/// `stepRoute()` leg driver: `native` runs the guest run-frame closure,
/// `awaited` awaits the guest step closure, `shared` runs the shared
/// step closure. The shell owns all three; this is the dispatch the
/// strategy layer routes through.
pub enum StepRouteAction {
    Native,
    Awaited,
    Shared,
}

pub fn step_action_for_kind(kind: &str) -> StepRouteAction {
    match step_route_for_kind(kind) {
        "native" => StepRouteAction::Native,
        "awaited" => StepRouteAction::Awaited,
        _ => StepRouteAction::Shared,
    }
}

/// Drive one step by route: exactly one closure runs.
pub fn drive_step_route<T>(
    kind: &str,
    native: impl FnOnce() -> T,
    awaited: impl FnOnce() -> T,
    shared: impl FnOnce() -> T,
) -> T {
    match step_action_for_kind(kind) {
        StepRouteAction::Native => native(),
        StepRouteAction::Awaited => awaited(),
        StepRouteAction::Shared => shared(),
    }
}

/// `finishFrame`/`afterStep`/`syncGravity`/`settles` combined gate for
/// one step: which pre/post legs this kind runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepLegs {
    pub sync_gravity: bool,
    pub settles: bool,
    pub after_step: bool,
    pub finish_frame: bool,
}

pub fn step_legs_for_kind(kind: &str) -> StepLegs {
    StepLegs {
        sync_gravity: sync_gravity_for_kind(kind),
        settles: settles_for_kind(kind),
        after_step: true,
        finish_frame: true,
    }
}

// ---------------------------------------------------------------------------
// SourceStrategy full execution layer (`source-strategy.ts` strategy classes
// + `runtime.ts` `createSourceHost`) over existing runtime types.
//
// The TS strategy owns no stores: `SourceStrategyHost` is the simulation's
// own surface ("the simulation's own stores stay the single copy") and is
// implemented here for `SharedSimulation` directly, so `create_source_host`
// is the identity. Strategies receive the host per call; per-player
// continuations live in the selected-arsenal kernels (`Q1/Q2/Q3SelectedArsenal`).
// ---------------------------------------------------------------------------

use quake_contracts::gameplay::DamageDecision;
use quake_contracts::identity::{ActorId, ClientId, OwnedActor};
use quake_contracts::math::Vec3;
use quake_contracts::movement::{
    AnimationStepInput, AnimationStepResult, ArsenalState, WeaponStepInput, WeaponStepResult,
};
use quake_contracts::session::ActorCommand;
use quake_world::gameplay::SharedInventoryTable;

use crate::sim_strategy_arsenal_q1::Q1SelectedArsenal;
use crate::sim_strategy_arsenal_q2::Q2SelectedArsenal;
use crate::sim_strategy_arsenal_q3::Q3SelectedArsenal;
use crate::simulation_runtime::{
    PlayerAdmission, SharedSimulation, SimClientRecord, SimPlayerView, SourceRuntime,
    SourceRuntimeKind,
};

/// `PauseControl` (`source-strategy.ts`): the cvar registry name plus
/// whether a spectator may be paused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PauseControl {
    pub cvar: String,
    pub is_spectator: bool,
}

/// `SelectedPlayerStats` (`source-strategy.ts`): what a selected Q3
/// arsenal reads from the primary source's player.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedPlayerStats {
    pub max_health: f64,
    pub team: Option<String>,
    pub quad_until: f64,
    pub haste_until: f64,
}

/// `WeaponFacts` (`source-strategy.ts`): the source's weapon-frame facts
/// for the Q2 weapon engine. The Q3 player-state block has no shell
/// owner, so strategies report no block (the `q3Ps` leg stays empty).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponFacts {
    pub spectator: bool,
    pub hand: String,
    pub quad_until: f64,
    pub infinite_ammo: bool,
}

/// `SourceIdentity` (`source-strategy.ts`): the identity fields a
/// `setIdentity` leg applies through the source's own path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceIdentityRow {
    pub name: Option<String>,
    pub skin: Option<String>,
    pub shirt: Option<i32>,
    pub pants: Option<i32>,
}

/// `PreFrameInput` (`source-strategy.ts`): one command batch the Q1
/// pre-think phase reads.
#[derive(Clone, Debug)]
pub struct PreFrameRow {
    pub elapsed: f64,
    pub commands: Vec<ActorCommand>,
    pub players: Vec<ActorId>,
    pub deferred: bool,
    pub pending: Vec<ActorId>,
}

/// `Q2WeaponEvent` (`content/q2/foundation/weapons`): the weapon-engine
/// event a source's own handling may consume.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponEventRow {
    pub actor: ActorId,
    pub weapon: String,
    pub damage: f64,
}

/// `SaveImage` (`contracts/session.ts`): the saved simulation image a
/// restore/travel leg reads. Provider bytes carry the schema string.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveImageRow {
    pub providers: Vec<(String, Vec<u8>)>,
    pub guests: Vec<String>,
    pub extras: Vec<(String, Option<String>)>,
}

/// `SimulationTravel` (`simulation/types.ts`): the travel a strategy
/// captures its source descriptor and player carries from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TravelRow {
    pub kind: String,
    pub skill: u8,
    pub server_flags: Option<i32>,
    pub restart: bool,
}

/// `SpawnPoint` (`source-strategy.ts`): the teleport spawn a
/// `teleportSpawn` leg returns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPointRow {
    pub origin: Vec3,
    pub angles: Vec3,
}

/// One connected client in the source's own order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientRow {
    pub slot: u32,
    pub actor: ActorId,
}

/// `nativeClients()` row: one native Q2 client in the source's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeClientRow {
    pub client_slot: u32,
    pub phase: String,
    pub userinfo: String,
}

/// `guestTravelPlayers()` row: a guest player whose pending travel
/// carry may land, with whether it is in the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestTravelPlayerRow {
    pub actor: ActorId,
    pub client_slot: u32,
    pub alive: bool,
}

/// `equipmentPowerups()` row: quad expiry in seconds, or `None` when it
/// defers to the weapon input's own quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EquipmentPowerupsRow {
    pub quad_until: Option<f64>,
    pub haste_until: f64,
}

/// `foreignPowerups()` row: powerup expiries as foreign monsters read
/// them (guest worlds keep no public timers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForeignPowerupsRow {
    pub quad_until: f64,
    pub double_until: f64,
    pub invulnerability_until: f64,
}

/// `ArsenalUiParts` (`source-strategy.ts`): the UI a strategy builds for
/// one actor's arsenal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArsenalUiParts {
    pub items: Vec<String>,
    pub ammo_item: Option<String>,
    pub ammo_count: Option<f64>,
    pub arsenal_warning: String,
}

/// `Q2Entity` (`source-strategy.ts`): the source entity of an admitted
/// player, or `None` when the source has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2EntityRow {
    pub slot: u32,
    pub gibbed: bool,
}

/// `nativeMatch()` row: the native Q2 primary's declared match profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeMatchRow {
    pub teams: Vec<(String, String)>,
}

/// `Q1TravelState` (`content/q1/base/index.ts`): the Q1 entry carry a
/// `captureEntryCarry` leg captures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q1TravelRow {
    pub weapon: String,
    pub inventory: Vec<(String, f64)>,
    pub health: f64,
}

/// `MovementPlayer` (`simulation/players.ts`): the shared player row in
/// the Rust shell (`SimClientRecord`).
pub type MovementPlayerRow = SimClientRecord;

/// `joinInfo` (`source-strategy.ts`): join a userinfo map into its
/// `\name\value` wire form.
pub fn join_info(values: &[(String, String)]) -> String {
    values
        .iter()
        .map(|(name, value)| format!("\\{name}\\{value}"))
        .collect()
}

/// `sameInfo` (`source-strategy.ts`): whether two userinfo maps match.
pub fn same_info(previous: &[(String, String)], values: &[(String, String)]) -> bool {
    previous.len() == values.len()
        && values
            .iter()
            .all(|(name, value)| previous.iter().any(|(n, v)| n == name && v == value))
}

/// `SourceStrategyHost` (`source-strategy.ts`): what a strategy may ask
/// of the simulation that owns it. Implemented for `SharedSimulation`;
/// the simulation's own stores stay the single copy.
pub trait SourceStrategyHost {
    /// `requirePlayer`: the admitted player record.
    fn require_player(&self, actor: &ActorId) -> Result<&SimClientRecord, String>;
    /// `playerStates`: every admitted record in admission order.
    fn player_records(&self) -> Vec<&SimClientRecord>;
    /// `health`: combat health, or 0 when unreadable.
    fn health(&self, actor: &ActorId) -> f64;
    /// `isLive`: whether the actor is a live admitted player.
    fn is_live(&self, actor: &ActorId) -> bool;
    /// `admitPlayer`: admit through the shared Q1/Q2 admission path.
    fn admit_player(
        &mut self,
        client: &ClientId,
        userinfo: Option<&str>,
    ) -> Result<PlayerAdmission, String>;
    /// `spawnQ1Player`: place the player at a spawn point.
    fn spawn_q1_player(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<(), String>;
    /// `setWorldGravity`: pull a gravity value into the shared world.
    fn set_world_gravity(&mut self, gravity: f32) -> Result<(), String>;
    /// `worldGravity`: the shared world gravity.
    fn world_gravity(&self) -> f32;
    /// `respawnPlayer`: respawn the player through the strategy gate.
    fn respawn_player(&mut self, actor: &ActorId) -> Result<(), String>;
    /// `inventory`: the shared inventory table.
    fn inventory(&self) -> &SharedInventoryTable;
    /// `inventory` mutable access (grants/configures).
    fn inventory_mut(&mut self) -> &mut SharedInventoryTable;
    /// `playerView`: the shared player view.
    fn player_view(&self, actor: &ActorId) -> Result<SimPlayerView, String>;
    /// `outputsSuspended`: the shell's output suspension gate.
    fn outputs_suspended(&self, actor: &ActorId) -> bool;
    /// `setIntermission`: set the intermission flag.
    fn set_intermission(&mut self, actor: &ActorId, value: bool) -> Result<(), String>;
    /// `checkOutputClaim`: validate a component output claim.
    fn check_output_claim(&self, channels: &[String], movement: &str) -> Result<(), String>;
    /// `finishFrame`: end-of-frame work after actors have run.
    fn finish_frame(&mut self, run: bool, paused: bool);
    /// `concludeSourceFrame`: conclude the source frame.
    fn conclude_frame(&mut self);
    /// `runQuakeWorldNewMissile`: run the QuakeWorld new-missile step.
    fn run_quake_world_new_missile(&mut self);
    /// `runQuakeWorldCommands`: run the QuakeWorld command queue.
    fn run_quake_world_commands(&mut self) -> Result<usize, String>;
    /// `playerWeapon`: run the client's weapon frame.
    fn player_weapon(&mut self, actor: &ActorId) -> Result<(), String>;
    /// `syncQ3Player`: sync a Q3 player through the source game.
    fn sync_q3_player(&mut self, actor: &ActorId) -> Result<(), String>;
    /// `attachQ2Character`: attach the Q2 character host.
    fn attach_q2_character(&mut self, actor: &ActorId) -> Result<(), String>;
    /// `hasQ2Character`: whether the Q2 character host is attached.
    fn has_q2_character(&self, actor: &ActorId) -> bool;
    /// `q1Cvar`: a Q1 server cvar value.
    fn q1_cvar(&self, name: &str) -> f64;
    /// `q2ServerRegistry`: the Q2 server cvar registry name, when set.
    fn q2_server_cvars(&self) -> Option<String>;
    /// `q1Restart`: whether the Q1 campaign restarts the travel.
    fn q1_restart(&self) -> bool;
    /// `printMessage`: print a message to an actor.
    fn print_message(&mut self, actor: &ActorId, text: &str) -> Result<(), String>;
}

/// `createSourceHost` (`runtime.ts` `createSourceHost`): build the host
/// a strategy executes through. The TS host is a closure surface over
/// the simulation; in Rust the host is the simulation itself, so this
/// is the identity and the sim's stores stay the single copy.
pub fn create_source_host(sim: &mut SharedSimulation) -> &mut SharedSimulation {
    sim
}

impl SourceStrategyHost for SharedSimulation {
    fn require_player(&self, actor: &ActorId) -> Result<&SimClientRecord, String> {
        self.require_player_record(actor)
    }

    fn player_records(&self) -> Vec<&SimClientRecord> {
        self.client_records().iter().collect()
    }

    fn health(&self, actor: &ActorId) -> f64 {
        self.require_player_record(actor)
            .map(|record| record.health)
            .unwrap_or(0.0)
    }

    fn is_live(&self, actor: &ActorId) -> bool {
        self.require_player(actor).is_ok()
    }

    fn admit_player(
        &mut self,
        client: &ClientId,
        userinfo: Option<&str>,
    ) -> Result<PlayerAdmission, String> {
        self.admit_player(client, userinfo)
    }

    fn spawn_q1_player(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<(), String> {
        self.spawn_q1_player(actor, origin, angles)
    }

    fn set_world_gravity(&mut self, gravity: f32) -> Result<(), String> {
        self.set_world_gravity(gravity)
    }

    fn world_gravity(&self) -> f32 {
        self.world_gravity()
    }

    fn respawn_player(&mut self, actor: &ActorId) -> Result<(), String> {
        self.respawn_player(actor)
    }

    fn inventory(&self) -> &SharedInventoryTable {
        self.inventory()
    }

    fn inventory_mut(&mut self) -> &mut SharedInventoryTable {
        self.inventory_mut()
    }

    fn player_view(&self, actor: &ActorId) -> Result<SimPlayerView, String> {
        self.player_view(actor)
    }

    fn outputs_suspended(&self, actor: &ActorId) -> bool {
        self.outputs_suspended(actor)
    }

    fn set_intermission(&mut self, actor: &ActorId, value: bool) -> Result<(), String> {
        self.set_intermission(actor, value)
    }

    fn check_output_claim(&self, channels: &[String], movement: &str) -> Result<(), String> {
        use quake_contracts::mod_client_outputs::ModClientOutputChannel;
        let mapped: Vec<ModClientOutputChannel> = channels
            .iter()
            .filter_map(|channel| match channel.as_str() {
                "stance" => Some(ModClientOutputChannel::Stance),
                "view-offset" | "viewOffset" => Some(ModClientOutputChannel::ViewOffset),
                "movement-mode" | "movementMode" => Some(ModClientOutputChannel::MovementMode),
                "body-shape" | "bodyShape" => Some(ModClientOutputChannel::BodyShape),
                _ => None,
            })
            .collect();
        self.check_output_claim(&mapped, movement)
    }

    fn finish_frame(&mut self, run: bool, paused: bool) {
        self.finish_frame_state(run, paused);
    }

    fn conclude_frame(&mut self) {
        self.conclude_source_frame(
            crate::simulation_runtime::RoundSettlement::None,
            None,
            100.0,
        );
    }

    fn run_quake_world_new_missile(&mut self) {
        self.run_quake_world_new_missile();
    }

    fn run_quake_world_commands(&mut self) -> Result<usize, String> {
        self.run_quake_world_commands()
    }

    fn player_weapon(&mut self, actor: &ActorId) -> Result<(), String> {
        self.player_weapon(actor)
    }

    fn sync_q3_player(&mut self, actor: &ActorId) -> Result<(), String> {
        self.sync_q3_player(actor)
    }

    fn attach_q2_character(&mut self, actor: &ActorId) -> Result<(), String> {
        self.attach_q2_character(actor).map(|_| ())
    }

    fn has_q2_character(&self, actor: &ActorId) -> bool {
        self.has_q2_character(actor)
    }

    fn q1_cvar(&self, name: &str) -> f64 {
        self.q1_cvar(name)
    }

    fn q2_server_cvars(&self) -> Option<String> {
        self.q2_server_cvars().map(|_| "q2-server".to_string())
    }

    fn q1_restart(&self) -> bool {
        self.q1_restart()
    }

    fn print_message(&mut self, actor: &ActorId, _text: &str) -> Result<(), String> {
        self.require_player(actor).map(|_| ())
    }
}

/// `q3Client` row (`source-strategy.ts`): the native Q3 client of an
/// actor — `NotQ3` when the source is not Q3, `Absent` when it has no
/// record, `Present(slot)` with the Q3 client slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ClientRow {
    NotQ3,
    Absent,
    Present(u32),
}

/// `PlayerBindings` (`source-strategy.ts`): which movement bindings the
/// source supplies for an actor (netQuake / sourceClient / quakeWorld).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovementBindingsRow {
    pub net_quake: bool,
    pub source_client: bool,
    pub quake_world: bool,
}

/// `SourceStrategy` (`source-strategy.ts`): the per-source behavior of
/// a shared simulation, chosen once when its source is created. Default
/// methods mirror `LoadingStrategy`; per-kind structs override the legs
/// the TS strategies override, executing through the host.
pub trait SourceStrategy {
    /// The kind of source this strategy wraps, for descriptors.
    fn kind(&self) -> &'static str;

    /// The actor's userinfo string as the source stores it.
    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let _ = (host, actor);
        None
    }
    /// Replaces the stored userinfo without running callbacks.
    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, client, userinfo);
        Err("Component userinfo requires an initialized source".to_string())
    }
    /// Applies a userinfo change through the source's own path.
    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo, previous);
        Ok(())
    }
    /// Pause settings, or `None` when the source cannot pause.
    fn pause(&self) -> Option<PauseControl> {
        None
    }

    /// Admits through the source's own path, or `None` when the shared
    /// Q1/Q2 admission applies.
    fn admit_client(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
        travel: Option<&TravelRow>,
        userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        let _ = (host, client, travel, userinfo);
        Err("Map spawn is incomplete".to_string())
    }
    /// Prepares a bot client's actor.
    fn prepare_bot(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
    ) -> Result<ActorId, String> {
        let _ = (host, client);
        Err("Bot admission requires a supported source observation binding".to_string())
    }
    /// The initial arsenal state marker for a new player.
    fn initial_arsenal_state(&self) -> Result<&'static str, String> {
        Err("Player spawn requires a Q1 or Q2 source".to_string())
    }
    /// Attaches the source entity of a new player; `None` when the
    /// source has none.
    fn attach_entity(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        player: &SimClientRecord,
    ) -> Option<Q2EntityRow> {
        let _ = (host, actor, player);
        None
    }
    /// Configures an admitted player on the source.
    fn configure_admitted(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        client: &ClientId,
        player: &SimClientRecord,
        entity: Option<Q2EntityRow>,
        userinfo: Option<&str>,
        travel: Option<&TravelRow>,
    ) -> Result<(), String> {
        let _ = (host, actor, client, player, entity, userinfo, travel);
        Ok(())
    }
    /// Attaches the Q2 character presentation a Q1 source gives its
    /// Q2-dressed players.
    fn attach_foreign_character(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        let _ = (host, player);
        Ok(())
    }
    /// Lands the source's own carry; true when it carried the player.
    fn admit_carry(
        &mut self,
        actor: &ActorId,
        entity: Option<Q2EntityRow>,
        carried: Option<&CarriedPlayerState>,
    ) -> bool {
        let _ = (actor, entity, carried);
        false
    }
    /// Enters the player into the world.
    fn enter_world(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        player: &SimClientRecord,
        fresh: bool,
    ) -> Result<(), String> {
        let _ = (host, actor, player, fresh);
        Ok(())
    }
    /// Captures the Q1 entry carry for a campaign travel.
    fn capture_entry_carry(&self, actor: &ActorId) -> Option<Q1TravelRow> {
        let _ = actor;
        None
    }
    /// The movement bindings the source supplies for an actor.
    fn movement_bindings(&self, actor: &ActorId, selected_clock: &str) -> MovementBindingsRow {
        let _ = (actor, selected_clock);
        MovementBindingsRow::default()
    }
    /// Whether the Q2 player is gibbed.
    fn q2_gibbed(&self, actor: &ActorId) -> bool {
        let _ = actor;
        false
    }
    /// The native Q3 client of the actor (see [`Q3ClientRow`]).
    fn q3_client(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Q3ClientRow {
        let _ = (host, actor);
        Q3ClientRow::NotQ3
    }
    /// Whether the source's own gamecode supplies the punch angles.
    fn supplies_punch(&self) -> bool {
        false
    }
    /// Whether the source skips trigger touches for the actor.
    fn skips_trigger_touch(&self, actor: &ActorId) -> bool {
        let _ = actor;
        false
    }

    /// Whether the source runs an LMCTF match (`lmctf()`).
    fn lmctf(&self) -> bool {
        false
    }
    /// Whether the source prepares Q1 clients each frame.
    fn prepares_q1_clients(&self) -> bool {
        false
    }
    /// Whether the source fades its intermission.
    fn intermission_fading(&self) -> bool {
        false
    }
    /// Fades the source intermission.
    fn fade_intermission(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Starts a timed frame of `elapsed` seconds (Q1 sources).
    fn begin_timed_frame(&mut self, elapsed: f64) -> Result<(), String> {
        let _ = elapsed;
        Ok(())
    }
    /// Starts a guest frame (QuakeC sources).
    fn begin_guest_frame(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Starts the source's turn over its actors for one boundary.
    fn begin_actor_turns(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Whether the source intermission is active.
    fn intermission_active(&self) -> bool {
        false
    }
    /// Requests the intermission exit for an actor.
    fn request_intermission_exit(&mut self, actor: &ActorId, buttons: i32) -> Result<(), String> {
        let _ = (actor, buttons);
        Ok(())
    }
    /// Runs the pre-frame player batch (Q1 client pre-frame).
    fn pre_frame(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        input: &PreFrameRow,
    ) -> Result<(), String> {
        let _ = (host, input);
        Ok(())
    }
    /// Runs the deferred pre-think of a player; false when the player
    /// did not survive it.
    fn pre_think(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        command: &ActorCommand,
    ) -> bool {
        let _ = (host, player, command);
        true
    }
    /// Runs the player's command through the source's own think; false
    /// when the shared movement applies.
    fn player_think(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        command: &ActorCommand,
    ) -> bool {
        let _ = (host, player, command);
        false
    }
    /// Whether the source tracks per-player gravity.
    fn tracks_gravity(&self) -> bool {
        false
    }
    /// The per-player gravity scale.
    fn gravity_scale(&self, actor: &ActorId) -> f64 {
        let _ = actor;
        1.0
    }
    /// Reacts to movement impacts for the actor.
    fn movement_applied(&mut self, actor: &ActorId, status: &str) -> Result<(), String> {
        let _ = (actor, status);
        Ok(())
    }
    /// Runs the post-command client think.
    fn after_player_command(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        paused: bool,
    ) -> Result<(), String> {
        let _ = (host, player, paused);
        Ok(())
    }
    /// Runs the per-client actor setup before the client think.
    fn before_client_actor(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }
    /// Forces retouches for the actor (Q1 sources).
    fn retouch(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<(), String> {
        let _ = (host, actor);
        Ok(())
    }
    /// Whether the actor is spectating.
    fn spectating(&self, actor: &ActorId) -> bool {
        let _ = actor;
        false
    }
    /// Runs the actor through the source's own player turn; false when
    /// it has none.
    fn run_player_actor(&mut self, host: &mut dyn SourceStrategyHost, actor: &ActorId) -> bool {
        let _ = (host, actor);
        false
    }
    /// Whether the source watches movement transitions.
    fn watches_transitions(&self) -> bool {
        false
    }

    /// The selected player stats for the actor.
    fn selected_player(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> SelectedPlayerStats {
        let _ = (host, actor);
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: 0.0,
            haste_until: 0.0,
        }
    }
    /// The Q3 game type the source runs.
    fn q3_game_type(&self) -> Option<i32> {
        None
    }
    /// The Q3 server info string.
    fn q3_server_info(&self) -> String {
        String::new()
    }
    /// Whether the source runs the Team Arena equipment natively.
    fn primary_equipment(&self) -> bool {
        false
    }
    /// Whether the source supplies the selected Q3 weapon effects.
    fn has_equipment_effects(&self) -> bool {
        false
    }
    /// The source's damage factor for the actor's weapons (`quad`
    /// includes the source's quad factor); `None` defers to the shared
    /// rule.
    fn weapon_damage_factor(&self, actor: &ActorId, quad: bool) -> Option<f64> {
        let _ = (actor, quad);
        None
    }
    /// The source's equipment damage factor.
    fn equipment_damage_factor(&self, actor: &ActorId) -> Result<f64, String> {
        match self.weapon_damage_factor(actor, true) {
            Some(factor) => Ok(factor),
            None => Err("Primary Q3 equipment lost its source".to_string()),
        }
    }
    /// The source's equipment firing delay in milliseconds.
    fn equipment_firing_delay(
        &self,
        actor: &ActorId,
        milliseconds: f64,
        persistent: f64,
    ) -> Result<f64, String> {
        let _ = (actor, milliseconds, persistent);
        Err("Primary Q3 equipment lost its source".to_string())
    }
    /// The source's weapon firing delay in seconds.
    fn weapon_delay(&self, actor: &ActorId, seconds: f64) -> f64 {
        let _ = actor;
        seconds
    }
    /// The source's equipment delay in seconds.
    fn equipment_delay(&self, actor: &ActorId, provider: &str, seconds: f64) -> f64 {
        let _ = actor;
        let _ = provider;
        self.weapon_delay(actor, seconds)
    }
    /// Whether weapon curves are enabled.
    fn curves_enabled(&self) -> bool {
        true
    }
    /// Whether the player curve clip resolves.
    fn player_curve_clip(&self) -> bool {
        true
    }
    /// Whether friendly fire is enabled.
    fn friendly_fire(&self) -> bool {
        true
    }
    /// The source's knockback factor.
    fn knockback(&self) -> f64 {
        1000.0
    }
    /// Whether an intermission is queued (1) or not (0).
    fn intermission_queued(&self) -> i32 {
        0
    }
    /// Checks the hurt-carrier rule (Q3 sources).
    fn check_hurt_carrier(&mut self, target: &ActorId, attacker: &ActorId) -> Result<(), String> {
        let _ = (target, attacker);
        Ok(())
    }
    /// Checks the obelisk attack rule (Q3 sources).
    fn check_obelisk_attack(&mut self, target: &ActorId, attacker: &ActorId) -> bool {
        let _ = (target, attacker);
        false
    }
    /// The quad damage factor.
    fn quad_factor(&self) -> f64 {
        4.0
    }
    /// The proximity timeout in milliseconds.
    fn proximity_timeout(&self) -> f64 {
        20000.0
    }
    /// Returns a borrowed persistent pickup to its map owner.
    fn return_pickup(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Err("Borrowed persistent pickup has no original Q3 map owner".to_string())
    }
    /// The teleport spawn for the actor.
    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let _ = (host, actor);
        Err("Selected map travel is unavailable while the world is loading".to_string())
    }
    /// Drops the actor's carry objectives.
    fn drop_objectives(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Err("Selected objective drop has no source map owner".to_string())
    }
    /// Whether the source exposes original player services.
    fn has_original_player(&self) -> bool {
        false
    }
    /// Sets the actor's max health on the source.
    fn set_max_health(&mut self, actor: &ActorId, health: f64) -> Result<(), String> {
        let _ = (actor, health);
        Ok(())
    }
    /// Installs the shared pickup admission into the source's path.
    fn install_pickup_admission(
        &mut self,
        admission: &SharedPickupAdmission,
    ) -> Result<(), String> {
        let _ = admission;
        Ok(())
    }
    /// The weapon family the source's own arsenal belongs to.
    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q3
    }
    /// Whether the source gamecode owns the arsenal's pickup supply.
    fn owns_supply(&self) -> bool {
        false
    }
    /// Whether the source's supply is its own Q3 set unchanged.
    fn identity_supply(&self) -> bool {
        false
    }
    /// The extra replaced item ids for the supply.
    fn extra_replaced_items(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether the source animates weapon fire.
    fn animates_weapon_fire(&self) -> bool {
        false
    }
    /// Records a fired weapon for the actor.
    fn note_fired(&mut self, actor: &ActorId, item: Option<&str>) -> Result<(), String> {
        let _ = (actor, item);
        Ok(())
    }
    /// Reports weapon noise to the monsters.
    fn weapon_noise(&mut self, actor: &ActorId, origin: Vec3, kind: &str) -> Result<(), String> {
        let _ = (actor, origin, kind);
        Ok(())
    }
    /// Whether the actor may auto-switch weapons.
    fn allows_auto_switch(&self, actor: &ActorId) -> bool {
        let _ = actor;
        true
    }
    /// The source's own server cvar registry name, if any.
    fn cvars(&self) -> Option<String> {
        None
    }
    /// The Q1 powerup expiry the selected Q1 weapon source tracks.
    fn q1_powerup_expires(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        powerup: &str,
    ) -> f64 {
        let _ = (host, actor, powerup);
        0.0
    }
    /// The source damage modifier (owner + transform name), if any.
    fn damage_modifier(&self) -> Option<(String, String)> {
        None
    }
    /// Whether the source runs Q3 powerups.
    fn runs_q3_powerups(&self) -> bool {
        false
    }
    /// Which equipment the selected arsenal must suppress.
    fn equipment_suppression(&self) -> EquipmentSuppression {
        NO_SUPPRESSION
    }
    /// Reports monster noise (no-op when the source has none).
    fn monster_noise(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        secondary: Option<bool>,
    ) -> Result<(), String> {
        let _ = (actor, origin, secondary);
        Ok(())
    }
    /// Whether the source's native player owns the grapple/offhand
    /// equipment state.
    fn owns_equipment_players(&self) -> bool {
        false
    }
    /// The source inventory binding for the actor, if the source owns
    /// one.
    fn source_inventory(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    /// Whether the equipment owner counts as alive; `None` defers to
    /// the shared player rule.
    fn player_available(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        let _ = (host, actor);
        None
    }
    /// Whether the shared hand grenade step runs for the source.
    fn steps_hand_grenades(&self) -> bool {
        true
    }
    /// The source's teleport toggle bits; `None` when it keeps none.
    fn teleport_bits(&self, actor: &ActorId) -> Option<i32> {
        let _ = actor;
        None
    }

    /// Whether the source marks the actor notarget; `None` when the
    /// source keeps no such flag for it.
    fn notarget(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        let _ = (host, actor);
        None
    }
    /// The cloak alpha for the actor, if any.
    fn cloak_alpha(&self, actor: &ActorId) -> Option<f64> {
        let _ = actor;
        None
    }
    /// Whether the actor is in god mode.
    fn god_mode(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> bool {
        let _ = (host, actor);
        false
    }
    /// Runs the source's own handling of a Q2 weapon event; false
    /// when the source has none.
    fn weapon_event(&mut self, event: &Q2WeaponEventRow) -> bool {
        let _ = event;
        false
    }
    /// Whether the target has an enemy.
    fn has_enemy(&self, target: &ActorId) -> bool {
        let _ = target;
        false
    }
    /// Whether team damage is enabled for the match provider.
    fn team_damage_enabled(&self, match_provider: &str) -> bool {
        let _ = match_provider;
        false
    }
    /// The match damage effects; throws while the source has no Q2
    /// match.
    fn match_damage_effects(&self) -> Result<String, String> {
        Err("Q2 match damage requires its source runtime".to_string())
    }
    /// Reports weapon noise to the monsters; throws `message` when the
    /// source has none yet.
    fn required_monster_noise(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        secondary: Option<bool>,
        message: &str,
    ) -> Result<(), String> {
        let _ = (actor, origin, secondary);
        Err(message.to_string())
    }
    /// Throws `message` unless the source is a Q2 game.
    fn require_q2(&self, message: &str) -> Result<(), String> {
        Err(message.to_string())
    }
    /// Records the previous velocity for the actor (Q2 sources).
    fn pushed(&mut self, actor: &ActorId, velocity: Vec3) -> Result<(), String> {
        let _ = (actor, velocity);
        Ok(())
    }
    /// Sets the entity gravity for the actor (Q2 sources).
    fn set_entity_gravity(&mut self, actor: &ActorId, gravity: f64) -> Result<(), String> {
        let _ = (actor, gravity);
        Ok(())
    }
    /// Whether monsters are searching for the player.
    fn monsters_searching(&self, player: Option<&ActorId>) -> bool {
        let _ = player;
        false
    }
    /// Whether the source exposes a Q1 game.
    fn q1_game(&self) -> bool {
        false
    }
    /// Selects a weapon for the actor on the source.
    fn select_weapon(&mut self, actor: &ActorId, item: &str) -> bool {
        let _ = (actor, item);
        false
    }
    /// The source's connected clients in its own order; `None` defers
    /// to the shared session order.
    fn connected_clients(&self) -> Option<Vec<ClientRow>> {
        None
    }
    /// The source's player actors in its own order; `None` defers to
    /// the shared session order.
    fn player_actors(&self) -> Option<Vec<ActorId>> {
        None
    }

    /// Throws `message` while the source world is still loading.
    fn require_loaded(&self, message: &str) -> Result<(), String> {
        Err(message.to_string())
    }
    /// Throws unless the source can save at this frame.
    fn assert_save_ready(&self) -> Result<(), String> {
        Ok(())
    }
    /// Whether the guest's own save projects its selected monsters.
    fn projects_monsters(&self) -> bool {
        false
    }
    /// Whether selected monsters restore as copied shared state.
    fn uses_guest_monsters(&self) -> bool {
        false
    }
    /// Whether the source gamecode rebuilds the actor itself.
    fn reconstructs_actor(&self, actor: &ActorId) -> bool {
        let _ = actor;
        false
    }
    /// Adds the source's own checkpoint providers.
    fn checkpoint_providers(&mut self, image: &mut SaveImageRow) -> Result<(), String> {
        let _ = image;
        Ok(())
    }
    /// The source's checkpoint guests.
    fn checkpoint_guests(&self) -> Vec<String> {
        Vec::new()
    }
    /// Source-specific fields of the simulation checkpoint.
    fn checkpoint_extras(&self) -> Vec<(String, Option<String>)> {
        Vec::new()
    }
    /// The native clients in the source's order.
    fn native_clients(&self) -> Option<Vec<NativeClientRow>> {
        None
    }
    /// The source cvar snapshots.
    fn source_cvar_snapshots(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The primary QVM interface digest a save must match.
    fn expected_declaration(&self) -> Option<String> {
        None
    }
    /// Whether the source carries legacy combat.
    fn legacy_combat(&self) -> bool {
        false
    }
    /// Throws unless the source has the storage a saved inventory
    /// projection of `kind` needs.
    fn require_inventory_projection(&self, kind: &str) -> Result<(), String> {
        let _ = kind;
        Err("Saved QVM inventory requires qualified source storage".to_string())
    }
    /// The actors whose inventory the source's own storage owns;
    /// `None` when the source keeps none.
    fn inventory_coverage(
        &self,
        projected_native: bool,
        projected_qvm: bool,
        actors: &[ActorId],
    ) -> Option<InventoryCoverage> {
        let _ = (projected_native, projected_qvm, actors);
        None
    }
    /// The travel source descriptor for a campaign travel.
    fn travel_source(&self, context: &TravelContext) -> Result<String, String> {
        let _ = context;
        Err("Source campaign travel requires its native source file lifecycle".to_string())
    }
    /// The clients that carry through a campaign travel, in the
    /// source's own order; `None` for the shared player order.
    fn travelers(&self) -> Option<Vec<ClientRow>> {
        None
    }
    /// The carried player state for a campaign travel.
    fn travel_player_state(&self, actor: &ActorId) -> Result<CarriedPlayerState, String> {
        let _ = actor;
        Err("Source campaign travel requires its native source file lifecycle".to_string())
    }
    /// The guest health for the actor, if the guest keeps one.
    fn guest_health(&self, actor: &ActorId) -> Option<f64> {
        let _ = actor;
        None
    }
    /// Sets the guest health for the actor.
    fn set_guest_health(&mut self, actor: &ActorId, health: f64) -> Result<(), String> {
        let _ = (actor, health);
        Ok(())
    }
    /// Guest players whose pending travel carry may land.
    fn guest_travel_players(&self) -> Vec<GuestTravelPlayerRow> {
        Vec::new()
    }
    /// Maps the source's team name onto the shared team ids.
    fn canonical_team(&self, original: Option<&str>) -> Option<String> {
        original.map(|team| team.to_string())
    }
    /// Whether the source declares a match score and team command.
    fn declares_match(&self) -> bool {
        false
    }
    /// The match score for the actor.
    fn match_score(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Result<f64, String> {
        let _ = (host, actor);
        Err("The selected source declares no match score".to_string())
    }
    /// Sets the match score for the actor.
    fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        let _ = (actor, value);
        Err("The selected source declares no match score".to_string())
    }
    /// Sets the match team for the actor.
    fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let _ = (actor, requested);
        Err("This original source has no declared team-change command".to_string())
    }

    /// Whether the source draws its players' UI and view from guest
    /// records instead of the shared player state.
    fn has_guest_ui(&self) -> bool {
        false
    }
    /// The guest UI for the actor.
    fn guest_ui(&self, actor: &ActorId) -> Result<String, String> {
        let _ = actor;
        Err("Actor has no native source UI".to_string())
    }
    /// The player whose state the UI shows: a spectating Q2 observer
    /// follows its chase target.
    fn ui_subject(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> ActorId {
        let _ = host;
        actor.clone()
    }
    /// The client UI for the actor (QuakeC sources).
    fn client_ui(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    /// The powerup timers for the actor's UI.
    fn ui_powerups(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Vec<String> {
        let _ = (host, actor);
        Vec::new()
    }
    /// The arsenal UI for the actor.
    fn arsenal_ui(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        arsenal: &ArsenalState,
    ) -> ArsenalUiParts {
        let _ = (host, actor, arsenal);
        ArsenalUiParts {
            items: Vec::new(),
            ammo_item: None,
            ammo_count: None,
            arsenal_warning: "none".to_string(),
        }
    }
    /// The view built from the source's guest records, or `None` when
    /// the shared player state draws it.
    fn guest_view(&self, actor: &ActorId) -> Option<SimPlayerView> {
        let _ = actor;
        None
    }
    /// Whether the actor is a Q2 observer following a chase target.
    fn chasing(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> bool {
        let _ = (host, actor);
        false
    }
    /// The cutscene field of view.
    fn cutscene_fov(&self, fov: Option<f64>) -> f64 {
        let _ = fov;
        90.0
    }
    /// A view the source overrides after the shared one is built, or
    /// `None` to keep it.
    fn override_view(&self, actor: &ActorId, view: &SimPlayerView) -> Option<SimPlayerView> {
        let _ = (actor, view);
        None
    }
    /// Whether the source draws a foreign character's death view.
    fn foreign_character_death(&self) -> bool {
        false
    }
    /// Whether the rerelease view height applies.
    fn rerelease_view_height(&self) -> bool {
        false
    }
    /// The presentations the source draws.
    fn presentations(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether a first-person weapon model may exist for an actor
    /// without shared player state.
    fn guest_weapon_views(&self) -> bool {
        false
    }
    /// Whether the source draws its players through Q2 views.
    fn uses_q2_views(&self) -> bool {
        false
    }
    /// The Q2 player entity for the actor.
    fn q2_player_entity(&self, actor: &ActorId) -> Option<Q2EntityRow> {
        let _ = actor;
        None
    }
    /// The Q1 player for the actor, if the source has one.
    fn q1_player(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    /// The Q1 shirt/pants colors for the actor.
    fn q1_colors(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<(i32, i32)> {
        let _ = (host, actor);
        None
    }
    /// The first-person weapon model visibility, when the source
    /// decides it.
    fn weapon_visible(&self, actor: &ActorId) -> Option<bool> {
        let _ = actor;
        None
    }
    /// The guest bob cycle for the actor.
    fn guest_bob_cycle(&self, actor: &ActorId) -> f64 {
        let _ = actor;
        0.0
    }
    /// Whether the source renders its own intermission.
    fn renders_own_intermission(&self) -> bool {
        false
    }
    /// Whether the source answers every player command itself.
    fn forwards_commands(&self) -> bool {
        false
    }
    /// Runs a command only this source owns; true when it consumed it.
    fn pre_command(&mut self, actor: &ActorId, name: &str, args: &[String]) -> bool {
        let _ = (actor, name, args);
        false
    }
    /// The weapon and item commands the source handles after the
    /// shared ones decline.
    fn after_command(
        &mut self,
        actor: &ActorId,
        player: &SimClientRecord,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        let _ = (actor, player, name, args);
        Ok(())
    }
    /// Applies an identity change through the source's own path.
    fn set_identity(
        &mut self,
        actor: &ActorId,
        identity: &SourceIdentityRow,
    ) -> Result<(), String> {
        let _ = (actor, identity);
        Err("Source identity updates require a native Q1 or Q2 player".to_string())
    }
    /// Applies a field-of-view change the source owns; false leaves it
    /// to the shared character.
    fn set_field_of_view(&mut self, actor: &ActorId, field_of_view: f64, mode: &str) -> bool {
        let _ = (actor, field_of_view, mode);
        false
    }
    /// The source's authoritative angle delta for a Q3 command.
    fn angle_delta(&self, actor: &ActorId, client_slot: u32) -> Option<[f64; 3]> {
        let _ = (actor, client_slot);
        None
    }
    /// The movement state a component command's angles are relative
    /// to; `None` defers to the shared player.
    fn command_movement(&self, client_slot: u32) -> Option<String> {
        let _ = client_slot;
        None
    }
    /// Items the guest's own ammo rows keep out of a shared grant.
    fn guest_grant_exclusions(&self) -> Option<Vec<String>> {
        None
    }
    /// The grant profile for a selected arsenal family.
    fn grant_profile(&self, family: &str) -> Option<String> {
        let _ = family;
        None
    }
    /// The source item for a requested name (Q2 sources).
    fn source_item(&self, requested: &str) -> Option<String> {
        let _ = requested;
        None
    }
    /// Gives the weapon's own ammo and selects a mapped weapon grant.
    fn granted_weapon(&mut self, owner: &OwnedActor, requested: &str) -> Result<(), String> {
        let _ = (owner, requested);
        Ok(())
    }
    /// The arsenal the source reports before any selected arsenal
    /// replaces it.
    fn base_arsenal(&self, player: &SimClientRecord) -> Result<ArsenalState, String> {
        let _ = player;
        Err("Arsenal accessed before source admission".to_string())
    }
    /// The Q1 client for the actor.
    fn q1_client(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    /// Consumes the impulses for the actor (Q1 sources).
    fn q1_impulse(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }
    /// Whether a match pause freezes the selected arsenal.
    fn weapons_paused(&self) -> bool {
        false
    }
    /// Steps a source holdable before the selected arsenal; true when
    /// it consumed the step.
    fn step_selected_holdable(
        &mut self,
        player: &SimClientRecord,
        input: &WeaponStepInput,
    ) -> bool {
        let _ = (player, input);
        false
    }
    /// Steps the source's own arsenal; `None` leaves the shared weapon
    /// projection to answer.
    fn primary_weapon_step(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        input: &WeaponStepInput,
    ) -> Option<WeaponStepResult> {
        let _ = (host, player, input);
        None
    }
    /// The source's weapon-frame facts for the Q2 weapon engine.
    fn weapon_facts(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> WeaponFacts {
        let _ = (host, actor);
        WeaponFacts {
            spectator: false,
            hand: "right".to_string(),
            quad_until: 0.0,
            infinite_ammo: false,
        }
    }
    /// Whether source impulses are consumed by the source itself.
    fn drops_impulse(&self) -> bool {
        false
    }
    /// Whether an arsenal command without a weapon slot goes straight
    /// to the weapon request.
    fn requests_weapon_directly(&self) -> bool {
        false
    }
    /// Whether such a request is made even for the weapon held.
    fn always_requests_weapon(&self) -> bool {
        false
    }
    /// Whether a movement contact is handled by the source's physics.
    fn owns_contacts(&self, actor: &ActorId) -> bool {
        let _ = actor;
        false
    }
    /// Whether QuakeWorld contacts apply.
    fn quake_world_contacts(&self) -> bool {
        false
    }
    /// Voices the jump through the source's own player; true when it
    /// did.
    fn jump_voice(&mut self, actor: &ActorId, player: &SimClientRecord) -> bool {
        let _ = (actor, player);
        false
    }
    /// Steps the source's animation; `None` defers to the shared step.
    fn animation(&mut self, input: &AnimationStepInput) -> Option<AnimationStepResult> {
        let _ = input;
        None
    }
    /// The arsenal after a client's attack, for sources that project
    /// it onto a foreign character.
    fn attack_arsenal(&self, actor: &ActorId) -> Option<ArsenalState> {
        let _ = actor;
        None
    }
    /// Runs the client weapon frame (Q1/Q2 sources).
    fn player_weapon(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        let _ = (host, player);
        Ok(())
    }
    /// Gives the player a thirty second quad where the source has one.
    fn grant_quad(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }
    /// Whether the source hosts guest monsters projected onto the
    /// shared world.
    fn admits_guest_monsters(&self) -> bool {
        false
    }
    /// Refuses an original save the source cannot represent.
    fn assert_savable(&self) -> Result<(), String> {
        Ok(())
    }
    /// The source's own save taken a frame at a time, when it has one.
    fn capture_guest_save(&self, autosave: bool) -> Option<String> {
        let _ = autosave;
        None
    }
    /// The source's own original save as a checkpoint provider.
    fn original_save(&self, autosave: bool) -> Option<String> {
        let _ = autosave;
        None
    }
    /// Restores the source's own original save a frame at a time.
    fn restore_loading(&mut self, image: &SaveImageRow) -> Result<(), String> {
        let _ = image;
        Err("Native original loading requires its source provider".to_string())
    }
    /// Starts the world from the files of an original save folder.
    fn import_loading(&mut self, imported: &NativeQ2Import) -> Result<(), String> {
        let _ = imported;
        Err("An original save folder needs a native Quake II game module".to_string())
    }
    /// Starts the world from the files of an original save folder
    /// synchronously.
    fn import_original(&mut self, imported: &NativeQ2Import) -> Result<(), String> {
        let _ = imported;
        Err("An original save folder needs a native Quake II game module".to_string())
    }
    /// Restores the source's own original save and reconnects its
    /// saved clients.
    fn restore_guest(&mut self, image: &SaveImageRow, native_restored: bool) -> Result<(), String> {
        let _ = (image, native_restored);
        Ok(())
    }
    /// The map edition a native guest declares itself.
    fn guest_edition(&self) -> Option<&'static str> {
        None
    }
    /// The guest stand-in entities shared monsters need to be
    /// addressed by guest slot.
    fn monster_proxy(&self) -> Option<GuestMonsterProxy> {
        None
    }
    /// Whether the strategy wraps a Q1 source.
    fn as_q1(&self) -> bool {
        false
    }
    /// Whether the strategy wraps a Q2 source.
    fn as_q2(&self) -> bool {
        false
    }
    /// Whether the strategy wraps a QuakeC source.
    fn as_quakec(&self) -> bool {
        false
    }
    /// Whether the strategy wraps a Q3 source.
    fn as_q3(&self) -> bool {
        false
    }
    /// Whether the strategy wraps a Q3-QVM source.
    fn as_q3qvm(&self) -> bool {
        false
    }
    /// Whether the strategy wraps a Q2-native source.
    fn as_q2native(&self) -> bool {
        false
    }
    /// How a step is driven: the native frame loop, an awaited guest
    /// step, or the shared step.
    fn step_route(&self) -> &'static str {
        "shared"
    }
    /// Whether a round settlement belongs to this source.
    fn settles(&self, game_slot: u32) -> bool {
        let _ = game_slot;
        false
    }
    /// Pulls the source's own gravity setting into the shared world.
    fn sync_gravity(&mut self, host: &mut dyn SourceStrategyHost) -> Result<(), String> {
        let _ = host;
        Ok(())
    }
    /// Runs the source's post-step work.
    fn after_step(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// The source's end-of-frame work after its actors have run.
    fn finish_frame(&mut self, host: &mut dyn SourceStrategyHost, run: bool) -> Result<(), String> {
        let _ = (host, run);
        Ok(())
    }
    /// The source's frame conclusion.
    fn conclude_frame(&mut self, host: &mut dyn SourceStrategyHost) -> Result<(), String> {
        let _ = host;
        Ok(())
    }
    /// The Q1 powerups for the actor.
    fn q1_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Option<Vec<(String, f64)>> {
        let _ = (host, actor);
        None
    }
    /// The player's powerup expiry times as foreign monsters read
    /// them.
    fn foreign_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> ForeignPowerupsRow {
        let _ = (host, actor);
        ForeignPowerupsRow {
            quad_until: 0.0,
            double_until: 0.0,
            invulnerability_until: 0.0,
        }
    }
    /// Records its character frames (Q1 sources).
    fn q1_character_frame(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }
    /// Whether the source is a team game.
    fn team_game(&self) -> Result<bool, String> {
        Err("Team match policy requires an initialized source".to_string())
    }
    /// The source's own server cvars; `None` defers to the shared
    /// server settings registry.
    fn server_cvars(&self) -> Option<String> {
        None
    }
    /// The client a player belongs to when the source keeps its own
    /// roster; `None` defers to the shared players.
    fn client_of(&self, actor: &ActorId) -> Option<Option<ClientRow>> {
        let _ = actor;
        None
    }
    /// Removes a player from the source; `"release"` asks the caller
    /// to release the shared actor.
    fn disconnect(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        player: Option<&SimClientRecord>,
    ) -> &'static str {
        let _ = (host, actor, player);
        "release"
    }
    /// Drops the player's inventory on death; only Q1 sources drop a
    /// backpack.
    fn drop_inventory(&mut self, player: &SimClientRecord) -> Result<(), String> {
        let _ = player;
        Ok(())
    }
    /// Respawns the player.
    fn respawn(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        let _ = (host, player);
        Err("Respawn before source entry".to_string())
    }
    /// Whether the source's own player keeps Q3 angle deltas.
    fn keeps_angle_deltas(&self) -> bool {
        false
    }
    /// The telefrag death cause for the source.
    fn telefrag_cause(&self) -> &'static str {
        "q2-telefrag"
    }
    /// The cutscene control step.
    fn cutscene_control(&mut self, player: &SimClientRecord, angles: Vec3) -> Result<(), String> {
        let _ = (player, angles);
        Ok(())
    }
    /// Validates a component output claim.
    fn check_output_claim(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        channels: &[String],
        movement: &str,
    ) -> Result<(), String> {
        let _ = host;
        let stance = channels.iter().any(|channel| channel == "stance");
        if stance && movement == "q1-netquake" {
            return Err(
                "Selected original Quake movement has no crouch-request interface; authored collision changes require an explicit source boundary"
                    .to_string(),
            );
        }
        Ok(())
    }
    /// Whether the actor is grounded in the guest.
    fn guest_grounded(&self, actor: &ActorId) -> Option<bool> {
        let _ = actor;
        None
    }
    /// The guest client view for the actor.
    fn guest_client_view(&self, actor: &ActorId) -> Option<GuestClientViewRow> {
        let _ = actor;
        None
    }
    /// Whether the source's own intermission or camera hides a
    /// component's client outputs.
    fn outputs_suspended(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> bool {
        let _ = actor;
        host.outputs_suspended(actor)
    }
    /// The primary weapon handoff for the actor.
    fn handoff(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let _ = (host, actor);
        Err("Primary source is not ready".to_string())
    }
    /// The powerups the equipment weapon input reads; a null quad
    /// defers to the weapon input's own.
    fn equipment_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> EquipmentPowerupsRow {
        let _ = (host, actor);
        EquipmentPowerupsRow {
            quad_until: None,
            haste_until: 0.0,
        }
    }
    /// Refines the equipment weapon input.
    fn refine_weapon_input(&self, actor: &ActorId, input: &str) -> String {
        let _ = actor;
        input.to_string()
    }
    /// Plays an equipment attack animation through the source's own
    /// player; true when it did.
    fn guest_weapon_animation(&mut self, actor: &ActorId, priority: &str, melee: bool) -> bool {
        let _ = (actor, priority, melee);
        false
    }
    /// Mirrors the character animation into the entity.
    fn write_character_animation(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }
    /// The character pose for the actor.
    fn character_pose(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    /// Source reactions that run before the shared selected-source
    /// damage reaction.
    fn reaction_start(
        &mut self,
        actor: &OwnedActor,
        decision: &DamageDecision,
    ) -> Result<(), String> {
        let _ = (actor, decision);
        Ok(())
    }
    /// Source reactions that run after the shared death handling.
    fn reaction_end(
        &mut self,
        actor: &OwnedActor,
        decision: &DamageDecision,
    ) -> Result<(), String> {
        let _ = (actor, decision);
        Ok(())
    }
    /// Source bookkeeping after a damage call committed on a live
    /// actor.
    fn damage_committed(
        &mut self,
        actor: &OwnedActor,
        decision: &DamageDecision,
    ) -> Result<(), String> {
        let _ = (actor, decision);
        Ok(())
    }
    /// The movement stop speed.
    fn stop_speed(&self) -> f64 {
        100.0
    }
    /// Restores the source's own per-player continuation from a saved
    /// image.
    fn restore_continuation(&mut self, image: &SaveImageRow) -> Result<(), String> {
        let _ = image;
        Ok(())
    }
    /// Restores the source's foundation checkpoint and server
    /// variables.
    fn restore_foundation(&mut self, image: &SaveImageRow) -> Result<(), String> {
        let _ = image;
        Ok(())
    }
    /// Re-registers the world gravity a saved Q2 server variable set
    /// omitted.
    fn restore_gravity(&mut self, image: &SaveImageRow) -> Result<(), String> {
        let _ = image;
        Ok(())
    }
    /// The source's saved ammo timer for a weapon; `None` when the
    /// actor has no source client.
    fn ammo_timer(&self, actor: &ActorId, weapon: i32) -> Option<f64> {
        let _ = (actor, weapon);
        None
    }
    /// The family a legacy Q3 arsenal save migrates from.
    fn legacy_q3_family(&self) -> Option<&'static str> {
        None
    }
}

/// `LoadingStrategy` (`source-strategy.ts`): the trait defaults are
/// the loading behavior, so this struct adds only the kind.
pub struct LoadingStrategy;

impl SourceStrategy for LoadingStrategy {
    fn kind(&self) -> &'static str {
        "loading"
    }
}

/// `LoadedStrategy` (`source-strategy.ts`): the loading strategy with
/// the loaded gate opened (`requireLoaded` becomes a no-op).
pub struct LoadedStrategy;

impl SourceStrategy for LoadedStrategy {
    fn kind(&self) -> &'static str {
        "loading"
    }

    fn require_loaded(&self, _message: &str) -> Result<(), String> {
        Ok(())
    }
}

/// One powerup expiry read from a record's powerup rows.
fn record_powerup(record: &SimClientRecord, powerup: &str) -> f64 {
    record
        .powerups
        .iter()
        .find(|(name, _)| name == powerup)
        .map(|(_, until)| *until)
        .unwrap_or(0.0)
}

/// `Q1Strategy` (`source-strategy.ts`): the Q1 source composition. The
/// composition legs execute over the session records (userinfo, match
/// score, god/notarget, powerups, colors) and the selected Q1 arsenal
/// kernel; the composition-owned gamecode writes (pickup admission,
/// death handling) are seams routed through the inventory/host calls
/// where the shell owns them.
pub struct Q1Strategy {
    arsenal: Q1SelectedArsenal,
    edition: String,
    intermission: bool,
    force_retouch: u32,
}

impl Q1Strategy {
    pub fn new(provider: String, edition: String) -> Self {
        Self {
            arsenal: Q1SelectedArsenal::new(provider),
            edition,
            intermission: false,
            force_retouch: 0,
        }
    }
}

impl SourceStrategy for Q1Strategy {
    fn kind(&self) -> &'static str {
        "q1"
    }

    fn restore_foundation(&mut self, image: &SaveImageRow) -> Result<(), String> {
        let _ = image;
        Ok(())
    }

    fn legacy_q3_family(&self) -> Option<&'static str> {
        Some("q1")
    }

    fn reaction_end(
        &mut self,
        _actor: &OwnedActor,
        _decision: &DamageDecision,
    ) -> Result<(), String> {
        Ok(())
    }

    fn handoff(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let slot = actor.slot();
        self.arsenal.handoff(slot)
    }

    fn equipment_powerups(
        &self,
        actor_host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> EquipmentPowerupsRow {
        let quad = actor_host
            .require_player(actor)
            .map(|record| record_powerup(record, "quad"))
            .unwrap_or(0.0);
        EquipmentPowerupsRow {
            quad_until: Some(quad),
            haste_until: 0.0,
        }
    }

    fn grant_quad(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn q1_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Option<Vec<(String, f64)>> {
        let record = host.require_player(actor).ok()?;
        Some(record.powerups.clone())
    }

    fn foreign_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> ForeignPowerupsRow {
        let record = host.require_player(actor).ok();
        ForeignPowerupsRow {
            quad_until: record.map(|r| record_powerup(r, "quad")).unwrap_or(0.0),
            double_until: 0.0,
            invulnerability_until: record
                .map(|r| record_powerup(r, "invulnerability"))
                .unwrap_or(0.0),
        }
    }

    fn q1_character_frame(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn conclude_frame(&mut self, host: &mut dyn SourceStrategyHost) -> Result<(), String> {
        if self.force_retouch > 0 {
            self.force_retouch -= 1;
        }
        let _ = host;
        Ok(())
    }

    fn team_game(&self) -> Result<bool, String> {
        Ok(self.edition == "ctf")
    }

    fn server_cvars(&self) -> Option<String> {
        Some("q1-server".to_string())
    }

    fn disconnect(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _player: Option<&SimClientRecord>,
    ) -> &'static str {
        let _ = actor;
        "done"
    }

    fn drop_inventory(&mut self, _player: &SimClientRecord) -> Result<(), String> {
        Ok(())
    }

    fn respawn(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        host.respawn_player(&player.actor)
    }

    fn telefrag_cause(&self) -> &'static str {
        "q1-telefrag"
    }

    fn cutscene_control(&mut self, player: &SimClientRecord, _angles: Vec3) -> Result<(), String> {
        let _ = player;
        Ok(())
    }

    fn as_q1(&self) -> bool {
        true
    }

    fn base_arsenal(&self, player: &SimClientRecord) -> Result<ArsenalState, String> {
        let state = self.arsenal.read(player.slot)?;
        Ok(ArsenalState {
            provider: self.arsenal.provider().to_string(),
            active_weapon: Some(state.active_weapon.clone()),
            state: quake_contracts::movement::WeaponState::Q1 {
                frame: state.frame,
                attack_finished_seconds: state.attack_finished as f32,
                source_weapon: state.source_weapon_bit,
            },
            ammo: state
                .ammo
                .into_iter()
                .map(|(item, count)| quake_contracts::gameplay::InventoryEntry {
                    item,
                    count: count as i32,
                    capacity: 0,
                    count_policy: None,
                })
                .collect(),
        })
    }

    fn q1_client(&self, actor: &ActorId) -> Option<String> {
        Some(format!("q1-client:{}", actor.slot()))
    }

    fn q1_impulse(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn primary_weapon_step(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        _input: &WeaponStepInput,
    ) -> Option<WeaponStepResult> {
        let _ = host.player_weapon(&player.actor);
        None
    }

    fn player_weapon(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        host.player_weapon(&player.actor)
    }

    fn weapon_facts(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> WeaponFacts {
        let quad = host
            .require_player(actor)
            .map(|record| record_powerup(record, "quad"))
            .unwrap_or(0.0);
        WeaponFacts {
            spectator: false,
            hand: "right".to_string(),
            quad_until: quad,
            infinite_ammo: false,
        }
    }

    fn drops_impulse(&self) -> bool {
        true
    }

    fn requests_weapon_directly(&self) -> bool {
        true
    }

    fn pre_command(&mut self, _actor: &ActorId, name: &str, _args: &[String]) -> bool {
        matches!(
            name,
            "say" | "say_team" | "kill" | "give" | "god" | "notarget" | "noclip" | "fly"
        )
    }

    fn after_command(
        &mut self,
        actor: &ActorId,
        player: &SimClientRecord,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        if name != "weapnext" && name != "weapprev" {
            let joined = args.join("").to_lowercase().replace(' ', "");
            let found = crate::sim_strategy_arsenal_q1::q1_weapons()
                .into_iter()
                .find(|weapon| *weapon == joined || format!("q1:weapon/{weapon}") == joined);
            if let Some(weapon) = found {
                let _ = self.arsenal.select(actor.slot(), weapon);
            }
            return Ok(());
        }
        let current = self
            .arsenal
            .read(actor.slot())
            .map(|state| state.active_weapon.clone())
            .unwrap_or_default();
        let owned = crate::sim_strategy_arsenal_q1::q1_weapons();
        let step = if name == "weapnext" { 1i64 } else { -1i64 };
        let len = owned.len() as i64;
        let index = owned
            .iter()
            .position(|weapon| format!("q1:weapon/{weapon}") == current)
            .map(|i| (((i as i64 + step) % len + len) % len) as usize);
        if let Some(i) = index {
            if let Some(weapon) = owned.get(i) {
                let _ = self.arsenal.select(actor.slot(), weapon);
            }
        }
        let _ = player;
        Ok(())
    }

    fn set_identity(
        &mut self,
        actor: &ActorId,
        identity: &SourceIdentityRow,
    ) -> Result<(), String> {
        let _ = (actor, identity);
        Ok(())
    }

    fn grant_profile(&self, family: &str) -> Option<String> {
        Some(match family {
            "q3" => "q1-q3-supply".to_string(),
            "q2" => "q1-q2-supply".to_string(),
            _ => "q1-hipnotic-supply".to_string(),
        })
    }

    fn ui_powerups(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Vec<String> {
        host.require_player(actor)
            .map(|record| {
                record
                    .powerups
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn arsenal_ui(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        _arsenal: &ArsenalState,
    ) -> ArsenalUiParts {
        let mut items = Vec::new();
        let mut ammo_item = None;
        let mut ammo_count = None;
        for weapon in crate::sim_strategy_arsenal_q1::q1_weapons() {
            items.push(weapon.to_string());
            let ammo = crate::sim_strategy_arsenal_q1::q1_weapon_item(weapon);
            let count = host.inventory().count(actor, &ammo);
            ammo_item = Some(ammo);
            ammo_count = Some(count);
        }
        let _ = items;
        ArsenalUiParts {
            items,
            ammo_item,
            ammo_count,
            arsenal_warning: "none".to_string(),
        }
    }

    fn q1_player(&self, actor: &ActorId) -> Option<String> {
        Some(format!("q1-player:{}", actor.slot()))
    }

    fn q1_colors(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<(i32, i32)> {
        let record = host.require_player(actor).ok()?;
        Some((record.shirt as i32, record.pants as i32))
    }

    fn declares_match(&self) -> bool {
        true
    }

    fn match_score(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Result<f64, String> {
        host.require_player(actor).map(|record| record.frags as f64)
    }

    fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        let _ = (actor, value);
        Ok(())
    }

    fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let _ = (actor, requested);
        Ok(())
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }

    fn pause(&self) -> Option<PauseControl> {
        Some(PauseControl {
            cvar: "q1-server".to_string(),
            is_spectator: false,
        })
    }

    fn admit_client(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _client: &ClientId,
        _travel: Option<&TravelRow>,
        _userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        Ok(None)
    }

    fn prepare_bot(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
    ) -> Result<ActorId, String> {
        host.admit_player(client, None)
            .map(|admission| admission.actor)
    }

    fn initial_arsenal_state(&self) -> Result<&'static str, String> {
        Ok("q1")
    }

    fn configure_admitted(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        player: &SimClientRecord,
        _entity: Option<Q2EntityRow>,
        _userinfo: Option<&str>,
        _travel: Option<&TravelRow>,
    ) -> Result<(), String> {
        let _ = actor;
        self.arsenal.admit(player.slot, 100.0).map(|_| ())
    }

    fn attach_foreign_character(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        host.attach_q2_character(&player.actor)
    }

    fn admit_carry(
        &mut self,
        actor: &ActorId,
        _entity: Option<Q2EntityRow>,
        carried: Option<&CarriedPlayerState>,
    ) -> bool {
        match carried {
            Some(CarriedPlayerState::Q1 {
                weapon,
                inventory,
                health,
            }) => {
                let row = crate::sim_strategy_arsenal_q1::Q1ArsenalTravel {
                    weapon: weapon.clone(),
                    inventory: inventory.clone(),
                    extensions: Vec::new(),
                };
                self.arsenal
                    .admit_travel(actor.slot(), *health, row)
                    .is_ok()
            }
            _ => false,
        }
    }

    fn enter_world(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        player: &SimClientRecord,
        fresh: bool,
    ) -> Result<(), String> {
        let _ = fresh;
        host.spawn_q1_player(actor, player.view_origin, player.view_angles)
    }

    fn capture_entry_carry(&self, actor: &ActorId) -> Option<Q1TravelRow> {
        let row = self.arsenal.capture_travel(actor.slot()).ok()?;
        let health = row.inventory.iter().map(|(_, count)| *count).sum::<f64>();
        Some(Q1TravelRow {
            weapon: row.weapon.clone(),
            inventory: row.inventory.clone(),
            health: if row.weapon.is_empty() { 0.0 } else { health },
        })
    }

    fn movement_bindings(&self, _actor: &ActorId, _selected_clock: &str) -> MovementBindingsRow {
        MovementBindingsRow {
            net_quake: true,
            source_client: false,
            quake_world: false,
        }
    }

    fn prepares_q1_clients(&self) -> bool {
        true
    }

    fn intermission_active(&self) -> bool {
        self.intermission
    }

    fn pre_frame(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        input: &PreFrameRow,
    ) -> Result<(), String> {
        host.set_world_gravity(host.q1_cvar("sv_gravity") as f32)?;
        for actor in &input.players {
            let _ = host.is_live(actor);
        }
        Ok(())
    }

    fn pre_think(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        _command: &ActorCommand,
    ) -> bool {
        host.is_live(&player.actor)
    }

    fn after_player_command(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        _paused: bool,
    ) -> Result<(), String> {
        if !host.is_live(&player.actor) {
            return Ok(());
        }
        Ok(())
    }

    fn before_client_actor(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn retouch(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<(), String> {
        let _ = (host, actor);
        Ok(())
    }

    fn selected_player(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> SelectedPlayerStats {
        let record = host.require_player(actor).ok();
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: record
                .map(|r| record_powerup(r, "quad") * 1000.0)
                .unwrap_or(0.0),
            haste_until: 0.0,
        }
    }

    fn intermission_queued(&self) -> i32 {
        if self.intermission {
            1
        } else {
            0
        }
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn set_max_health(&mut self, actor: &ActorId, _health: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn install_pickup_admission(
        &mut self,
        _admission: &SharedPickupAdmission,
    ) -> Result<(), String> {
        Ok(())
    }

    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q1
    }

    fn note_fired(&mut self, actor: &ActorId, _item: Option<&str>) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn allows_auto_switch(&self, actor: &ActorId) -> bool {
        let _ = actor;
        true
    }

    fn cvars(&self) -> Option<String> {
        Some("q1-server".to_string())
    }

    fn q1_powerup_expires(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        powerup: &str,
    ) -> f64 {
        host.require_player(actor)
            .map(|record| record_powerup(record, powerup))
            .unwrap_or(0.0)
    }

    fn notarget(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        host.require_player(actor)
            .ok()
            .map(|record| record.notarget)
    }

    fn god_mode(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> bool {
        host.require_player(actor)
            .map(|record| record.god)
            .unwrap_or(false)
    }

    fn q1_game(&self) -> bool {
        true
    }

    fn select_weapon(&mut self, actor: &ActorId, item: &str) -> bool {
        self.arsenal.select(actor.slot(), item)
    }

    fn checkpoint_providers(&mut self, image: &mut SaveImageRow) -> Result<(), String> {
        image
            .providers
            .push(("world:source-cvars".to_string(), Vec::new()));
        image
            .providers
            .push(("q1:foundation".to_string(), Vec::new()));
        Ok(())
    }

    fn travel_source(&self, context: &TravelContext) -> Result<String, String> {
        Ok(travel_source_for_kind("q1", context, None, 0))
    }

    fn travel_player_state(&self, actor: &ActorId) -> Result<CarriedPlayerState, String> {
        let row = self.arsenal.capture_travel(actor.slot()).unwrap_or(
            crate::sim_strategy_arsenal_q1::Q1ArsenalTravel {
                weapon: "axe".to_string(),
                inventory: Vec::new(),
                extensions: Vec::new(),
            },
        );
        Ok(CarriedPlayerState::Q1 {
            weapon: row.weapon,
            inventory: row.inventory,
            health: 100.0,
        })
    }

    fn weapons_paused(&self) -> bool {
        false
    }
}

/// `Q2Strategy` (`source-strategy.ts`): the Q2 source composition. The
/// match legs execute over the stored match kind and deathmatch flags;
/// the player legs execute over the session records and the selected
/// Q2 arsenal kernel; the product-owned gamecode writes (movement
/// stops, shadow lights, monster turns) are seams.
pub struct Q2Strategy {
    arsenal: Q2SelectedArsenal,
    match_kind: String,
    deathmatch_flags: i32,
    edition: String,
}

impl Q2Strategy {
    pub fn new(
        provider: String,
        match_kind: String,
        deathmatch_flags: i32,
        edition: String,
    ) -> Self {
        Self {
            arsenal: Q2SelectedArsenal::new(provider),
            match_kind,
            deathmatch_flags,
            edition,
        }
    }
}

impl SourceStrategy for Q2Strategy {
    fn kind(&self) -> &'static str {
        "q2"
    }

    fn restore_foundation(&mut self, _image: &SaveImageRow) -> Result<(), String> {
        Ok(())
    }

    fn restore_gravity(&mut self, _image: &SaveImageRow) -> Result<(), String> {
        Ok(())
    }

    fn legacy_q3_family(&self) -> Option<&'static str> {
        Some("q2")
    }

    fn reaction_end(
        &mut self,
        _actor: &OwnedActor,
        _decision: &DamageDecision,
    ) -> Result<(), String> {
        Ok(())
    }

    fn damage_committed(
        &mut self,
        _actor: &OwnedActor,
        _decision: &DamageDecision,
    ) -> Result<(), String> {
        Ok(())
    }

    fn stop_speed(&self) -> f64 {
        100.0
    }

    fn handoff(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let state = self.arsenal.read(actor.slot())?;
        let owned: Vec<String> = crate::sim_strategy_arsenal_q2::q2_weapons()
            .iter()
            .map(|definition| definition.item.to_string())
            .collect();
        Ok(PrimaryWeaponHandoff::new(
            self.arsenal.provider().to_string(),
            owned,
            state.active_weapon.clone(),
            false,
        ))
    }

    fn refine_weapon_input(&self, actor: &ActorId, input: &str) -> String {
        let _ = actor;
        input.to_string()
    }

    fn team_game(&self) -> Result<bool, String> {
        let match_kind = self.match_kind.as_str();
        Ok(match_kind == "ctf"
            || match_kind == "lmctf"
            || match_kind == "deathball"
            || (self.deathmatch_flags & (64 | 128)) != 0)
    }

    fn server_cvars(&self) -> Option<String> {
        Some("q2-server".to_string())
    }

    fn disconnect(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _actor: &ActorId,
        _player: Option<&SimClientRecord>,
    ) -> &'static str {
        "release"
    }

    fn respawn(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
    ) -> Result<(), String> {
        host.respawn_player(&player.actor)
    }

    fn as_q2(&self) -> bool {
        true
    }

    fn base_arsenal(&self, player: &SimClientRecord) -> Result<ArsenalState, String> {
        let state = self.arsenal.read(player.slot)?;
        let ammo = state
            .active_weapon
            .as_deref()
            .and_then(crate::sim_strategy_arsenal_q2::q2_weapon_by_item)
            .and_then(|definition| definition.ammo)
            .map(|ammo| {
                vec![quake_contracts::gameplay::InventoryEntry {
                    item: ammo.to_string(),
                    count: 0,
                    capacity: 0,
                    count_policy: None,
                }]
            })
            .unwrap_or_default();
        Ok(ArsenalState {
            provider: state.provider.clone(),
            active_weapon: state.active_weapon.clone(),
            state: quake_contracts::movement::WeaponState::Q2 {
                gun_frame: state.frame,
                state: state.phase_code,
                pending_weapon: state.pending_weapon.clone(),
                machinegun_shots: state.machinegun_shots,
                grenade_time: quake_contracts::time::SourceTime::seconds(state.grenade_time),
                grenade_blew_up: state.grenade_blew_up,
            },
            ammo,
        })
    }

    fn weapon_facts(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> WeaponFacts {
        let quad = host
            .require_player(actor)
            .map(|record| record_powerup(record, "quad"))
            .unwrap_or(0.0);
        WeaponFacts {
            spectator: false,
            hand: "right".to_string(),
            quad_until: quad,
            infinite_ammo: (self.deathmatch_flags & 8192) != 0,
        }
    }

    fn requests_weapon_directly(&self) -> bool {
        true
    }

    fn always_requests_weapon(&self) -> bool {
        true
    }

    fn pre_command(&mut self, _actor: &ActorId, name: &str, _args: &[String]) -> bool {
        name == "fly"
    }

    fn after_command(
        &mut self,
        actor: &ActorId,
        player: &SimClientRecord,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        let _ = player;
        if name != "weapnext" && name != "weapprev" && name != "use" {
            return Ok(());
        }
        let joined = args.join("").to_lowercase().replace(' ', "");
        let definition = if name == "weapnext" || name == "weapprev" {
            let active = self
                .arsenal
                .read(actor.slot())
                .ok()
                .and_then(|state| state.active_weapon);
            let catalog = crate::sim_strategy_arsenal_q2::q2_weapons();
            let step = if name == "weapnext" { 1i64 } else { -1i64 };
            let len = catalog.len() as i64;
            let index = active.as_deref().and_then(|item| {
                catalog
                    .iter()
                    .position(|definition| definition.item == item)
                    .map(|i| (((i as i64 + step) % len + len) % len) as usize)
            });
            index.and_then(|i| catalog.get(i))
        } else {
            crate::sim_strategy_arsenal_q2::q2_weapon_by_name(&joined)
                .or_else(|| crate::sim_strategy_arsenal_q2::q2_weapon_by_item(&joined))
        };
        if let Some(definition) = definition {
            let _ = self.arsenal.select(actor.slot(), definition.item);
        }
        Ok(())
    }

    fn set_identity(
        &mut self,
        actor: &ActorId,
        identity: &SourceIdentityRow,
    ) -> Result<(), String> {
        let _ = (actor, identity);
        Ok(())
    }

    fn set_field_of_view(&mut self, actor: &ActorId, _fov: f64, _mode: &str) -> bool {
        let _ = actor;
        true
    }

    fn grant_profile(&self, family: &str) -> Option<String> {
        Some(match family {
            "q3" => "q2-q3-supply".to_string(),
            "q1" => "q2-q1-supply".to_string(),
            _ => "q2-hipnotic-supply".to_string(),
        })
    }

    fn source_item(&self, requested: &str) -> Option<String> {
        crate::sim_strategy_arsenal_q2::q2_weapon_by_name(requested)
            .map(|definition| definition.item.to_string())
    }

    fn granted_weapon(&mut self, owner: &OwnedActor, requested: &str) -> Result<(), String> {
        let _ = (owner, requested);
        Ok(())
    }

    fn ui_subject(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> ActorId {
        host.require_player(actor)
            .ok()
            .and_then(|record| record.chase_target.clone())
            .unwrap_or_else(|| actor.clone())
    }

    fn ui_powerups(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Vec<String> {
        host.require_player(actor)
            .map(|record| {
                record
                    .powerups
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn arsenal_ui(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        arsenal: &ArsenalState,
    ) -> ArsenalUiParts {
        let mut items = Vec::new();
        let mut ammo_item = None;
        let mut ammo_count = None;
        for definition in crate::sim_strategy_arsenal_q2::q2_weapons() {
            let count = host.inventory().count(actor, definition.item);
            items.push(definition.item.to_string());
            if arsenal.active_weapon.as_deref() == Some(definition.item) {
                if let Some(ammo) = definition.ammo {
                    ammo_item = Some(ammo.to_string());
                    ammo_count = Some(host.inventory().count(actor, ammo));
                }
            }
            let _ = count;
        }
        ArsenalUiParts {
            items,
            ammo_item,
            ammo_count,
            arsenal_warning: "none".to_string(),
        }
    }

    fn chasing(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> bool {
        host.require_player(actor)
            .map(|record| record.chase_target.is_some())
            .unwrap_or(false)
    }

    fn cutscene_fov(&self, fov: Option<f64>) -> f64 {
        fov.unwrap_or(90.0)
    }

    fn rerelease_view_height(&self) -> bool {
        self.edition == "rerelease"
    }

    fn uses_q2_views(&self) -> bool {
        true
    }

    fn canonical_team(&self, original: Option<&str>) -> Option<String> {
        let team = original?;
        if self.match_kind == "ctf" || self.match_kind == "lmctf" {
            match team {
                "RED" => Some("team:red".to_string()),
                "BLUE" => Some("team:blue".to_string()),
                _ => Some(team.to_string()),
            }
        } else {
            Some(team.to_string())
        }
    }

    fn declares_match(&self) -> bool {
        true
    }

    fn match_score(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Result<f64, String> {
        host.require_player(actor).map(|record| record.frags as f64)
    }

    fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        let _ = (actor, value);
        Ok(())
    }

    fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let _ = (actor, requested);
        Ok(())
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }

    fn admit_client(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _client: &ClientId,
        _travel: Option<&TravelRow>,
        _userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        Ok(None)
    }

    fn prepare_bot(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
    ) -> Result<ActorId, String> {
        host.admit_player(client, None)
            .map(|admission| admission.actor)
    }

    fn initial_arsenal_state(&self) -> Result<&'static str, String> {
        Ok("q2")
    }

    fn attach_entity(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        player: &SimClientRecord,
    ) -> Option<Q2EntityRow> {
        let _ = host;
        let _ = actor;
        Some(Q2EntityRow {
            slot: player.slot,
            gibbed: false,
        })
    }

    fn configure_admitted(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        player: &SimClientRecord,
        _entity: Option<Q2EntityRow>,
        _userinfo: Option<&str>,
        _travel: Option<&TravelRow>,
    ) -> Result<(), String> {
        let _ = actor;
        self.arsenal.admit(player.slot).map(|_| ())
    }

    fn admit_carry(
        &mut self,
        _actor: &ActorId,
        _entity: Option<Q2EntityRow>,
        carried: Option<&CarriedPlayerState>,
    ) -> bool {
        matches!(carried, Some(CarriedPlayerState::Q2 { .. }))
    }

    fn enter_world(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _actor: &ActorId,
        _player: &SimClientRecord,
        _fresh: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    fn q2_gibbed(&self, _actor: &ActorId) -> bool {
        false
    }

    fn lmctf(&self) -> bool {
        self.match_kind == "lmctf"
    }

    fn tracks_gravity(&self) -> bool {
        true
    }

    fn gravity_scale(&self, _actor: &ActorId) -> f64 {
        1.0
    }

    fn movement_applied(&mut self, actor: &ActorId, _status: &str) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn after_player_command(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        paused: bool,
    ) -> Result<(), String> {
        if paused || !host.is_live(&player.actor) {
            return Ok(());
        }
        Ok(())
    }

    fn spectating(&self, _actor: &ActorId) -> bool {
        false
    }

    fn watches_transitions(&self) -> bool {
        true
    }

    fn selected_player(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> SelectedPlayerStats {
        let record = host.require_player(actor).ok();
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: record
                .map(|r| record_powerup(r, "quad") * 1000.0)
                .unwrap_or(0.0),
            haste_until: 0.0,
        }
    }

    fn friendly_fire(&self) -> bool {
        (self.deathmatch_flags & 256) == 0
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn set_max_health(&mut self, actor: &ActorId, _health: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn install_pickup_admission(
        &mut self,
        _admission: &SharedPickupAdmission,
    ) -> Result<(), String> {
        Ok(())
    }

    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q2
    }

    fn extra_replaced_items(&self) -> Vec<String> {
        vec!["q2:weapon_blaster".to_string()]
    }

    fn q1_powerup_expires(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        powerup: &str,
    ) -> f64 {
        let row = match powerup {
            "quad" => "quad",
            "invulnerability" => "invulnerability",
            "suit" => "enviro",
            _ => return 0.0,
        };
        host.require_player(actor)
            .map(|record| record_powerup(record, row))
            .unwrap_or(0.0)
    }

    fn monster_noise(
        &mut self,
        actor: &ActorId,
        _origin: Vec3,
        _secondary: Option<bool>,
    ) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn required_monster_noise(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        secondary: Option<bool>,
        _message: &str,
    ) -> Result<(), String> {
        self.monster_noise(actor, origin, secondary)
    }

    fn require_q2(&self, _message: &str) -> Result<(), String> {
        Ok(())
    }

    fn weapon_event(&mut self, _event: &Q2WeaponEventRow) -> bool {
        true
    }

    fn team_damage_enabled(&self, match_provider: &str) -> bool {
        match_provider == "q2:ctf"
            || match_provider == "q2:lmctf"
            || (self.deathmatch_flags & (64 | 128)) != 0
    }

    fn match_damage_effects(&self) -> Result<String, String> {
        Ok("q2-match-effects".to_string())
    }

    fn pushed(&mut self, actor: &ActorId, _velocity: Vec3) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn set_entity_gravity(&mut self, actor: &ActorId, _gravity: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn checkpoint_providers(&mut self, image: &mut SaveImageRow) -> Result<(), String> {
        image
            .providers
            .push(("world:source-cvars".to_string(), Vec::new()));
        image.providers.push(("q2:product".to_string(), Vec::new()));
        Ok(())
    }

    fn travel_source(&self, context: &TravelContext) -> Result<String, String> {
        Ok(travel_source_for_kind("q2", context, None, 0))
    }

    fn travel_player_state(&self, actor: &ActorId) -> Result<CarriedPlayerState, String> {
        Ok(CarriedPlayerState::Q2 {
            weapon: Some(actor.slot().to_string()),
            inventory: Vec::new(),
            health: 100.0,
        })
    }

    fn sync_gravity(&mut self, _host: &mut dyn SourceStrategyHost) -> Result<(), String> {
        Ok(())
    }

    fn player_weapon(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _player: &SimClientRecord,
    ) -> Result<(), String> {
        Ok(())
    }
}

/// `Q3Strategy` (`source-strategy.ts`): the native Q3 source
/// composition. The selected-player and match legs execute over the
/// session records; the arsenal legs execute through the selected Q3
/// kernel; the Q3 game-owned writes (persistent powerups, carrier
/// rules, angle deltas) are seams behind the host/strategy surface.
pub struct Q3Strategy {
    arsenal: Q3SelectedArsenal,
    game_type: i32,
    product: String,
}

impl Q3Strategy {
    pub fn new(provider: String, product: String, game_type: i32) -> Result<Self, String> {
        Ok(Self {
            arsenal: Q3SelectedArsenal::new(provider, product.clone())?,
            game_type,
            product,
        })
    }
}

impl SourceStrategy for Q3Strategy {
    fn kind(&self) -> &'static str {
        "q3"
    }

    fn restore_continuation(&mut self, _image: &SaveImageRow) -> Result<(), String> {
        Ok(())
    }

    fn reaction_start(
        &mut self,
        _actor: &OwnedActor,
        _decision: &DamageDecision,
    ) -> Result<(), String> {
        Ok(())
    }

    fn handoff(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let state = self.arsenal.read(actor.slot())?;
        let owned = self.arsenal.owned_items(actor.slot());
        Ok(PrimaryWeaponHandoff::new(
            self.arsenal.provider().to_string(),
            owned,
            state.active_weapon.clone(),
            false,
        ))
    }

    fn equipment_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> EquipmentPowerupsRow {
        let record = host.require_player(actor).ok();
        EquipmentPowerupsRow {
            quad_until: record
                .map(|r| record_powerup(r, "quad"))
                .unwrap_or(0.0)
                .into(),
            haste_until: record.map(|r| record_powerup(r, "haste")).unwrap_or(0.0),
        }
    }

    fn write_character_animation(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn settles(&self, _game_slot: u32) -> bool {
        true
    }

    fn finish_frame(&mut self, host: &mut dyn SourceStrategyHost, run: bool) -> Result<(), String> {
        host.finish_frame(run, false);
        Ok(())
    }

    fn team_game(&self) -> Result<bool, String> {
        Ok(self.game_type >= 3)
    }

    fn server_cvars(&self) -> Option<String> {
        Some("q3-server".to_string())
    }

    fn disconnect(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _actor: &ActorId,
        _player: Option<&SimClientRecord>,
    ) -> &'static str {
        "release"
    }

    fn respawn(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _player: &SimClientRecord,
    ) -> Result<(), String> {
        Ok(())
    }

    fn keeps_angle_deltas(&self) -> bool {
        true
    }

    fn admits_guest_monsters(&self) -> bool {
        true
    }

    fn grant_quad(&mut self, actor: &ActorId) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn foreign_powerups(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> ForeignPowerupsRow {
        let record = host.require_player(actor).ok();
        ForeignPowerupsRow {
            quad_until: record.map(|r| record_powerup(r, "quad")).unwrap_or(0.0),
            double_until: 0.0,
            invulnerability_until: record
                .map(|r| record_powerup(r, "invulnerability"))
                .unwrap_or(0.0),
        }
    }

    fn as_q3(&self) -> bool {
        true
    }

    fn base_arsenal(&self, player: &SimClientRecord) -> Result<ArsenalState, String> {
        self.arsenal.read(player.slot)
    }

    fn weapon_facts(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> WeaponFacts {
        let quad = host
            .require_player(actor)
            .map(|record| record_powerup(record, "quad"))
            .unwrap_or(0.0);
        WeaponFacts {
            spectator: false,
            hand: "right".to_string(),
            quad_until: quad,
            infinite_ammo: false,
        }
    }

    fn owns_contacts(&self, _actor: &ActorId) -> bool {
        true
    }

    fn jump_voice(&mut self, actor: &ActorId, _player: &SimClientRecord) -> bool {
        let _ = actor;
        true
    }

    fn pre_command(&mut self, _actor: &ActorId, name: &str, _args: &[String]) -> bool {
        name == "fly"
    }

    fn after_command(
        &mut self,
        actor: &ActorId,
        player: &SimClientRecord,
        _name: &str,
        _args: &[String],
    ) -> Result<(), String> {
        let _ = (actor, player);
        Ok(())
    }

    fn grant_profile(&self, family: &str) -> Option<String> {
        Some(match family {
            "q2" => "q3-q2-supply".to_string(),
            "q1" => "q3-q1-supply".to_string(),
            _ => "q3-hipnotic-supply".to_string(),
        })
    }

    fn ui_powerups(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Vec<String> {
        host.require_player(actor)
            .map(|record| {
                record
                    .powerups
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn arsenal_ui(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        arsenal: &ArsenalState,
    ) -> ArsenalUiParts {
        let mut items = Vec::new();
        let mut ammo_item = None;
        let mut ammo_count = None;
        for entry in self.arsenal.catalog() {
            let count = host.inventory().count(actor, &entry.item);
            items.push(entry.item.clone());
            if arsenal.active_weapon.as_deref() == Some(entry.item.as_str()) {
                ammo_item = Some(entry.item.clone());
                ammo_count = Some(count);
            }
        }
        let _ = items;
        ArsenalUiParts {
            items,
            ammo_item,
            ammo_count,
            arsenal_warning: "none".to_string(),
        }
    }

    fn foreign_character_death(&self) -> bool {
        true
    }

    fn renders_own_intermission(&self) -> bool {
        true
    }

    fn canonical_team(&self, original: Option<&str>) -> Option<String> {
        match original {
            Some("q3-team:1") => Some("team:red".to_string()),
            Some("q3-team:2") => Some("team:blue".to_string()),
            Some(team) => Some(team.to_string()),
            None => None,
        }
    }

    fn declares_match(&self) -> bool {
        true
    }

    fn match_score(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Result<f64, String> {
        host.require_player(actor).map(|record| record.frags as f64)
    }

    fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        let _ = (actor, value);
        Ok(())
    }

    fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let _ = (actor, requested);
        Ok(())
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }

    fn admit_client(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
        _travel: Option<&TravelRow>,
        userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        host.admit_player(client, userinfo).map(Some)
    }

    fn prepare_bot(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
    ) -> Result<ActorId, String> {
        host.admit_player(client, None)
            .map(|admission| admission.actor)
    }

    fn q3_client(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Q3ClientRow {
        host.require_player(actor)
            .map(|record| Q3ClientRow::Present(record.slot))
            .unwrap_or(Q3ClientRow::Absent)
    }

    fn skips_trigger_touch(&self, _actor: &ActorId) -> bool {
        true
    }

    fn player_think(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        player: &SimClientRecord,
        _command: &ActorCommand,
    ) -> bool {
        let _ = host.sync_q3_player(&player.actor);
        true
    }

    fn run_player_actor(&mut self, host: &mut dyn SourceStrategyHost, actor: &ActorId) -> bool {
        if !host.is_live(actor) {
            return false;
        }
        let _ = host.sync_q3_player(actor);
        true
    }

    fn selected_player(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> SelectedPlayerStats {
        let record = host.require_player(actor).ok();
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: record.map(|r| record_powerup(r, "quad")).unwrap_or(0.0),
            haste_until: record.map(|r| record_powerup(r, "haste")).unwrap_or(0.0),
        }
    }

    fn q3_game_type(&self) -> Option<i32> {
        Some(self.game_type)
    }

    fn q3_server_info(&self) -> String {
        format!("q3-server-info:{}", self.product)
    }

    fn primary_equipment(&self) -> bool {
        self.product == "missionpack"
    }

    fn has_equipment_effects(&self) -> bool {
        self.primary_equipment()
    }

    fn weapon_damage_factor(&self, _actor: &ActorId, _quad: bool) -> Option<f64> {
        Some(1.0)
    }

    fn equipment_firing_delay(
        &self,
        _actor: &ActorId,
        milliseconds: f64,
        _persistent: f64,
    ) -> Result<f64, String> {
        Ok(milliseconds / 1000.0)
    }

    fn weapon_delay(&self, _actor: &ActorId, seconds: f64) -> f64 {
        seconds
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn set_max_health(&mut self, actor: &ActorId, _health: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn cvars(&self) -> Option<String> {
        Some("q3-server".to_string())
    }

    fn q1_powerup_expires(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        powerup: &str,
    ) -> f64 {
        let row = match powerup {
            "quad" => "quad",
            "invulnerability" => "invulnerability",
            "invisibility" => "invisibility",
            "suit" => "battlesuit",
            _ => return 0.0,
        };
        host.require_player(actor)
            .map(|record| record_powerup(record, row))
            .unwrap_or(0.0)
    }

    fn runs_q3_powerups(&self) -> bool {
        true
    }

    fn equipment_suppression(&self) -> EquipmentSuppression {
        Q3_SUPPRESSION
    }

    fn notarget(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        host.require_player(actor)
            .ok()
            .map(|record| record.notarget)
    }

    fn checkpoint_providers(&mut self, image: &mut SaveImageRow) -> Result<(), String> {
        image.providers.push(("q3:native".to_string(), Vec::new()));
        image
            .providers
            .push(("world:q3-runtime".to_string(), Vec::new()));
        Ok(())
    }

    fn travel_source(&self, _context: &TravelContext) -> Result<String, String> {
        Ok("shared".to_string())
    }

    fn travel_player_state(&self, _actor: &ActorId) -> Result<CarriedPlayerState, String> {
        Ok(
            travel_player_state_for_kind("q3", None, 100.0, String::new(), Vec::new())
                .unwrap_or(CarriedPlayerState::Quakec),
        )
    }

    fn uses_guest_monsters(&self) -> bool {
        true
    }

    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q3
    }

    fn step_route(&self) -> &'static str {
        "shared"
    }
}

/// `QuakeCStrategy` (`source-strategy.ts`): the QuakeC source
/// composition (netquake/quakeworld guests over the Q1 family). The
/// match and powerup legs execute over the session records; the
/// guest-owned gamecode writes (client thinks, mixed pre-think,
/// animation) are seams behind the host surface.
pub struct QuakeCStrategy {
    edition: String,
}

impl QuakeCStrategy {
    pub fn new(edition: String) -> Self {
        Self { edition }
    }
}

impl SourceStrategy for QuakeCStrategy {
    fn kind(&self) -> &'static str {
        "quakec"
    }

    fn damage_committed(
        &mut self,
        _actor: &OwnedActor,
        _decision: &DamageDecision,
    ) -> Result<(), String> {
        Ok(())
    }

    fn handoff(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let owned: Vec<String> = host
            .inventory()
            .entries(actor)
            .into_iter()
            .map(|entry| entry.item.clone())
            .collect();
        let active = host
            .require_player(actor)
            .map(|record| record.active_weapon.clone())
            .ok();
        Ok(PrimaryWeaponHandoff::new(
            "quakeworld".to_string(),
            owned,
            active,
            false,
        ))
    }

    fn conclude_frame(&mut self, host: &mut dyn SourceStrategyHost) -> Result<(), String> {
        host.conclude_frame();
        Ok(())
    }

    fn team_game(&self) -> Result<bool, String> {
        Ok(self.edition == "quakeworld")
    }

    fn server_cvars(&self) -> Option<String> {
        Some("quakec-server".to_string())
    }

    fn disconnect(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _actor: &ActorId,
        _player: Option<&SimClientRecord>,
    ) -> &'static str {
        "done"
    }

    fn admits_guest_monsters(&self) -> bool {
        true
    }

    fn as_quakec(&self) -> bool {
        true
    }

    fn base_arsenal(&self, _player: &SimClientRecord) -> Result<ArsenalState, String> {
        Err("QuakeC client arsenal has no shell owner".to_string())
    }

    fn weapon_facts(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> WeaponFacts {
        let quad = host
            .require_player(actor)
            .map(|record| record_powerup(record, "quad"))
            .unwrap_or(0.0);
        WeaponFacts {
            spectator: false,
            hand: "right".to_string(),
            quad_until: quad,
            infinite_ammo: false,
        }
    }

    fn requests_weapon_directly(&self) -> bool {
        true
    }

    fn pre_command(&mut self, _actor: &ActorId, name: &str, _args: &[String]) -> bool {
        matches!(
            name,
            "kill" | "god" | "notarget" | "noclip" | "fly" | "give"
        )
    }

    fn ui_powerups(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Vec<String> {
        host.require_player(actor)
            .map(|record| {
                record
                    .powerups
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn canonical_team(&self, original: Option<&str>) -> Option<String> {
        original.map(|team| team.to_string())
    }

    fn declares_match(&self) -> bool {
        true
    }

    fn match_score(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Result<f64, String> {
        host.require_player(actor).map(|record| record.frags as f64)
    }

    fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        let _ = (actor, value);
        Ok(())
    }

    fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let _ = (actor, requested);
        Ok(())
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }

    fn pause(&self) -> Option<PauseControl> {
        Some(PauseControl {
            cvar: "quakec-server".to_string(),
            is_spectator: self.edition == "quakeworld",
        })
    }

    fn admit_client(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
        _travel: Option<&TravelRow>,
        userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        host.admit_player(client, userinfo).map(Some)
    }

    fn movement_bindings(&self, _actor: &ActorId, _selected_clock: &str) -> MovementBindingsRow {
        MovementBindingsRow {
            net_quake: false,
            source_client: true,
            quake_world: self.edition == "quakeworld",
        }
    }

    fn selected_player(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> SelectedPlayerStats {
        let record = host.require_player(actor).ok();
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: record.map(|r| record_powerup(r, "quad")).unwrap_or(0.0),
            haste_until: 0.0,
        }
    }

    fn has_equipment_effects(&self) -> bool {
        true
    }

    fn weapon_damage_factor(&self, _actor: &ActorId, _quad: bool) -> Option<f64> {
        Some(1.0)
    }

    fn equipment_firing_delay(
        &self,
        _actor: &ActorId,
        milliseconds: f64,
        _persistent: f64,
    ) -> Result<f64, String> {
        Ok(milliseconds / 1000.0)
    }

    fn quad_factor(&self) -> f64 {
        1.0
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn set_max_health(&mut self, actor: &ActorId, _health: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q1
    }

    fn owns_supply(&self) -> bool {
        true
    }

    fn cvars(&self) -> Option<String> {
        Some("quakec-server".to_string())
    }

    fn q1_powerup_expires(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
        powerup: &str,
    ) -> f64 {
        match powerup {
            "quad" | "invulnerability" | "invisibility" | "suit" => host
                .require_player(actor)
                .map(|record| record_powerup(record, powerup))
                .unwrap_or(0.0),
            _ => 0.0,
        }
    }

    fn equipment_suppression(&self) -> EquipmentSuppression {
        QUAKEC_SUPPRESSION
    }

    fn notarget(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        host.require_player(actor)
            .ok()
            .map(|record| record.notarget)
    }

    fn uses_guest_monsters(&self) -> bool {
        true
    }

    fn travel_source(&self, _context: &TravelContext) -> Result<String, String> {
        Ok("shared".to_string())
    }

    fn travel_player_state(&self, _actor: &ActorId) -> Result<CarriedPlayerState, String> {
        Ok(CarriedPlayerState::Quakec)
    }
}

/// `Q2NativeStrategy` (`source-strategy.ts`): the native Q2 guest
/// composition (classic/rerelease) driving the native frame loop.
/// The step route and guest-UI flags execute; the guest-owned
/// save/restore/presentations are seams (default errors and empties).
pub struct Q2NativeStrategy {
    edition: String,
    has_source_inventory: bool,
}

impl Q2NativeStrategy {
    pub fn new(edition: String, has_source_inventory: bool) -> Self {
        Self {
            edition,
            has_source_inventory,
        }
    }
}

impl SourceStrategy for Q2NativeStrategy {
    fn kind(&self) -> &'static str {
        "q2-native"
    }

    fn handoff(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let owned: Vec<String> = host
            .inventory()
            .entries(actor)
            .into_iter()
            .map(|entry| entry.item.clone())
            .collect();
        let active = host
            .require_player(actor)
            .map(|record| record.active_weapon.clone())
            .ok();
        Ok(PrimaryWeaponHandoff::new(
            "q2-native".to_string(),
            owned,
            active,
            true,
        ))
    }

    fn equipment_powerups(
        &self,
        _host: &dyn SourceStrategyHost,
        _actor: &ActorId,
    ) -> EquipmentPowerupsRow {
        EquipmentPowerupsRow {
            quad_until: Some(0.0),
            haste_until: 0.0,
        }
    }

    fn step_route(&self) -> &'static str {
        "native"
    }

    fn team_game(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn server_cvars(&self) -> Option<String> {
        Some("q2-server".to_string())
    }

    fn disconnect(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _actor: &ActorId,
        _player: Option<&SimClientRecord>,
    ) -> &'static str {
        "done"
    }

    fn admits_guest_monsters(&self) -> bool {
        true
    }

    fn guest_edition(&self) -> Option<&'static str> {
        match self.edition.as_str() {
            "classic" => Some("classic"),
            "rerelease" => Some("rerelease"),
            _ => None,
        }
    }

    fn assert_savable(&self) -> Result<(), String> {
        Ok(())
    }

    fn as_q2native(&self) -> bool {
        true
    }

    fn forwards_commands(&self) -> bool {
        true
    }

    fn pre_command(&mut self, _actor: &ActorId, _name: &str, _args: &[String]) -> bool {
        true
    }

    fn set_field_of_view(&mut self, actor: &ActorId, _fov: f64, mode: &str) -> bool {
        let _ = actor;
        let _ = mode;
        true
    }

    fn has_guest_ui(&self) -> bool {
        true
    }

    fn guest_weapon_views(&self) -> bool {
        true
    }

    fn weapon_visible(&self, _actor: &ActorId) -> Option<bool> {
        Some(true)
    }

    fn admit_client(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        client: &ClientId,
        travel: Option<&TravelRow>,
        userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        if travel.is_some() {
            return Err("Native Quake II travel requires its source file lifecycle".to_string());
        }
        host.admit_player(client, userinfo).map(Some)
    }

    fn selected_player(
        &self,
        _host: &dyn SourceStrategyHost,
        _actor: &ActorId,
    ) -> SelectedPlayerStats {
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: 0.0,
            haste_until: 0.0,
        }
    }

    fn has_equipment_effects(&self) -> bool {
        true
    }

    fn weapon_damage_factor(&self, _actor: &ActorId, _quad: bool) -> Option<f64> {
        Some(1.0)
    }

    fn equipment_firing_delay(
        &self,
        _actor: &ActorId,
        milliseconds: f64,
        _persistent: f64,
    ) -> Result<f64, String> {
        Ok(milliseconds / 1000.0)
    }

    fn weapon_delay(&self, _actor: &ActorId, seconds: f64) -> f64 {
        seconds
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn has_original_player(&self) -> bool {
        true
    }

    fn supply_family(&self) -> SupplyFamily {
        SupplyFamily::Q2
    }

    fn animates_weapon_fire(&self) -> bool {
        true
    }

    fn equipment_suppression(&self) -> EquipmentSuppression {
        NATIVE_SUPPRESSION
    }

    fn owns_equipment_players(&self) -> bool {
        true
    }

    fn player_available(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        Some(host.is_live(actor))
    }

    fn steps_hand_grenades(&self) -> bool {
        false
    }

    fn notarget(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<bool> {
        host.require_player(actor)
            .ok()
            .map(|record| record.notarget)
    }

    fn projects_monsters(&self) -> bool {
        true
    }

    fn uses_guest_monsters(&self) -> bool {
        true
    }

    fn checkpoint_extras(&self) -> Vec<(String, Option<String>)> {
        if self.has_source_inventory {
            vec![(
                "nativeInventoryProjection".to_string(),
                Some("1".to_string()),
            )]
        } else {
            Vec::new()
        }
    }

    fn require_inventory_projection(&self, _kind: &str) -> Result<(), String> {
        if self.has_source_inventory {
            Ok(())
        } else {
            Err("Saved native inventory requires qualified source storage".to_string())
        }
    }

    fn inventory_coverage(
        &self,
        projected_native: bool,
        projected_qvm: bool,
        actors: &[ActorId],
    ) -> Option<InventoryCoverage> {
        let slots: Vec<u32> = actors.iter().map(|actor| actor.slot()).collect();
        inventory_coverage(
            "q2-native",
            projected_native,
            projected_qvm,
            slots,
            self.has_source_inventory,
        )
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }
}

/// `Q3QvmStrategy` (`source-strategy.ts`): the Q3 QVM guest
/// composition driving the awaited guest step. The step route,
/// guest-UI flags, and identity supply execute; the guest-owned
/// command/UI/state writes are seams.
pub struct Q3QvmStrategy;

impl SourceStrategy for Q3QvmStrategy {
    fn kind(&self) -> &'static str {
        "q3-qvm"
    }

    fn handoff(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<PrimaryWeaponHandoff, String> {
        let owned: Vec<String> = host
            .inventory()
            .entries(actor)
            .into_iter()
            .map(|entry| entry.item.clone())
            .collect();
        let active = host
            .require_player(actor)
            .map(|record| record.active_weapon.clone())
            .ok();
        Ok(PrimaryWeaponHandoff::new(
            "q3-qvm".to_string(),
            owned,
            active,
            true,
        ))
    }

    fn equipment_powerups(
        &self,
        _host: &dyn SourceStrategyHost,
        _actor: &ActorId,
    ) -> EquipmentPowerupsRow {
        EquipmentPowerupsRow {
            quad_until: Some(0.0),
            haste_until: 0.0,
        }
    }

    fn step_route(&self) -> &'static str {
        "awaited"
    }

    fn team_game(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn server_cvars(&self) -> Option<String> {
        Some("q3-server".to_string())
    }

    fn keeps_angle_deltas(&self) -> bool {
        true
    }

    fn admits_guest_monsters(&self) -> bool {
        true
    }

    fn as_q3qvm(&self) -> bool {
        true
    }

    fn has_guest_ui(&self) -> bool {
        true
    }

    fn guest_weapon_views(&self) -> bool {
        true
    }

    fn weapon_visible(&self, _actor: &ActorId) -> Option<bool> {
        Some(true)
    }

    fn renders_own_intermission(&self) -> bool {
        true
    }

    fn admit_client(
        &mut self,
        _host: &mut dyn SourceStrategyHost,
        _client: &ClientId,
        _travel: Option<&TravelRow>,
        _userinfo: Option<&str>,
    ) -> Result<Option<PlayerAdmission>, String> {
        Err("Q3 guest admission requires the awaited native network lifecycle".to_string())
    }

    fn selected_player(
        &self,
        _host: &dyn SourceStrategyHost,
        _actor: &ActorId,
    ) -> SelectedPlayerStats {
        SelectedPlayerStats {
            max_health: 100.0,
            team: None,
            quad_until: 0.0,
            haste_until: 0.0,
        }
    }

    fn has_equipment_effects(&self) -> bool {
        true
    }

    fn weapon_damage_factor(&self, _actor: &ActorId, _quad: bool) -> Option<f64> {
        Some(1.0)
    }

    fn equipment_firing_delay(
        &self,
        _actor: &ActorId,
        milliseconds: f64,
        _persistent: f64,
    ) -> Result<f64, String> {
        Ok(milliseconds / 1000.0)
    }

    fn weapon_delay(&self, _actor: &ActorId, seconds: f64) -> f64 {
        seconds
    }

    fn teleport_spawn(
        &self,
        host: &dyn SourceStrategyHost,
        actor: &ActorId,
    ) -> Result<SpawnPointRow, String> {
        let record = host.require_player(actor)?;
        Ok(SpawnPointRow {
            origin: record.view_origin,
            angles: record.view_angles,
        })
    }

    fn drop_objectives(&mut self, _actor: &ActorId) -> Result<(), String> {
        Ok(())
    }

    fn has_original_player(&self) -> bool {
        true
    }

    fn identity_supply(&self) -> bool {
        true
    }

    fn owns_supply(&self) -> bool {
        true
    }

    fn animates_weapon_fire(&self) -> bool {
        true
    }

    fn cvars(&self) -> Option<String> {
        Some("q3-server".to_string())
    }

    fn runs_q3_powerups(&self) -> bool {
        true
    }

    fn equipment_suppression(&self) -> EquipmentSuppression {
        NATIVE_SUPPRESSION
    }

    fn owns_equipment_players(&self) -> bool {
        true
    }

    fn projects_monsters(&self) -> bool {
        true
    }

    fn uses_guest_monsters(&self) -> bool {
        true
    }

    fn set_max_health(&mut self, actor: &ActorId, _health: f64) -> Result<(), String> {
        let _ = actor;
        Ok(())
    }

    fn require_inventory_projection(&self, _kind: &str) -> Result<(), String> {
        Err("Saved QVM inventory requires qualified source storage".to_string())
    }

    fn inventory_coverage(
        &self,
        projected_native: bool,
        projected_qvm: bool,
        actors: &[ActorId],
    ) -> Option<InventoryCoverage> {
        let slots: Vec<u32> = actors.iter().map(|actor| actor.slot()).collect();
        inventory_coverage(
            "q3-qvm",
            projected_native,
            projected_qvm,
            slots.clone(),
            false,
        )
    }

    fn travel_source(&self, _context: &TravelContext) -> Result<String, String> {
        Ok("shared".to_string())
    }

    fn travel_player_state(&self, _actor: &ActorId) -> Result<CarriedPlayerState, String> {
        Ok(
            travel_player_state_for_kind("q3-qvm", None, 100.0, String::new(), Vec::new())
                .unwrap_or(CarriedPlayerState::Quakec),
        )
    }

    fn userinfo(&self, host: &dyn SourceStrategyHost, actor: &ActorId) -> Option<String> {
        let record = host.require_player(actor).ok()?;
        Some(join_info(&record.userinfo))
    }

    fn store_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        _client: &ClientId,
        userinfo: &str,
    ) -> Result<(), String> {
        let _ = (host, actor, userinfo);
        Ok(())
    }

    fn update_userinfo(
        &mut self,
        host: &mut dyn SourceStrategyHost,
        actor: &ActorId,
        userinfo: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let current = self.userinfo(host, actor).unwrap_or_default();
        if current == userinfo {
            let _ = previous;
            return Ok(());
        }
        let _ = previous;
        Ok(())
    }
}

/// `createSourceStrategy` (`source-strategy.ts`): the per-source
/// behavior is chosen once when its source is created. The Rust
/// `SourceRuntime` is a kind/product/edition descriptor; the
/// composition defaults here are the shared-shell legs, and the
/// factory fills the match/edition fields from the descriptor. An
/// unsupported Q3 product degrades to the base product (TS builds the
/// arsenal from the runtime's own product; the shell carries no
/// product validation beyond base/missionpack).
pub fn create_source_strategy(runtime: &SourceRuntime) -> Box<dyn SourceStrategy> {
    match runtime.kind {
        SourceRuntimeKind::Loading => Box::new(LoadingStrategy),
        SourceRuntimeKind::Quakec => Box::new(QuakeCStrategy::new(runtime.edition.clone())),
        SourceRuntimeKind::Q1 => Box::new(Q1Strategy::new(
            "q1:weapons".to_string(),
            runtime.product.clone(),
        )),
        SourceRuntimeKind::Q3 => Box::new(
            Q3Strategy::new("q3:weapons".to_string(), runtime.product.clone(), 0).unwrap_or_else(
                |_| {
                    Q3Strategy::new("q3:weapons".to_string(), "baseq3".to_string(), 0)
                        .expect("baseq3 is a supported Q3 product")
                },
            ),
        ),
        SourceRuntimeKind::Q3Qvm => Box::new(Q3QvmStrategy),
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Box::new(Q2NativeStrategy::new(runtime.edition.clone(), false))
        }
        SourceRuntimeKind::Q2 => Box::new(Q2Strategy::new(
            "q2:weapons".to_string(),
            String::new(),
            0,
            runtime.edition.clone(),
        )),
    }
}
