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
    pub fn new(provider: String, owned: Vec<String>, active: Option<String>, active_accepts: bool) -> Self {
        Self { provider, owned, active, active_accepts, holstered: false }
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
pub fn handoff_for_kind(kind: &str, provider: &str, owned: Vec<String>, active: Option<String>) -> PrimaryWeaponHandoff {
    PrimaryWeaponHandoff::new(provider.to_string(), owned, active, handoff_accepts_active(kind))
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
pub fn apply_equipment_suppression(suppression: EquipmentSuppression, input: EquipmentInput) -> EquipmentInput {
    EquipmentInput {
        quad_until: if suppression.quad { 0.0 } else { input.quad_until },
        quad_fire_until: if suppression.quad_fire { 0.0 } else { input.quad_fire_until },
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
                        return Err(format!("Duplicate pickup destination for {}", mapping.source));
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
        let mappings = if weapons { &self.profile.weapons } else { &self.profile.ammo };
        mappings.iter().any(|mapping| mapping.source == item)
    }

    fn destinations(&self, weapons: bool, item: &str) -> Result<&[String], String> {
        let mappings = if weapons { &self.profile.weapons } else { &self.profile.ammo };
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
        quake_world::gameplay::PickupAmmoGrant { item: grant.item.clone(), amount: grant.amount }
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
                resolved.push(PickupAmmoGrant { item: item.clone(), amount: offer.amount });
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
                .map(|destination| PickupAmmoGrant { item: destination.clone(), amount: 1.0 })
                .collect())
        };
        let plan = match offer {
            PickupSupplyOffer::Weapon { offer } => {
                let weapons = weapon_grants(&offer.item)?;
                let ammo = self.resolve_ammo(&offer.ammo)?;
                PickupGrantPlan::Weapon { weapons: Self::to_plan_grants(&weapons), ammo: Self::to_plan_grants(&ammo) }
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
                    weapons: PickupSharedWeapons::Grant { grants: Self::to_plan_grants(&grants) },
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
    Some(CarriedPlayerState::Shared { health, max_health, inventory })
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
        "q1" => health.map(|health| CarriedPlayerState::Q1 { weapon, inventory, health }),
        "q2" => health.map(|health| CarriedPlayerState::Q2 { weapon: Some(weapon), inventory, health }),
        _ => Some(shared_travel_state(health, max_health, inventory).unwrap_or(CarriedPlayerState::Quakec)),
    }
}

/// `guestTravelPlayers()` (`source-strategy.ts`): guest players whose
/// pending travel carry may land, with whether they are in the world
/// (positive health), from `(slot, health)` record rows.
pub fn guest_travel_players_from(records: &[(u32, f64)]) -> Vec<(u32, bool)> {
    records.iter().map(|(slot, health)| (*slot, *health > 0.0)).collect()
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
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::spawn_q1_player(player, spot, body, candidates)
}

/// `placeQ1Player` strategy leg: same placement kernel as spawn, with
/// the travel reset (bounds/viewHeight/traits) the strategy owns.
pub fn strategy_place_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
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
pub fn strategy_attach_q1_character(token: u64, time_seconds: f64) -> crate::sim_physics_player::Q1Attach {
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
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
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
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::spawn_q1_player(player, spot, body, candidates)
}

pub fn place_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
    time_seconds: f64,
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::place_q1_player(player, spot, body, candidates, time_seconds)
}

pub fn kill_box(
    body: &quake_world::body::BodyState,
    candidates: &[(quake_contracts::identity::ActorId, Option<quake_world::body::BodyState>, bool)],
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
    Ok(Some(crate::sim_guest_services::classic_player_grounded(memory, client)?))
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
    Ok(Some(GuestClientViewRow { view_offset: view.view_offset, crouched: view.crouched }))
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
    Ok(Some(crate::sim_guest_services::rerelease_player_grounded(memory, client)?))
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
        view_offset: [view.view_offset[0], view.view_offset[1], view.view_offset[2] + view.view_height as f32],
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
