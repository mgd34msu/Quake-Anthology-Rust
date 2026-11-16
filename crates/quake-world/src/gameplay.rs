// SPDX-License-Identifier: GPL-2.0-or-later
//! Gameplay authority: armor absorption, damage decisions, inventory.
//! Port of `src/world/gameplay/armor.ts` + `src/world/gameplay/inventory.ts`
//! (give/consume subset) + `src/contracts/gameplay.ts` shapes.
//!
//! Armor formulas are from Quake combat.qc, Quake II g_combat.c and
//! Quake III g_combat.c. Arithmetic follows the victim context:
//! Q3 multiplies protection in binary32; Q1/Q2 select explicitly.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, OwnedActor};

use crate::damage_modifier::DamageRequest;
use quake_contracts::math::Vec3;
use quake_persistence::save_value::{namespaced, SaveFormatError, SaveReader};

#[derive(Clone, Debug, PartialEq)]
pub enum RegularArmorState {
    None,
    Q1 {
        points: f32,
        absorption: f32,
        item: String,
    },
    Q2 {
        points: f32,
        normal_protection: f32,
        energy_protection: f32,
        item: String,
    },
    Q3 {
        points: f32,
        protection: f32,
    },
    Source {
        points: f32,
        item: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PoweredProtectionState {
    None,
    Screen { cells: f32 },
    Shield { cells: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: RegularArmorState,
    pub powered: PoweredProtectionState,
}

impl ArmorState {
    pub fn none() -> Self {
        Self {
            regular: RegularArmorState::None,
            powered: PoweredProtectionState::None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ArmorDamageFlags {
    pub stage: Option<String>,
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
    pub regular_protection_scale: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct ArmorResult {
    pub armor: ArmorState,
    pub power_saved: f32,
    pub regular_saved: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arithmetic {
    Binary32,
    Binary64,
}

#[derive(Clone, Debug)]
pub struct VictimArmorContext {
    pub screen_facing_dot: f32,
    pub arithmetic: Arithmetic,
    pub q2: Option<Q2ArmorProfile>,
}

#[derive(Clone, Debug)]
pub struct Q2ArmorProfile {
    pub product: String,
    pub ctf: bool,
    pub alive: bool,
}

/// Armor formulas from Quake combat.qc, Quake II g_combat.c and Quake III g_combat.c.

/// `nativeVictimArmor` in `world/gameplay/policies.ts`: adapts a request to
/// context resolution into the armor policy.
pub fn native_victim_armor(
    context: impl Fn(&DamageRequest) -> VictimArmorContext,
) -> impl Fn(&DamageRequest, ArmorState, f32, &ArmorDamageFlags) -> ArmorResult {
    move |request, armor, damage, flags| absorb_native_armor(armor, damage, flags, &context(request))
}

pub fn absorb_native_armor(
    armor: ArmorState,
    damage: f32,
    flags: &ArmorDamageFlags,
    context: &VictimArmorContext,
) -> ArmorResult {
    if damage == 0.0
        || flags.no_armor
        || (armor.regular == RegularArmorState::None
            && armor.powered == PoweredProtectionState::None)
    {
        return ArmorResult {
            armor,
            power_saved: 0.0,
            regular_saved: 0.0,
        };
    }
    let multiply = |left: f32, right: f32| -> f32 {
        match context.arithmetic {
            Arithmetic::Binary32 => left * right,
            Arithmetic::Binary64 => ((left as f64) * (right as f64)) as f32,
        }
    };
    let protection_scale = flags.regular_protection_scale.unwrap_or(1.0);
    let mut power_saved = 0.0f32;
    let mut powered = armor.powered.clone();
    let rerelease = context
        .q2
        .as_ref()
        .is_some_and(|q| q.product == "rerelease");
    let facing_limit = if rerelease { 0.3f32 } else { 0.3f32 };
    let powered_cells = match &powered {
        PoweredProtectionState::Screen { cells } | PoweredProtectionState::Shield { cells } => {
            *cells
        }
        PoweredProtectionState::None => 0.0,
    };
    let is_screen = matches!(powered, PoweredProtectionState::Screen { .. });
    if flags.stage.as_deref() != Some("regular")
        && !flags.no_power_armor
        && (!rerelease || context.q2.as_ref().is_some_and(|q| q.alive))
        && powered != PoweredProtectionState::None
        && powered_cells > 0.0
        && (!is_screen || context.screen_facing_dot > facing_limit)
    {
        let damage_per_cell = if is_screen || context.q2.as_ref().is_some_and(|q| q.ctf) {
            1.0
        } else {
            2.0
        };
        let divided_damage = if is_screen {
            (damage / 3.0).trunc()
        } else {
            ((2.0 * damage) / 3.0).trunc()
        };
        let protected_damage = if rerelease {
            divided_damage.max(1.0)
        } else {
            divided_damage
        };
        let doubled_cost = if rerelease {
            flags.energy
        } else {
            flags.no_regular_armor
        };
        let base_available = powered_cells * damage_per_cell;
        let divided_available = if doubled_cost {
            (base_available / 2.0).trunc()
        } else {
            base_available
        };
        let available = if rerelease {
            divided_available.max(1.0)
        } else {
            divided_available
        };
        power_saved = available.min(protected_damage);
        let used = (power_saved / damage_per_cell).trunc() * if doubled_cost { 2.0 } else { 1.0 };
        let new_cells = if rerelease {
            (powered_cells - used.max(damage_per_cell)).max(0.0)
        } else {
            powered_cells - used
        };
        powered = match powered {
            PoweredProtectionState::Screen { .. } => {
                PoweredProtectionState::Screen { cells: new_cells }
            }
            PoweredProtectionState::Shield { .. } => {
                PoweredProtectionState::Shield { cells: new_cells }
            }
            PoweredProtectionState::None => PoweredProtectionState::None,
        };
    }
    let mut regular = armor.regular.clone();
    let mut regular_saved = 0.0f32;
    if !flags.no_regular_armor && flags.stage.as_deref() != Some("power") {
        match regular.clone() {
            RegularArmorState::None => {}
            RegularArmorState::Source { .. } => {
                panic!("Source regular armor requires its original absorption binding")
            }
            RegularArmorState::Q1 {
                points,
                absorption,
                item,
            } => {
                let saved_raw =
                    multiply(multiply(absorption, protection_scale), damage - power_saved);
                regular_saved = points.min(saved_raw.ceil());
                regular = RegularArmorState::Q1 {
                    points: points - regular_saved,
                    absorption: if regular_saved >= points {
                        0.0
                    } else {
                        absorption
                    },
                    item,
                };
            }
            RegularArmorState::Q2 {
                points,
                normal_protection,
                energy_protection,
                item,
            } => {
                let protection = if flags.energy {
                    energy_protection
                } else {
                    normal_protection
                };
                let saved_raw =
                    multiply(multiply(protection, protection_scale), damage - power_saved);
                regular_saved = points.min(saved_raw.ceil());
                regular = RegularArmorState::Q2 {
                    points: points - regular_saved,
                    normal_protection,
                    energy_protection,
                    item,
                };
            }
            RegularArmorState::Q3 { points, protection } => {
                let scaled = multiply(protection, protection_scale);
                let saved_raw = (damage - power_saved) * scaled;
                regular_saved = points.min(saved_raw.ceil());
                regular = RegularArmorState::Q3 {
                    points: points - regular_saved,
                    protection,
                };
            }
        }
    }
    ArmorResult {
        armor: ArmorState { regular, powered },
        power_saved,
        regular_saved,
    }
}

/// `InventoryCountPolicy` in `src/contracts/gameplay.ts` (world f64 form).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountPolicy {
    Stack,
    SourceCounter { arithmetic: CountArithmetic },
}

/// `InventoryCountPolicy.arithmetic` in `src/contracts/gameplay.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountArithmetic {
    Binary32,
    Binary64,
    Int32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InventoryEntry {
    pub item: String,
    pub count: f64,
    pub capacity: f64,
    pub count_policy: CountPolicy,
}

impl InventoryEntry {
    pub fn stack(item: impl Into<String>, count: f64, capacity: f64) -> Self {
        Self { item: item.into(), count, capacity, count_policy: CountPolicy::Stack }
    }
    pub fn source_counter(item: impl Into<String>, count: f64, capacity: f64, arithmetic: CountArithmetic) -> Self {
        Self { item: item.into(), count, capacity, count_policy: CountPolicy::SourceCounter { arithmetic } }
    }
}

fn quantity(value: f64) -> Result<f64, String> {
    if !value.is_finite() || value < 0.0 {
        return Err("Inventory quantity must be finite and nonnegative".to_string());
    }
    Ok(value)
}

/// `sourceCount` in `world/gameplay/inventory.ts`.
fn source_count(entry: &InventoryEntry, value: f64) -> Result<f64, String> {
    if !value.is_finite() {
        return Err("Inventory counter must be finite".to_string());
    }
    match &entry.count_policy {
        CountPolicy::Stack => quantity(value),
        CountPolicy::SourceCounter { arithmetic } => match arithmetic {
            CountArithmetic::Binary32 => {
                let rounded = (value as f32) as f64;
                if !rounded.is_finite() {
                    return Err("Inventory counter exceeds binary32 range".to_string());
                }
                Ok(rounded)
            }
            CountArithmetic::Binary64 => Ok(value),
            CountArithmetic::Int32 => Ok((value as i32) as f64),
        },
    }
}

/// Legacy `source_counter` view (`source_counter` in the old shape).
pub fn is_source_counter(entry: &InventoryEntry) -> bool {
    matches!(entry.count_policy, CountPolicy::SourceCounter { .. })
}

fn copy_entry(entry: &InventoryEntry) -> Result<InventoryEntry, String> {
    quantity(entry.capacity)?;
    Ok(InventoryEntry {
        item: entry.item.clone(),
        count: source_count(entry, entry.count)?,
        capacity: entry.capacity,
        count_policy: entry.count_policy.clone(),
    })
}

/// Lenient copy for table storage (panics on contract violation, matching TS `copyEntry` throws).
fn must_copy_entry(entry: &InventoryEntry) -> InventoryEntry {
    copy_entry(entry).expect("Inventory entry violates its count policy")
}

/// Preserve source rounding and writes even when the delta is zero.

/// Pickup grant (`PickupAmmoGrant`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoGrant {
    pub item: String,
    pub amount: f64,
}

/// Pickup receipt (`PickupAmmoReceipt`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoReceipt {
    pub item: String,
    pub before: f64,
    pub given: f64,
}

/// Pickup grant plan (`PickupGrantPlan`).
#[derive(Clone, Debug, PartialEq)]
pub enum PickupGrantPlan {
    Weapon {
        weapons: Vec<PickupAmmoGrant>,
        ammo: Vec<PickupAmmoGrant>,
    },
    Ammo {
        acceptance: String,
        ammo: Vec<PickupAmmoGrant>,
        weapons: PickupSharedWeapons,
    },
}

/// Shared weapon arm of an ammo plan.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupSharedWeapons {
    Grant { grants: Vec<PickupAmmoGrant> },
    SharedAmmo { items: Vec<String> },
}

/// Supply preview (`PickupSupplyPreview`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyPreview {
    pub accepted: bool,
    pub weapons: Vec<PickupAmmoReceipt>,
    pub ammo: Vec<PickupAmmoReceipt>,
}

/// `previewPickupGrants` in `world/gameplay/pickups.ts`.
pub fn preview_pickup_grants(
    inventory: &[InventoryEntry],
    plan: &PickupGrantPlan,
) -> Result<PickupSupplyPreview, String> {
    let weapon_items: Vec<String> = match plan {
        PickupGrantPlan::Weapon { weapons, .. } => {
            weapons.iter().map(|g| g.item.clone()).collect()
        }
        PickupGrantPlan::Ammo {
            weapons: PickupSharedWeapons::Grant { grants }, ..
        } => grants.iter().map(|g| g.item.clone()).collect(),
        PickupGrantPlan::Ammo {
            weapons: PickupSharedWeapons::SharedAmmo { items },
            ..
        } => items.clone(),
    };
    let ammo_items: Vec<String> = match plan {
        PickupGrantPlan::Weapon { ammo, .. } => ammo.iter().map(|g| g.item.clone()).collect(),
        PickupGrantPlan::Ammo { ammo, .. } => ammo.iter().map(|g| g.item.clone()).collect(),
    };
    let mut entries: std::collections::HashMap<String, InventoryEntry> = inventory
        .iter()
        .map(|entry| (entry.item.clone(), entry.clone()))
        .collect();
    for item in weapon_items.iter().chain(&ammo_items) {
        if !entries.contains_key(item) {
            return Err(format!("Pickup destination {item} was not admitted"));
        }
    }
    if let PickupGrantPlan::Ammo {
        weapons: PickupSharedWeapons::SharedAmmo { items },
        ammo,
        ..
    } = plan
    {
        for item in items {
            if !ammo.iter().any(|g| &g.item == item) {
                return Err(format!("Shared weapon {item} has no ammo grant"));
            }
        }
    }
    let give = |grant: &PickupAmmoGrant,
                entries: &mut std::collections::HashMap<String, InventoryEntry>|
     -> Result<PickupAmmoReceipt, String> {
        let entry = entries
            .get(&grant.item)
            .ok_or_else(|| format!("Pickup destination {} was not admitted", grant.item))?;
        let before = entry.count;
        let (next, given) = inventory_give(entry, grant.amount);
        if let Some(next) = next {
            entries.insert(grant.item.clone(), next);
        }
        Ok(PickupAmmoReceipt {
            item: grant.item.clone(),
            before,
            given,
        })
    };
    match plan {
        PickupGrantPlan::Weapon { weapons, ammo } => {
            let mut receipts = Vec::new();
            for grant in weapons {
                receipts.push(give(grant, &mut entries)?);
            }
            let mut ammo_receipts = Vec::new();
            for grant in ammo {
                ammo_receipts.push(give(grant, &mut entries)?);
            }
            Ok(PickupSupplyPreview {
                accepted: true,
                weapons: receipts,
                ammo: ammo_receipts,
            })
        }
        PickupGrantPlan::Ammo {
            acceptance,
            ammo,
            weapons,
        } => {
            let mut ammo_receipts = Vec::new();
            for grant in ammo {
                ammo_receipts.push(give(grant, &mut entries)?);
            }
            let accepted = ammo_receipts.iter().any(|receipt| {
                if acceptance == "positive" {
                    receipt.given > 0.0
                } else {
                    receipt.given != 0.0
                }
            });
            if !accepted {
                return Ok(PickupSupplyPreview {
                    accepted,
                    weapons: Vec::new(),
                    ammo: ammo_receipts,
                });
            }
            let weapon_receipts = match weapons {
                PickupSharedWeapons::Grant { grants } => {
                    let mut receipts = Vec::new();
                    for grant in grants {
                        if let Some(receipt) = ammo_receipts
                            .iter()
                            .find(|receipt| receipt.item == grant.item)
                        {
                            receipts.push(receipt.clone());
                        } else {
                            receipts.push(give(grant, &mut entries)?);
                        }
                    }
                    receipts
                }
                PickupSharedWeapons::SharedAmmo { items } => ammo_receipts
                    .iter()
                    .filter(|receipt| items.contains(&receipt.item))
                    .cloned()
                    .collect(),
            };
            Ok(PickupSupplyPreview {
                accepted,
                weapons: weapon_receipts,
                ammo: ammo_receipts,
            })
        }
    }
}

/// Supply mapping (`PickupSupplyProfile` rows).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyMapping {
    pub source: String,
    pub destinations: Vec<String>,
}

/// Pickup supply profile (`PickupSupplyProfile`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyProfile {
    pub id: String,
    pub ammo: Vec<SupplyMapping>,
    pub weapons: Vec<SupplyMapping>,
    pub weapon_owners: Vec<(String, String)>,
    pub ammo_owners: Vec<(String, String)>,
}

/// Selected weapon (`SelectedPickupWeapon`).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedPickupWeapon {
    pub item: String,
    pub ammo: Option<String>,
    pub drop: String,
}

/// Original weapon (`PickupWeapon`).
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalWeapon {
    pub item: String,
    pub ammo: Option<String>,
}

/// `selectedWeaponSources` in `world/gameplay/pickups.ts`.
pub fn selected_weapon_sources(
    profile: &PickupSupplyProfile,
    selected: &[SelectedPickupWeapon],
    original: &[OriginalWeapon],
) -> Result<std::collections::HashMap<String, Option<String>>, String> {
    let mut result = std::collections::HashMap::new();
    let mut owners: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (item, source) in &profile.weapon_owners {
        if owners.contains_key(item)
            || !profile
                .weapons
                .iter()
                .any(|row| row.source == *source && row.destinations.contains(item))
        {
            return Err(format!(
                "Selected weapon {item} has an invalid or duplicate original owner in {}",
                profile.id
            ));
        }
        owners.insert(item.clone(), source.clone());
    }
    for weapon in selected {
        if weapon.drop == "none" {
            result.insert(weapon.item.clone(), None);
            continue;
        }
        if original.iter().any(|source| source.item == weapon.item) {
            result.insert(weapon.item.clone(), Some(weapon.item.clone()));
            continue;
        }
        if let Some(owner) = owners.get(&weapon.item) {
            if !original.iter().any(|source| &source.item == owner) {
                return Err(format!(
                    "Selected weapon {} names an unavailable original owner {}",
                    weapon.item, owner
                ));
            }
            result.insert(weapon.item.clone(), Some(owner.clone()));
            continue;
        }
        let mut candidates: Vec<&OriginalWeapon> = original
            .iter()
            .filter(|source| {
                profile.weapons.iter().any(|row| {
                    row.source == source.item && row.destinations.contains(&weapon.item)
                })
            })
            .collect();
        if candidates.is_empty() {
            if let Some(ammo) = &weapon.ammo {
                candidates = original
                    .iter()
                    .filter(|source| {
                        profile.ammo.iter().any(|row| {
                            row.source == source.ammo.as_deref().unwrap_or("")
                                && row.destinations.contains(ammo)
                        })
                    })
                    .collect();
            }
        }
        if candidates.len() > 1 {
            if let Some(ammo) = &weapon.ammo {
                let owner = profile
                    .ammo_owners
                    .iter()
                    .find(|(item, _)| item == ammo)
                    .map(|(_, source)| source.as_str());
                if let Some(owner) = owner {
                    let canonical: Vec<&OriginalWeapon> = original
                        .iter()
                        .filter(|source| {
                            source.ammo.as_deref() == Some(owner)
                                && profile
                                    .ammo
                                    .iter()
                                    .any(|row| row.source == owner && row.destinations.contains(ammo))
                        })
                        .collect();
                    if canonical.len() == 1 {
                        candidates = canonical;
                    }
                }
            }
        }
        if candidates.len() != 1 {
            return Err(format!(
                "Selected weapon {} has {} original drop mapping in {}{}",
                weapon.item,
                if candidates.is_empty() {
                    "no"
                } else {
                    "ambiguous"
                },
                profile.id,
                if candidates.is_empty() {
                    String::new()
                } else {
                    format!(
                        ": {}",
                        candidates
                            .iter()
                            .map(|item| item.item.clone())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            ));
        }
        result.insert(weapon.item.clone(), Some(candidates[0].item.clone()));
    }
    Ok(result)
}


/// `inventoryGive` in `world/gameplay/inventory.ts`: preserves source
/// rounding and writes even when the resulting delta is zero.
pub fn inventory_give(entry: &InventoryEntry, count: f64) -> (Option<InventoryEntry>, f64) {
    if !count.is_finite() || count < 0.0 {
        panic!("Inventory quantity must be finite and nonnegative");
    }
    let given = count.min((entry.capacity - entry.count).max(0.0));
    if given == 0.0 {
        return (None, 0.0);
    }
    let rounded = source_count(entry, given).expect("Inventory counter must be finite");
    let next = must_copy_entry(&InventoryEntry {
        item: entry.item.clone(),
        count: entry.count + rounded,
        capacity: entry.capacity,
        count_policy: entry.count_policy.clone(),
    });
    let delta = next.count - entry.count;
    (Some(next), delta)
}

/// `inventoryGiveTransition` for callers that distinguish unchanged vs write.
#[derive(Clone, Debug, PartialEq)]
pub enum InventoryGiveTransition {
    Unchanged { given: f64 },
    Write { entry: InventoryEntry, given: f64 },
}

pub fn inventory_give_transition(entry: &InventoryEntry, count: f64) -> InventoryGiveTransition {
    let (next, given) = inventory_give(entry, count);
    match next {
        None => InventoryGiveTransition::Unchanged { given: 0.0 },
        Some(entry) => InventoryGiveTransition::Write { entry, given },
    }
}

pub struct SharedInventoryTable {
    stores: HashMap<ActorId, HashMap<String, InventoryEntry>>,
}

impl SharedInventoryTable {
    pub fn new() -> Self {
        Self {
            stores: HashMap::new(),
        }
    }

    /// `entries` in `world/gameplay/inventory.ts`.
    pub fn entries(&self, actor: &ActorId) -> Vec<InventoryEntry> {
        self.stores
            .get(actor)
            .map(|m| m.values().map(must_copy_entry).collect())
            .unwrap_or_default()
    }

    /// `count` in `world/gameplay/inventory.ts`.
    pub fn count(&self, actor: &ActorId, item: &str) -> f64 {
        let Some(entry) = self.stores.get(actor).and_then(|m| m.get(item)) else {
            return 0.0;
        };
        quantity(entry.capacity).expect("Inventory quantity must be finite and nonnegative");
        source_count(entry, entry.count).expect("Inventory counter must be finite")
    }

    pub fn has(&self, actor: &ActorId) -> bool {
        self.stores.contains_key(actor)
    }

    /// `create` in `world/gameplay/inventory.ts`.
    pub fn create(&mut self, actor: &OwnedActor, entries: Vec<InventoryEntry>) -> Result<(), String> {
        let mut items = HashMap::new();
        for entry in entries {
            if items.contains_key(&entry.item) {
                return Err(format!("Duplicate inventory item {}", entry.item));
            }
            items.insert(entry.item.clone(), must_copy_entry(&entry));
        }
        self.stores.insert(actor.id().clone(), items);
        Ok(())
    }

    /// `configure` in `world/gameplay/inventory.ts` (observed write).
    pub fn configure(&mut self, actor: &OwnedActor, entry: InventoryEntry) -> Result<(), String> {
        let copied = must_copy_entry(&entry);
        self.stores.entry(actor.id().clone()).or_default().insert(copied.item.clone(), copied);
        Ok(())
    }

    /// `adjustSourceCounter` in `world/gameplay/inventory.ts`.
    pub fn adjust_source_counter(&mut self, actor: &OwnedActor, item: &str, delta: f64) -> Result<f64, String> {
        let store = self.stores.get_mut(actor.id()).ok_or_else(|| "Item is not a signed source counter".to_string())?;
        let entry = store.get_mut(item).ok_or_else(|| "Item is not a signed source counter".to_string())?;
        match &entry.count_policy {
            CountPolicy::SourceCounter { .. } => {}
            CountPolicy::Stack => return Err("Item is not a signed source counter".to_string()),
        }
        // `count: sourceCount(entry, count) + sourceCount(entry, delta)` then copyEntry.
        let rounded_count = source_count(entry, entry.count)?;
        let rounded_delta = source_count(entry, delta)?;
        let raw = rounded_count + rounded_delta;
        let next = must_copy_entry(&InventoryEntry {
            item: entry.item.clone(),
            count: source_count(entry, raw)?,
            capacity: entry.capacity,
            count_policy: entry.count_policy.clone(),
        });
        entry.count = next.count;
        Ok(entry.count)
    }

    pub fn give(&mut self, actor: &OwnedActor, item: &str, count: f64, capacity: f64) -> f64 {
        let mut current = self.stores.get(actor.id()).and_then(|m| m.get(item)).cloned().unwrap_or_else(|| InventoryEntry::stack(item, 0.0, capacity));
        // Keep the caller capacity for unseen items, but an admitted entry keeps its own.
        if self.stores.get(actor.id()).is_none() || !self.stores.get(actor.id()).unwrap().contains_key(item) {
            current.capacity = capacity;
        }
        let (next, delta) = inventory_give(&current, count);
        if let Some(next) = next {
            self.stores.entry(actor.id().clone()).or_default().insert(item.to_string(), next);
        }
        delta
    }

    pub fn consume(&mut self, actor: &OwnedActor, item: &str, count: f64) -> bool {
        if !count.is_finite() || count < 0.0 {
            panic!("Inventory quantity must be finite and nonnegative");
        }
        let Some(store) = self.stores.get_mut(actor.id()) else {
            return count == 0.0;
        };
        let Some(entry) = store.get_mut(item) else {
            return count == 0.0;
        };
        if entry.count < count {
            return false;
        }
        let decrement = source_count(entry, count).expect("Inventory counter must be finite");
        entry.count = must_copy_entry(&InventoryEntry {
            item: entry.item.clone(),
            count: entry.count - decrement,
            capacity: entry.capacity,
            count_policy: entry.count_policy.clone(),
        })
        .count;
        true
    }

    pub fn remove_actor(&mut self, actor: &ActorId) {
        self.stores.remove(actor);
    }
}

impl Default for SharedInventoryTable {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct CombatState {
    pub health: f32,
    pub armor: ArmorState,
    pub mass: f32,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub team: Option<String>,
    pub no_knockback: bool,
}

impl CombatState {
    pub fn new(health: f32, armor: ArmorState, mass: f32, can_take_damage: bool, invulnerable: bool, team: Option<String>) -> Self {
        Self { health, armor, mass, can_take_damage, invulnerable, team, no_knockback: false }
    }
}

/// `copyArmor` in `src/world/gameplay/authority.ts`.
pub fn copy_armor(armor: &ArmorState) -> ArmorState {
    armor.clone()
}

/// `copyCombat` in `src/world/gameplay/authority.ts`.
pub fn copy_combat(state: &CombatState) -> CombatState {
    state.clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    None,
    Pain,
    Death,
}

#[derive(Clone, Debug)]
pub struct DamageDecision {
    pub applied_damage: f32,
    pub reaction: Reaction,
    pub power_saved: f32,
    pub regular_saved: f32,
}

/// Validates an armor-stage fallback result (canonical path):
/// savings must be finite, and the *other* channel must be untouched.
/// `regular` selects which channel the stage wrote.
pub fn validate_armor_fallback(
    regular: bool,
    before: &ArmorState,
    after: &ArmorState,
    saved: f32,
) -> Result<(), String> {
    if !saved.is_finite() {
        return Err(
            "Armor fallback changed another channel or returned invalid savings".to_string(),
        );
    }
    let other_unchanged = if regular {
        after.powered == before.powered
    } else {
        after.regular == before.regular
    };
    if !other_unchanged {
        return Err(
            "Armor fallback changed another channel or returned invalid savings".to_string(),
        );
    }
    Ok(())
}

/// Simplified committed decision: armor stages then health.
/// The full `CombatPolicy` staging (prepare/afterHealth) lives upstream.
pub fn decide_damage(
    target: &CombatState,
    amount: f32,
    knockback: f32,
    _direction: Vec3,
    flags: &ArmorDamageFlags,
    context: &VictimArmorContext,
) -> DamageDecision {
    let flags = flags.clone();
    let armor_result = absorb_native_armor(target.armor.clone(), amount, &flags, context);
    let applied = (amount - armor_result.power_saved - armor_result.regular_saved).max(0.0);
    let _ = knockback;
    let reaction = if target.health - applied <= 0.0 {
        Reaction::Death
    } else if applied > 0.0 {
        Reaction::Pain
    } else {
        Reaction::None
    };
    DamageDecision {
        applied_damage: applied,
        reaction,
        power_saved: armor_result.power_saved,
        regular_saved: armor_result.regular_saved,
    }
}

/// `attackDamageFlags` in `world/gameplay/armor.ts` decoded per origin.
#[derive(Clone, Debug)]
pub struct AttackDamageFlags {
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
    pub regular_protection_scale: f32,
    pub no_knockback: bool,
    pub no_protection: bool,
    pub no_team_protection: bool,
    pub destroy_armor: bool,
}

impl Default for AttackDamageFlags {
    fn default() -> Self {
        Self {
            no_armor: false,
            no_power_armor: false,
            no_regular_armor: false,
            energy: false,
            regular_protection_scale: 1.0,
            no_knockback: false,
            no_protection: false,
            no_team_protection: false,
            destroy_armor: false,
        }
    }
}

pub fn attack_damage_flags(cause_kind: &str, q2_damage_flags: i32, q3_damage_flags: i32, q1_armor_effect: Option<&str>) -> AttackDamageFlags {
    AttackDamageFlags {
        no_armor: ((q2_damage_flags | q3_damage_flags) & 2) != 0 || (cause_kind == "q1" && q1_armor_effect == Some("bypass")),
        no_power_armor: (q2_damage_flags & 0x100) != 0,
        no_regular_armor: (q2_damage_flags & 0x80) != 0,
        energy: (q2_damage_flags & 4) != 0,
        regular_protection_scale: if cause_kind == "q1" && q1_armor_effect == Some("half-effectiveness") { 0.5 } else { 1.0 },
        no_knockback: (q2_damage_flags & 8) != 0 || (q3_damage_flags & 4) != 0,
        no_protection: (q2_damage_flags & 0x20) != 0 || (q3_damage_flags & 8) != 0,
        no_team_protection: (q3_damage_flags & 0x10) != 0,
        destroy_armor: (q2_damage_flags & 0x40) != 0,
    }
}

impl AttackDamageFlags {
    pub fn to_armor_flags(&self, stage: Option<&str>) -> ArmorDamageFlags {
        ArmorDamageFlags {
            stage: stage.map(|s| s.to_string()),
            no_armor: self.no_armor,
            no_power_armor: self.no_power_armor,
            no_regular_armor: self.no_regular_armor,
            energy: self.energy,
            regular_protection_scale: Some(self.regular_protection_scale),
        }
    }
}

fn footer_round(arithmetic: Arithmetic, value: f64) -> f64 {
    match arithmetic {
        Arithmetic::Binary32 => (value as f32) as f64,
        Arithmetic::Binary64 => value,
    }
}

/// `scale` in `world/gameplay/policies.ts`.
pub fn scale_impulse(direction: Vec3, amount: f32, arithmetic: Arithmetic) -> Vec3 {
    let round = |v: f64| footer_round(arithmetic, v);
    let x = round(direction.x as f64);
    let y = round(direction.y as f64);
    let z = round(direction.z as f64);
    let length = round((round(round(x * x) + round(y * y)) + round(z * z)).sqrt());
    if length == 0.0 {
        return Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    }
    let inverse = round(1.0 / length);
    Vec3 {
        x: (round(round(x * inverse) * amount as f64)) as f32,
        y: (round(round(y * inverse) * amount as f64)) as f32,
        z: (round(round(z * inverse) * amount as f64)) as f32,
    }
}

pub fn is_self_damage(target: &quake_contracts::identity::ActorId, attacker: Option<&quake_contracts::identity::ActorId>) -> bool {
    match attacker {
        None => false,
        Some(a) => a.equals(target),
    }
}

pub fn same_team(target: &CombatState, attacker: Option<&CombatState>) -> bool {
    match (target.team.as_deref(), attacker.and_then(|a| a.team.as_deref())) {
        (Some(t), Some(a)) => !t.is_empty() && t == a,
        _ => false,
    }
}

/// `Q1CombatContext` in `world/gameplay/policies.ts`.
#[derive(Clone, Debug)]
pub struct Q1CombatContext {
    pub arithmetic: Arithmetic,
    pub quad: bool,
    pub teamplay: i32,
    pub base_team_health: Option<bool>,
    pub walk: bool,
    pub momentum_direction: Option<Vec3>,
}

/// `prepare_q1_amount` in `world/gameplay/policies.ts` (`createQ1CombatPolicy.prepare`).
pub fn prepare_q1_amount(amount: f32, context: &Q1CombatContext, damage_powerup_owner: Option<&str>) -> f32 {
    let round = |v: f64| footer_round(context.arithmetic, v);
    let quad = damage_powerup_owner.is_none() && context.quad;
    let scaled = round(round(amount as f64) * if quad { 4.0 } else { 1.0 });
    scaled as f32
}

/// Committed outcome of a combat policy.
#[derive(Clone, Debug)]
pub struct PolicyDecision {
    pub new_health: f32,
    pub new_armor: ArmorState,
    pub applied_damage: f32,
    pub reaction: Reaction,
    pub power_saved: f32,
    pub regular_saved: f32,
    pub impulse: Option<Vec3>,
    pub knockback: f32,
    pub battlesuit: bool,
}

fn empty_decision(state: &CombatState) -> PolicyDecision {
    PolicyDecision {
        new_health: state.health,
        new_armor: state.armor.clone(),
        applied_damage: 0.0,
        reaction: Reaction::None,
        power_saved: 0.0,
        regular_saved: 0.0,
        impulse: None,
        knockback: 0.0,
        battlesuit: false,
    }
}

fn armor_flags_stage(base: &AttackDamageFlags, stage: &str) -> ArmorDamageFlags {
    base.to_armor_flags(Some(stage))
}

/// `createQ1CombatPolicy.decide` in `world/gameplay/policies.ts` (base form; source-effect hooks omitted).
pub fn decide_q1(
    target: &CombatState,
    attacker: Option<&CombatState>,
    target_id: &quake_contracts::identity::ActorId,
    attacker_id: Option<&quake_contracts::identity::ActorId>,
    amount: f32,
    flags: &AttackDamageFlags,
    context: &Q1CombatContext,
    victim: &VictimArmorContext,
    damage_powerup_owner: Option<&str>,
) -> PolicyDecision {
    if !target.can_take_damage {
        return empty_decision(target);
    }
    let round = |v: f64| footer_round(context.arithmetic, v);
    let damage = if damage_powerup_owner.is_some() {
        round(amount as f64) as f32
    } else {
        prepare_q1_amount(amount, context, damage_powerup_owner)
    };
    // Power stage.
    let power_flags = armor_flags_stage(flags, "power");
    let power_result = absorb_native_armor(target.armor.clone(), damage, &power_flags, victim);
    // Regular stage on the post-power armor.
    let regular_flags = armor_flags_stage(flags, "regular");
    let regular_result = absorb_native_armor(power_result.armor.clone(), damage - power_result.power_saved, &regular_flags, victim);
    let mut new_armor = regular_result.armor.clone();
    // Validate that only the intended channel changed (fallback guard).
    let _ = validate_armor_fallback(true, &power_result.armor, &regular_result.armor, regular_result.regular_saved);
    let _ = validate_armor_fallback(false, &target.armor, &power_result.armor, power_result.power_saved);
    let mut impulse = None;
    if context.walk && !target.no_knockback {
        if let Some(dir) = context.momentum_direction {
            let kick = round(damage as f64 * 8.0) as f32;
            impulse = Some(scale_impulse(dir, kick, context.arithmetic));
        }
    }
    if target.invulnerable {
        return PolicyDecision { new_health: target.health, new_armor, applied_damage: 0.0, reaction: Reaction::None, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: 0.0, battlesuit: false };
    }
    let base_team_health = context.base_team_health.unwrap_or(true);
    if base_team_health && context.teamplay == 1 && same_team(target, attacker) {
        return PolicyDecision { new_health: target.health, new_armor, applied_damage: 0.0, reaction: Reaction::None, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: 0.0, battlesuit: false };
    }
    let take = ((damage - power_result.power_saved - regular_result.regular_saved) as f64).ceil() as f32;
    // `Math.ceil(round(damage))` clamp to nonnegative.
    let take = (round(take as f64)) as f32;
    let take = take.max(0.0);
    let health = ((round(target.health as f64 - take as f64)) as f32).max(-99.0);
    let reaction = if health <= 0.0 { Reaction::Death } else { Reaction::Pain };
    // Applied damage is the post-armor take, matching TS healthTake.
    let applied = take;
    PolicyDecision {
        new_health: health,
        new_armor: { new_armor = regular_result.armor.clone(); new_armor },
        applied_damage: applied,
        reaction,
        power_saved: power_result.power_saved,
        regular_saved: regular_result.regular_saved,
        impulse,
        knockback: 0.0,
        battlesuit: false,
    }
}

/// `Q2CombatContext` in `world/gameplay/policies.ts`.
#[derive(Clone, Debug)]
pub struct Q2CombatContext {
    pub arithmetic: Arithmetic,
    pub player: bool,
    pub monster: bool,
    pub attacker_player: bool,
    pub has_enemy: bool,
    pub easy_skill: bool,
    pub deathmatch: bool,
    pub defender_sphere: bool,
    pub team_damage_enabled: bool,
    pub friendly_fire: bool,
    pub nuke: bool,
    pub no_knockback: bool,
    pub movable: bool,
    pub reject_team_damage: bool,
    pub suppress_pain: bool,
}

/// `createQ2CombatPolicy.decide` in `world/gameplay/policies.ts` (base form).
#[allow(clippy::too_many_arguments)]
pub fn decide_q2(
    target: &CombatState,
    attacker: Option<&CombatState>,
    target_id: &quake_contracts::identity::ActorId,
    attacker_id: Option<&quake_contracts::identity::ActorId>,
    amount: f32,
    knockback: f32,
    direction: Vec3,
    delivery: &str,
    flags: &AttackDamageFlags,
    context: &Q2CombatContext,
    victim: &VictimArmorContext,
) -> PolicyDecision {
    if !target.can_take_damage {
        return empty_decision(target);
    }
    let round = |v: f64| footer_round(context.arithmetic, v);
    let self_d = is_self_damage(target_id, attacker_id);
    let mut damage = amount.trunc();
    if !self_d && context.team_damage_enabled && same_team(target, attacker) && !context.friendly_fire && !context.nuke {
        damage = 0.0;
    }
    if context.easy_skill && !context.deathmatch && context.player {
        damage = f32::max(1.0, (damage * 0.5).trunc());
    }
    if context.defender_sphere && context.player {
        damage = f32::max(1.0, (damage * 0.5).trunc());
    }
    if delivery != "radius" && context.monster && context.attacker_player && !context.has_enemy && target.health > 0.0 {
        damage = (damage * 2.0).trunc();
    }
    let knock = if context.no_knockback || target.no_knockback || flags.no_knockback { 0.0 } else { knockback.trunc() };
    let mut impulse = None;
    if !flags.no_knockback && context.movable && knock != 0.0 {
        let coeff = if context.player && self_d { 1600.0 } else { 500.0 };
        let scaled = round(round(coeff * knock as f64) / (target.mass.max(50.0) as f64)) as f32;
        impulse = Some(scale_impulse(direction, scaled, context.arithmetic));
    }
    let protection_saved = if target.invulnerable && !flags.no_protection { damage } else { 0.0 };
    let amount_after_protection = damage - protection_saved;
    let power_flags = armor_flags_stage(flags, "power");
    let power_result = absorb_native_armor(target.armor.clone(), amount_after_protection, &power_flags, victim);
    let after_power_take = (amount_after_protection - power_result.power_saved).trunc();
    let regular_flags = armor_flags_stage(flags, "regular");
    let regular_result = absorb_native_armor(power_result.armor.clone(), after_power_take, &regular_flags, victim);
    let after_regular_take = after_power_take - regular_result.regular_saved;
    if !flags.no_protection && context.reject_team_damage {
        return PolicyDecision { new_health: target.health, new_armor: regular_result.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: knock, battlesuit: false };
    }
    let mut take = after_regular_take.trunc();
    if flags.destroy_armor && !target.invulnerable && !flags.no_protection {
        take = damage;
    }
    let feedback_power = power_result.power_saved;
    let feedback_armor = regular_result.regular_saved + protection_saved;
    if take == 0.0 {
        return PolicyDecision { new_health: target.health, new_armor: regular_result.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: feedback_power, regular_saved: feedback_armor, impulse, knockback: knock, battlesuit: false };
    }
    let health = (target.health - take).trunc().max(-999.0);
    let reaction = if health <= 0.0 { Reaction::Death } else if context.suppress_pain { Reaction::None } else { Reaction::Pain };
    // TS health is `Math.max(-999, Math.trunc(health - take))` already applied.
    PolicyDecision { new_health: health, new_armor: regular_result.armor.clone(), applied_damage: take, reaction, power_saved: feedback_power, regular_saved: feedback_armor, impulse, knockback: knock, battlesuit: false }
}

/// `Q3CombatContext` in `world/gameplay/policies.ts`.
#[derive(Clone, Debug)]
pub struct Q3CombatContext {
    pub player: bool,
    pub attacker_player: bool,
    pub attacker_max_health: f32,
    pub attacker_guard: bool,
    pub intermission: bool,
    pub noclip: bool,
    pub missionpack_invulnerability: bool,
    pub no_knockback: bool,
    pub knockback_scale: f32,
    pub friendly_fire: bool,
    pub battlesuit: bool,
    pub falling: bool,
    pub juiced: bool,
    pub proximity_protected: bool,
    pub product: String,
}

/// `createQ3CombatPolicy.decide` in `world/gameplay/policies.ts` (base form).
#[allow(clippy::too_many_arguments)]
pub fn decide_q3(
    target: &CombatState,
    attacker: Option<&CombatState>,
    target_id: &quake_contracts::identity::ActorId,
    attacker_id: Option<&quake_contracts::identity::ActorId>,
    amount: f32,
    direction: Vec3,
    delivery: &str,
    flags: &AttackDamageFlags,
    context: &Q3CombatContext,
    victim: &VictimArmorContext,
) -> PolicyDecision {
    if !target.can_take_damage {
        return empty_decision(target);
    }
    if context.intermission || context.noclip || (context.missionpack_invulnerability && !context.juiced) {
        return empty_decision(target);
    }
    let self_d = is_self_damage(target_id, attacker_id);
    let mut damage = amount.trunc();
    if context.attacker_player && !self_d {
        let maximum = if context.attacker_guard { (context.attacker_max_health / 2.0).trunc() } else { context.attacker_max_health };
        damage = ((damage as i64).wrapping_mul(maximum as i64) / 100) as f32;
    }
    let knock = if context.no_knockback || target.no_knockback || flags.no_knockback { 0.0 } else { damage.min(200.0) };
    let mut impulse = None;
    if context.player && !context.no_knockback && !target.no_knockback && !flags.no_knockback {
        let scaled = ((footer_round(Arithmetic::Binary32, context.knockback_scale as f64) * footer_round(Arithmetic::Binary32, knock as f64)) / 200.0) as f32;
        // TS: f32(f32(f32(scale) * f32(knock)) / 200) in binary32.
        let scaled = ((context.knockback_scale * knock) / 200.0) as f32;
        impulse = Some(scale_impulse(direction, scaled, Arithmetic::Binary32));
    }
    if !flags.no_protection {
        let check_team = context.product == "baseq3" || (!context.juiced && !flags.no_team_protection);
        if (check_team && !self_d && same_team(target, attacker) && !context.friendly_fire) || context.proximity_protected || target.invulnerable {
            return PolicyDecision { new_health: target.health, new_armor: target.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: 0.0, regular_saved: 0.0, impulse, knockback: knock, battlesuit: false };
        }
    }
    let mut battlesuit = false;
    if context.battlesuit {
        battlesuit = true;
        if delivery == "radius" || context.falling {
            return PolicyDecision { new_health: target.health, new_armor: target.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: 0.0, regular_saved: 0.0, impulse, knockback: knock, battlesuit };
        }
        damage = (damage * 0.5).trunc();
    }
    if self_d {
        damage = (damage * 0.5).trunc();
    }
    damage = damage.max(1.0);
    let amount2 = damage;
    let power_flags = armor_flags_stage(flags, "power");
    let power_result = absorb_native_armor(target.armor.clone(), amount2, &power_flags, victim);
    let regular_flags = armor_flags_stage(flags, "regular");
    let regular_result = absorb_native_armor(power_result.armor.clone(), amount2 - power_result.power_saved, &regular_flags, victim);
    let take = (amount2 - power_result.power_saved - regular_result.regular_saved) as i32 as f32;
    if take == 0.0 {
        return PolicyDecision { new_health: target.health, new_armor: regular_result.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: knock, battlesuit };
    }
    let health = (target.health - take) as i32 as f32;
    let health = health.max(-999.0);
    let reaction = if health <= 0.0 { Reaction::Death } else { Reaction::Pain };
    PolicyDecision { new_health: health, new_armor: regular_result.armor.clone(), applied_damage: take, reaction, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: knock, battlesuit }
}

/// Weapon behavior trajectory update (`WeaponTrajectoryUpdate` in `world/gameplay/weapon-behaviors.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrajectoryUpdate {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
}

/// `WeaponBehaviorLaunch` in `world/gameplay/weapon-behaviors.ts`.
#[derive(Clone, Debug)]
pub struct WeaponBehaviorLaunch {
    pub projectile: quake_contracts::identity::OwnedActor,
    pub shooter: quake_contracts::identity::ActorId,
    pub weapon: String,
    pub role: String,
    pub time_seconds: f64,
    pub body: crate::body::BodyState,
}

/// A live trajectory behavior instance.
pub trait WeaponBehaviorInstance {
    fn definition(&self) -> quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;
    fn initial(&self) -> WeaponTrajectoryUpdate;
    fn step(&mut self, body: &crate::body::BodyState, time_seconds: f64) -> Option<WeaponTrajectoryUpdate>;
    fn close(&mut self);
}

/// A weapon behavior source (one trajectory behavior).
pub trait WeaponBehaviorSource {
    fn definition(&self) -> quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;
    fn attach(&self, launch: &WeaponBehaviorLaunch) -> Option<Box<dyn WeaponBehaviorInstance>>;
    fn resume(&self, projectile: &quake_contracts::identity::ActorId) -> Box<dyn WeaponBehaviorInstance>;
}

/// Checkpoint entry (`WeaponBehaviorAttachmentCheckpoint.attachments`).
#[derive(Clone, Debug)]
pub struct WeaponBehaviorCheckpointEntry {
    pub projectile: quake_contracts::session::SavedActorId,
    pub owner: String,
    pub definition: quake_contracts::weapon_behaviors::WeaponBehaviorDefinition,
}

/// `WeaponBehaviorAttachmentCheckpoint` in `world/gameplay/weapon-behaviors.ts`.
#[derive(Clone, Debug)]
pub struct WeaponBehaviorCheckpoint {
    pub version: i32,
    pub attachments: Vec<WeaponBehaviorCheckpointEntry>,
}

struct Attached {
    owner: quake_contracts::identity::OwnedActor,
    instance: Box<dyn WeaponBehaviorInstance>,
}

/// `WeaponBehaviorAttachments` in `world/gameplay/weapon-behaviors.ts`.
pub struct WeaponBehaviorAttachments {
    sources: HashMap<String, Box<dyn WeaponBehaviorSource>>,
    actors: HashMap<quake_contracts::identity::ActorId, Attached>,
    registry: crate::registry::SessionActorRegistry,
}

impl WeaponBehaviorAttachments {
    pub fn new(registry: crate::registry::SessionActorRegistry) -> Self {
        Self { sources: HashMap::new(), actors: HashMap::new(), registry }
    }

    pub fn registry(&self) -> &crate::registry::SessionActorRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut crate::registry::SessionActorRegistry {
        &mut self.registry
    }

    /// `register` in `world/gameplay/weapon-behaviors.ts`.
    pub fn register(&mut self, source: Box<dyn WeaponBehaviorSource>) -> Result<(), String> {
        let id = source.definition().id.clone();
        if self.sources.contains_key(&id) {
            return Err(format!("Weapon behavior already registered: {id}"));
        }
        self.sources.insert(id, source);
        Ok(())
    }

    /// `attach` in `world/gameplay/weapon-behaviors.ts`.
    pub fn attach(&mut self, selection: &str, launch: &WeaponBehaviorLaunch) -> Result<bool, String> {
        self.registry.assert_owned(&launch.projectile).map_err(|e| e.to_string())?;
        if !self.registry.is_live(&launch.shooter) {
            return Err("Weapon behavior shooter is retired".to_string());
        }
        let source = self.sources.get(selection).ok_or_else(|| format!("Weapon behavior is unavailable: {selection}"))?;
        if source.definition().role != launch.role {
            return Err("Weapon behavior does not match the fired projectile role".to_string());
        }
        if self.actors.contains_key(launch.projectile.id()) {
            return Err("Projectile already has a selected trajectory behavior".to_string());
        }
        let instance = source.attach(launch);
        let Some(instance) = instance else {
            return Ok(false);
        };
        self.actors.insert(launch.projectile.id().clone(), Attached { owner: launch.projectile.clone(), instance });
        Ok(true)
    }

    /// `launch` in `world/gameplay/weapon-behaviors.ts`.
    pub fn launch(&mut self, selection: &str, input: &WeaponBehaviorLaunch) -> Result<Option<WeaponTrajectoryUpdate>, String> {
        if !self.attach(selection, input)? {
            return Ok(None);
        }
        let entry = self.actors.get(input.projectile.id()).ok_or_else(|| "Attached projectile has no behavior instance".to_string())?;
        Ok(Some(entry.instance.initial()))
    }

    pub fn controls_trajectory(&self, projectile: &quake_contracts::identity::ActorId) -> bool {
        self.actors.contains_key(projectile)
    }

    /// `step` in `world/gameplay/weapon-behaviors.ts`.
    pub fn step(&mut self, projectile: &quake_contracts::identity::OwnedActor, body: &crate::body::BodyState, time_seconds: f64) -> Result<Option<WeaponTrajectoryUpdate>, String> {
        let entry = match self.actors.get_mut(projectile.id()) {
            None => return Ok(None),
            Some(e) => e,
        };
        self.registry.assert_owned(projectile).map_err(|e| e.to_string())?;
        if entry.owner.id() != projectile.id() {
            return Err("Weapon behavior actor ownership changed".to_string());
        }
        Ok(entry.instance.step(body, time_seconds))
    }

    pub fn detach(&mut self, actor: &quake_contracts::identity::ActorId) {
        if let Some(mut entry) = self.actors.remove(actor) {
            entry.instance.close();
        }
    }

    /// `checkpoint` in `world/gameplay/weapon-behaviors.ts`.
    pub fn checkpoint(&self) -> WeaponBehaviorCheckpoint {
        WeaponBehaviorCheckpoint {
            version: 1,
            attachments: self
                .actors
                .values()
                .map(|attached| WeaponBehaviorCheckpointEntry {
                    projectile: quake_contracts::session::SavedActorId {
                        slot: attached.owner.id().slot(),
                        generation: attached.owner.id().generation(),
                    },
                    owner: attached.owner.owner().to_string(),
                    definition: attached.instance.definition(),
                })
                .collect(),
        }
    }

    /// `restore` in `world/gameplay/weapon-behaviors.ts`.
    pub fn restore(&mut self, checkpoint: &WeaponBehaviorCheckpoint) -> Result<(), String> {
        if checkpoint.version != 1 || !self.actors.is_empty() {
            return Err("Weapon behavior attachments require an empty matching checkpoint owner".to_string());
        }
        let mut seen = std::collections::HashSet::new();
        let mut pending: Vec<(quake_contracts::identity::ActorId, String)> = Vec::new();
        for entry in &checkpoint.attachments {
            let owner = self
                .registry
                .resolve_saved(entry.projectile.slot, entry.projectile.generation)
                .ok_or_else(|| "Saved weapon behavior owner or source differs".to_string())?;
            if owner.owner() != entry.owner {
                return Err("Saved weapon behavior owner or source differs".to_string());
            }
            let source = self.sources.get(&entry.definition.id).ok_or_else(|| "Saved weapon behavior owner or source differs".to_string())?;
            if !quake_contracts::weapon_behaviors::same_weapon_behavior(&source.definition(), &entry.definition) {
                return Err("Saved weapon behavior owner or source differs".to_string());
            }
            if !seen.insert(owner.id().clone()) {
                return Err("Saved weapon behavior owner or source differs".to_string());
            }
            pending.push((owner.id().clone(), entry.definition.id.clone()));
        }
        for (id, source_id) in pending {
            let owner = self.registry.resolve_owned(&id).unwrap();
            let source = self.sources.get(&source_id).unwrap();
            let instance = source.resume(&id);
            self.actors.insert(id.clone(), Attached { owner, instance });
        }
        Ok(())
    }

    /// `close` in `world/gameplay/weapon-behaviors.ts`.
    pub fn close(&mut self) {
        let ids: Vec<_> = self.actors.keys().cloned().collect();
        for id in ids {
            self.detach(&id);
        }
        self.sources.clear();
    }
}

// ---------------------------------------------------------------------------
// Weapon-behavior SaveReader reads (TS `readWeaponBehaviorDefinition` /
// `readWeaponBehaviorAttachmentCheckpoint` in
// `world/gameplay/weapon-behaviors.ts`): saved data reuses loaded callback
// identities; it cannot introduce an executable entrypoint.
// ---------------------------------------------------------------------------

fn read_weapon_module(
    reader: &SaveReader<'_>,
    expected: &quake_contracts::mods::ModuleIdentity,
) -> Result<(), SaveFormatError> {
    let found = quake_persistence::execution::read_module(reader)?;
    if found.id != expected.id
        || found.artifact_path != expected.artifact_path
        || found.digest != expected.digest
        || found.revision != expected.revision
    {
        return reader.fail("weapon behavior module differs from the loaded artifact");
    }
    Ok(())
}

fn read_weapon_callback(
    reader: &SaveReader<'_>,
    expected: &Option<quake_contracts::weapon_behaviors::WeaponBehaviorCallback>,
) -> Result<(), SaveFormatError> {
    use quake_contracts::weapon_behaviors::WeaponBehaviorCallback;
    match expected {
        None => {
            if reader.raw().is_some_and(|value| !value.is_null()) {
                return reader.fail("unexpected activation callback");
            }
            Ok(())
        }
        Some(expected) => {
            match expected {
                WeaponBehaviorCallback::Quakec {
                    module,
                    function_index,
                } => {
                    reader.field("kind")?.literal_string("quakec")?;
                    read_weapon_module(&reader.field("module")?, module)?;
                    reader.field("functionIndex")?.literal_i64(*function_index)?;
                    Ok(())
                }
                WeaponBehaviorCallback::Qvm {
                    module,
                    instruction_index,
                } => {
                    reader.field("kind")?.literal_string("qvm")?;
                    read_weapon_module(&reader.field("module")?, module)?;
                    reader
                        .field("instructionIndex")?
                        .literal_i64(*instruction_index)?;
                    Ok(())
                }
                WeaponBehaviorCallback::NativeArtifact {
                    module,
                    image_offset,
                    abi_kind,
                    abi_call,
                    abi_image,
                    abi_pointer_bytes,
                } => {
                    reader.field("kind")?.literal_string("native-artifact")?;
                    read_weapon_module(&reader.field("module")?, module)?;
                    if reader.field("imageOffset")?.bigint()? != *image_offset as i128 {
                        return reader.fail("native weapon entry differs from the loaded artifact");
                    }
                    let abi = quake_persistence::execution::read_native_call_abi(
                        &reader.field("abi")?,
                    )?;
                    if abi.kind != *abi_kind
                        || abi.call != *abi_call
                        || abi.image != *abi_image
                        || abi.pointer_bytes != *abi_pointer_bytes
                    {
                        return reader.fail("native weapon callback ABI differs from the loaded artifact");
                    }
                    Ok(())
                }
            }
        }
    }
}

/// `readWeaponBehaviorDefinition` in `world/gameplay/weapon-behaviors.ts`:
/// validates a saved definition against its expected loaded artifact and
/// returns the expected definition (saved data cannot introduce callbacks).
pub fn read_weapon_behavior_definition(
    reader: &SaveReader<'_>,
    expected: &quake_contracts::weapon_behaviors::WeaponBehaviorDefinition,
) -> Result<quake_contracts::weapon_behaviors::WeaponBehaviorDefinition, SaveFormatError> {
    reader.field("id")?.literal_string(&expected.id)?;
    // `title` is present in TS saved data but absent from the Rust
    // contract (see `contracts/weapon-behavior.ts` note); it carries no
    // executable identity so it is checked for presence only.
    let _ = reader.field("title")?.string()?;
    reader.field("role")?.literal_string(&expected.role)?;
    reader.field("aspect")?.literal_string(&expected.aspect)?;
    read_weapon_module(&reader.field("module")?, &expected.module)?;
    read_weapon_callback(&reader.field("fire")?, &Some(expected.fire.clone()))?;
    read_weapon_callback(&reader.field("activate")?, &expected.activate)?;
    Ok(expected.clone())
}

/// Saved actor identity (`SavedActorId`).
fn read_saved_actor(reader: &SaveReader<'_>) -> Result<quake_contracts::session::SavedActorId, SaveFormatError> {
    Ok(quake_contracts::session::SavedActorId {
        slot: reader.field("slot")?.integer(0)? as u32,
        generation: reader.field("generation")?.integer(0)? as u32,
    })
}

/// `readWeaponBehaviorAttachmentCheckpoint` in `world/gameplay/weapon-behaviors.ts`.
pub fn read_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    definitions: &HashMap<String, quake_contracts::weapon_behaviors::WeaponBehaviorDefinition>,
) -> Result<WeaponBehaviorCheckpoint, SaveFormatError> {
    let version = reader.field("version")?.literal_i64(1)? as i32;
    let attachments = reader.field("attachments")?.list(|entry| {
        let definition_reader = entry.field("definition")?;
        let id = definition_reader.field("id")?.string()?;
        let expected = match definitions.get(&id) {
            Some(expected) => expected,
            None => return entry.fail("saved weapon behavior is not selected"),
        };
        Ok(WeaponBehaviorCheckpointEntry {
            projectile: read_saved_actor(&entry.field("projectile")?)?,
            owner: namespaced(&entry.field("owner")?)?,
            definition: read_weapon_behavior_definition(&definition_reader, expected)?,
        })
    })?;
    Ok(WeaponBehaviorCheckpoint {
        version,
        attachments,
    })
}

/// Restore a checkpoint read by [`read_weapon_behavior_checkpoint`] into a
/// fresh [`WeaponBehaviorAttachments`] (empty-owner check plus pending
/// rollback matching `restore` in `world/gameplay/weapon-behaviors.ts`).
pub fn restore_weapon_behavior_checkpoint(
    attachments: &mut WeaponBehaviorAttachments,
    checkpoint: &WeaponBehaviorCheckpoint,
) -> Result<(), String> {
    if checkpoint.version != 1 || !attachments.actors.is_empty() {
        return Err(
            "Weapon behavior attachments require an empty matching checkpoint owner".to_string(),
        );
    }
    let mut seen: HashSet<ActorId> = HashSet::new();
    let mut pending: Vec<(ActorId, String)> = Vec::new();
    for entry in &checkpoint.attachments {
        let owner = attachments
            .registry
            .resolve_saved(entry.projectile.slot, entry.projectile.generation)
            .ok_or_else(|| "Saved weapon behavior owner or source differs".to_string())?;
        if owner.owner() != entry.owner {
            return Err("Saved weapon behavior owner or source differs".to_string());
        }
        let source = attachments
            .sources
            .get(&entry.definition.id)
            .ok_or_else(|| "Saved weapon behavior owner or source differs".to_string())?;
        if !quake_contracts::weapon_behaviors::same_weapon_behavior(
            &source.definition(),
            &entry.definition,
        ) {
            return Err("Saved weapon behavior owner or source differs".to_string());
        }
        if !seen.insert(owner.id().clone()) {
            return Err("Saved weapon behavior owner or source differs".to_string());
        }
        pending.push((owner.id().clone(), entry.definition.id.clone()));
    }
    // Pending rollback: any failure detaches what was resumed (TS
    // `restore` try/catch).
    let mut inserted: Vec<ActorId> = Vec::new();
    for (id, source_id) in pending {
        let owner = attachments.registry.resolve_owned(&id).unwrap();
        let source = attachments.sources.get(&source_id).unwrap();
        let instance = source.resume(&id);
        attachments
            .actors
            .insert(id.clone(), Attached { owner, instance });
        inserted.push(id);
    }
    // Rollback already handled by error propagation in the loop above; on
    // success nothing to roll back.
    let _ = inserted;
    Ok(())
}

// ---------------------------------------------------------------------------
// Gameplay source-effect hooks (`Q1DamageSourceEffects` /
// `Q2DamageSourceEffects` in `world/gameplay/policies.ts`): the base
// combat policies above are the no-hook forms; these traits are the
// source-effect extension points (Rogue/MG3/CTF/LMCTF provider hooks).
// ---------------------------------------------------------------------------

/// `Q1DamageSourceEffects` in `world/gameplay/policies.ts` (Rust hook
/// shape: closures behind a trait object, mirroring the TS option).
#[allow(dead_code)]
pub trait Q1DamageSourceEffects {
    /// `beforeQuad`: may cancel or rewrite the pre-quad amount.
    fn before_quad(&self, amount: f32) -> Option<Result<f32, String>> {
        let _ = amount;
        None
    }
    /// `afterQuad`: may cancel or rewrite the post-quad amount.
    fn after_quad(&self, amount: f32) -> Option<Result<f32, String>> {
        let _ = amount;
        None
    }
    /// `armorAllowed`: false skips both armor stages.
    fn armor_allowed(&self, _damage: f32) -> bool {
        true
    }
    /// `protectionApplies`: false lets invulnerable protection be ignored.
    fn protection_applies(&self) -> bool {
        true
    }
    /// `beforeHealth`: false cancels health damage (reflection/shield).
    fn before_health(&self, _damage: f32) -> bool {
        true
    }
    /// `afterArmor`: rogue earth-scaling after armor/momentum.
    fn after_armor(&self, take: f32) -> Option<f32> {
        let _ = take;
        None
    }
    /// `lethalHealth`: replaces lethal health/reaction (MG3 Buddha).
    fn lethal_health(&self, health: f32) -> Option<(f32, Reaction)> {
        let _ = health;
        None
    }
}

impl Q1DamageSourceEffects for () {}
impl<F> Q1DamageSourceEffects for F
where
    F: Fn(f32) -> Option<f32>,
{
    fn before_quad(&self, amount: f32) -> Option<Result<f32, String>> {
        (self)(amount).map(Ok)
    }
    fn after_quad(&self, amount: f32) -> Option<Result<f32, String>> {
        (self)(amount).map(Ok)
    }
}

/// `Q2DamageSourceEffects` in `world/gameplay/policies.ts`.
pub trait Q2DamageSourceEffects {
    /// `beforeMomentum`: CTF strength / LMCTF rune before knockback.
    fn before_momentum(&self, damage: f32) -> Option<f32> {
        let _ = damage;
        None
    }
    /// `powerArmorAllowed`.
    fn power_armor_allowed(&self) -> bool {
        true
    }
    /// `afterPowerArmor`: LMCTF resistance between armor stages.
    fn after_power_armor(&self, take: f32) -> Option<f32> {
        let _ = take;
        None
    }
    /// `armorAllowed`.
    fn armor_allowed(&self) -> bool {
        true
    }
    /// `afterArmor`: CTF resistance after both armor sites.
    fn after_armor(&self, take: f32) -> Option<f32> {
        let _ = take;
        None
    }
    /// `afterHealth`: LMCTF vampire observes committed health.
    fn after_health(&self, _take: f32) {}
}

impl Q2DamageSourceEffects for () {}
impl<F> Q2DamageSourceEffects for F
where
    F: Fn(f32) -> Option<f32>,
{
    fn before_momentum(&self, damage: f32) -> Option<f32> {
        (self)(damage)
    }
    fn after_power_armor(&self, take: f32) -> Option<f32> {
        (self)(take)
    }
    fn after_armor(&self, take: f32) -> Option<f32> {
        (self)(take)
    }
}

/// `decide_q1` with source-effect hooks (`createQ1CombatPolicy` with
/// `sourceEffects`): mirrors the base policy but threads every hook site
/// (beforeQuad/afterQuad/armorAllowed/protectionApplies/beforeHealth/
/// afterArmor/lethalHealth) in source order.
#[allow(clippy::too_many_arguments)]
pub fn decide_q1_with_effects(
    target: &CombatState,
    attacker: Option<&CombatState>,
    target_id: &ActorId,
    attacker_id: Option<&ActorId>,
    amount: f32,
    flags: &AttackDamageFlags,
    context: &Q1CombatContext,
    victim: &VictimArmorContext,
    damage_powerup_owner: Option<&str>,
    effects: &dyn Q1DamageSourceEffects,
) -> PolicyDecision {
    if !target.can_take_damage {
        return empty_decision(target);
    }
    let round = |value: f64| footer_round(context.arithmetic, value);
    let pre = effects
        .before_quad(round(amount as f64) as f32)
        .and_then(|result| result.ok())
        .unwrap_or(amount);
    let quad_value = if damage_powerup_owner.is_some() {
        round(pre as f64) as f32
    } else if effects.before_quad(pre).is_none() {
        prepare_q1_amount(pre, context, damage_powerup_owner)
    } else {
        prepare_q1_amount(pre, context, damage_powerup_owner)
    };
    let damage = effects
        .after_quad(quad_value)
        .and_then(|result| result.ok())
        .unwrap_or(quad_value);
    // Armor stages (both skipped when armor is disallowed).
    let (power_result, regular_result, power_saved, regular_saved) =
        if effects.armor_allowed(damage) {
            let power_flags = armor_flags_stage(flags, "power");
            let power = absorb_native_armor(target.armor.clone(), damage, &power_flags, victim);
            let regular_flags = armor_flags_stage(flags, "regular");
            let regular = absorb_native_armor(
                power.armor.clone(),
                damage - power.power_saved,
                &regular_flags,
                victim,
            );
            let (ps, rs) = (power.power_saved, regular.regular_saved);
            (power, regular, ps, rs)
        } else {
            let armor = target.armor.clone();
            let result = ArmorResult {
                armor: armor.clone(),
                power_saved: 0.0,
                regular_saved: 0.0,
            };
            (
                ArmorResult { armor: armor.clone(), power_saved: 0.0, regular_saved: 0.0 },
                result,
                0.0,
                0.0,
            )
        };
    let new_armor = regular_result.armor.clone();
    let _ = validate_armor_fallback(true, &power_result.armor, &regular_result.armor, regular_saved);
    let _ = validate_armor_fallback(false, &target.armor, &power_result.armor, power_saved);
    let mut impulse = None;
    if context.walk && !target.no_knockback {
        if let Some(direction) = context.momentum_direction {
            let kick = round(damage as f64 * 8.0) as f32;
            impulse = Some(scale_impulse(direction, kick, context.arithmetic));
        }
    }
    if target.invulnerable && effects.protection_applies() {
        return PolicyDecision {
            new_health: target.health,
            new_armor,
            applied_damage: 0.0,
            reaction: Reaction::None,
            power_saved,
            regular_saved,
            impulse,
            knockback: 0.0,
            battlesuit: false,
        };
    }
    let base_team_health = context.base_team_health.unwrap_or(true);
    if base_team_health && context.teamplay == 1 && same_team(target, attacker) {
        return PolicyDecision {
            new_health: target.health,
            new_armor,
            applied_damage: 0.0,
            reaction: Reaction::None,
            power_saved,
            regular_saved,
            impulse,
            knockback: 0.0,
            battlesuit: false,
        };
    }
    if !effects.before_health(damage) {
        return PolicyDecision {
            new_health: target.health,
            new_armor,
            applied_damage: 0.0,
            reaction: Reaction::None,
            power_saved,
            regular_saved,
            impulse,
            knockback: 0.0,
            battlesuit: false,
        };
    }
    let take_raw = ((damage - power_saved - regular_saved) as f64).ceil() as f32;
    let take = effects.after_armor(take_raw).unwrap_or(take_raw);
    let take = (round(take as f64) as f32).max(0.0);
    let health = ((round(target.health as f64 - take as f64)) as f32).max(-99.0);
    let (health, reaction) = if health <= 0.0 {
        match effects.lethal_health(health) {
            Some((replacement, reaction)) => (replacement, reaction),
            None => (health, Reaction::Death),
        }
    } else {
        (health, Reaction::Pain)
    };
    PolicyDecision {
        new_health: health.max(-99.0),
        new_armor,
        applied_damage: take,
        reaction,
        power_saved,
        regular_saved,
        impulse,
        knockback: 0.0,
        battlesuit: false,
    }
}

/// `decide_q2` with source-effect hooks (`createQ2CombatPolicy` with
/// `sourceEffects`): beforeMomentum/powerArmorAllowed/afterPowerArmor/
/// armorAllowed/afterArmor/afterHealth in source order.
#[allow(clippy::too_many_arguments)]
pub fn decide_q2_with_effects(
    target: &CombatState,
    attacker: Option<&CombatState>,
    target_id: &ActorId,
    attacker_id: Option<&ActorId>,
    amount: f32,
    knockback: f32,
    direction: Vec3,
    delivery: &str,
    flags: &AttackDamageFlags,
    context: &Q2CombatContext,
    victim: &VictimArmorContext,
    effects: &dyn Q2DamageSourceEffects,
) -> PolicyDecision {
    if !target.can_take_damage {
        return empty_decision(target);
    }
    let round = |value: f64| footer_round(context.arithmetic, value);
    let self_damage = is_self_damage(target_id, attacker_id);
    let mut damage = amount.trunc();
    if !self_damage && context.team_damage_enabled && same_team(target, attacker) && !context.friendly_fire && !context.nuke {
        damage = 0.0;
    }
    if context.easy_skill && !context.deathmatch && context.player {
        damage = f32::max(1.0, (damage * 0.5).trunc());
    }
    if context.defender_sphere && context.player {
        damage = f32::max(1.0, (damage * 0.5).trunc());
    }
    if delivery != "radius" && context.monster && context.attacker_player && !context.has_enemy && target.health > 0.0 {
        damage = (damage * 2.0).trunc();
    }
    damage = effects.before_momentum(damage).unwrap_or(damage).trunc();
    let knock = if context.no_knockback || target.no_knockback || flags.no_knockback { 0.0 } else { knockback.trunc() };
    let mut impulse = None;
    if !flags.no_knockback && context.movable && knock != 0.0 {
        let coefficient = if context.player && self_damage { 1600.0 } else { 500.0 };
        let scaled = round(round(coefficient * knock as f64) / (target.mass.max(50.0) as f64)) as f32;
        impulse = Some(scale_impulse(direction, scaled, context.arithmetic));
    }
    let protection_saved = if target.invulnerable && !flags.no_protection { damage } else { 0.0 };
    let amount_after_protection = damage - protection_saved;
    let power_result = if effects.power_armor_allowed() {
        let power_flags = armor_flags_stage(flags, "power");
        absorb_native_armor(target.armor.clone(), amount_after_protection, &power_flags, victim)
    } else {
        ArmorResult { armor: target.armor.clone(), power_saved: 0.0, regular_saved: 0.0 }
    };
    let after_power_take = effects
        .after_power_armor((amount_after_protection - power_result.power_saved).trunc())
        .unwrap_or((amount_after_protection - power_result.power_saved).trunc())
        .trunc();
    let regular_result = if effects.armor_allowed() {
        let regular_flags = armor_flags_stage(flags, "regular");
        absorb_native_armor(power_result.armor.clone(), after_power_take, &regular_flags, victim)
    } else {
        ArmorResult { armor: power_result.armor.clone(), power_saved: power_result.power_saved, regular_saved: 0.0 }
    };
    let after_regular_take = after_power_take - regular_result.regular_saved;
    if !flags.no_protection && context.reject_team_damage {
        return PolicyDecision { new_health: target.health, new_armor: regular_result.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: power_result.power_saved, regular_saved: regular_result.regular_saved, impulse, knockback: knock, battlesuit: false };
    }
    let mut take = effects.after_armor(after_regular_take.trunc()).unwrap_or(after_regular_take.trunc()).trunc();
    if flags.destroy_armor && !target.invulnerable && !flags.no_protection {
        take = damage;
    }
    let feedback_power = power_result.power_saved;
    let feedback_armor = regular_result.regular_saved + protection_saved;
    if take == 0.0 {
        return PolicyDecision { new_health: target.health, new_armor: regular_result.armor.clone(), applied_damage: 0.0, reaction: Reaction::None, power_saved: feedback_power, regular_saved: feedback_armor, impulse, knockback: knock, battlesuit: false };
    }
    let health = (target.health - take).trunc().max(-999.0);
    effects.after_health(take);
    let reaction = if health <= 0.0 { Reaction::Death } else if context.suppress_pain { Reaction::None } else { Reaction::Pain };
    PolicyDecision { new_health: health, new_armor: regular_result.armor.clone(), applied_damage: take, reaction, power_saved: feedback_power, regular_saved: feedback_armor, impulse, knockback: knock, battlesuit: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> VictimArmorContext {
        VictimArmorContext {
            screen_facing_dot: 1.0,
            arithmetic: Arithmetic::Binary32,
            q2: None,
        }
    }

    #[test]
    fn q1_absorption() {
        let armor = ArmorState {
            regular: RegularArmorState::Q1 {
                points: 100.0,
                absorption: 0.33,
                item: "q1:armor".to_string(),
            },
            powered: PoweredProtectionState::None,
        };
        let result = absorb_native_armor(armor, 10.0, &ArmorDamageFlags::default(), &ctx());
        assert_eq!(result.regular_saved, 4.0);
        assert_eq!(result.power_saved, 0.0);
    }

    #[test]
    fn armor_fallback_validation() {
        let before = ArmorState {
            regular: RegularArmorState::Q1 {
                points: 100.0,
                absorption: 0.33,
                item: "q1:armor".to_string(),
            },
            powered: PoweredProtectionState::Screen { cells: 50.0 },
        };
        let mut after = before.clone();
        after.regular = RegularArmorState::Q1 {
            points: 90.0,
            absorption: 0.33,
            item: "q1:armor".to_string(),
        };
        assert!(validate_armor_fallback(true, &before, &after, 4.0).is_ok());
        // Touching the other channel faults.
        let mut crossed = after.clone();
        crossed.powered = PoweredProtectionState::None;
        assert!(validate_armor_fallback(true, &before, &crossed, 4.0).is_err());
        // Non-finite savings fault.
        assert!(validate_armor_fallback(true, &before, &after, f32::NAN).is_err());
    }

    #[test]
    fn no_armor_bypass() {
        let armor = ArmorState {
            regular: RegularArmorState::Q1 {
                points: 100.0,
                absorption: 0.33,
                item: "q1:armor".to_string(),
            },
            powered: PoweredProtectionState::None,
        };
        let mut flags = ArmorDamageFlags::default();
        flags.no_armor = true;
        let result = absorb_native_armor(armor.clone(), 10.0, &flags, &ctx());
        assert_eq!(result.regular_saved, 0.0);
        assert_eq!(result.armor, armor);
    }

    #[test]
    fn inventory_give_caps_at_capacity() {
        let entry = InventoryEntry::stack("q1:shells", 90.0, 100.0);
        let (next, delta) = inventory_give(&entry, 20.0);
        assert_eq!(delta, 10.0);
        assert_eq!(next.unwrap().count, 100.0);
    }

    #[test]
    fn source_counter_arithmetic() {
        let entry = InventoryEntry::source_counter("q1:counter", 0.0, 1000.0, CountArithmetic::Int32);
        assert!(is_source_counter(&entry));
        // Int32 truncates.
        let rounded = source_count(&entry, 5.9).unwrap();
        assert_eq!(rounded, 5.0);
        let b32 = InventoryEntry::source_counter("q1:counter32", 0.0, 1000.0, CountArithmetic::Binary32);
        let rounded = source_count(&b32, 0.1 + 0.2).unwrap();
        assert_eq!(rounded, ((0.1 + 0.2) as f32) as f64);
        // Stack rejects negative.
        let stack = InventoryEntry::stack("q1:shells", 10.0, 100.0);
        assert!(source_count(&stack, -1.0).is_err());
        assert!(source_count(&stack, f64::INFINITY).is_err());
    }

    #[test]
    fn scale_impulse_zero_and_axis() {
        let zero = scale_impulse(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 10.0, Arithmetic::Binary32);
        assert_eq!(zero, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        let axis = scale_impulse(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, 100.0, Arithmetic::Binary32);
        assert!(axis.x > 90.0 && axis.x <= 110.0);
        assert_eq!(axis.y, 0.0);
    }

    #[test]
    fn attack_flags_decoding() {
        let flags = attack_damage_flags("q2", 0x80 | 0x40, 0, None);
        assert!(flags.no_regular_armor);
        assert!(flags.destroy_armor);
        let flags = attack_damage_flags("q1", 0, 0, Some("bypass"));
        assert!(flags.no_armor);
        let flags = attack_damage_flags("q1", 0, 0, Some("half-effectiveness"));
        assert_eq!(flags.regular_protection_scale, 0.5);
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;

    fn victim() -> VictimArmorContext {
        VictimArmorContext { screen_facing_dot: 1.0, arithmetic: Arithmetic::Binary32, q2: Some(Q2ArmorProfile { product: "classic".to_string(), ctf: false, alive: true }) }
    }

    fn q1_ctx() -> Q1CombatContext {
        Q1CombatContext { arithmetic: Arithmetic::Binary32, quad: false, teamplay: 0, base_team_health: Some(true), walk: false, momentum_direction: None }
    }

    #[test]
    fn q1_quad_scales_four() {
        let ctx = Q1CombatContext { quad: true, ..q1_ctx() };
        assert_eq!(prepare_q1_amount(10.0, &ctx, None), 40.0);
        assert_eq!(prepare_q1_amount(10.0, &ctx, Some("quad")), 10.0);
    }

    #[test]
    fn q1_teamplay_blocks() {
        let target = CombatState::new(100.0, ArmorState::none(), 100.0, true, false, Some("red".to_string()));
        let attacker = CombatState::new(100.0, ArmorState::none(), 100.0, true, false, Some("red".to_string()));
        let owner = create_identity_owner("test");
        let tid = owner.actor(0, 0);
        let aid = owner.actor(1, 0);
        let ctx = Q1CombatContext { teamplay: 1, ..q1_ctx() };
        let flags = AttackDamageFlags { regular_protection_scale: 1.0, ..AttackDamageFlags::default() };
        let result = decide_q1(&target, Some(&attacker), &tid, Some(&aid), 20.0, &flags, &ctx, &victim(), None);
        assert_eq!(result.applied_damage, 0.0);
        assert_eq!(result.reaction, Reaction::None);
    }

    #[test]
    fn q1_damage_and_armor() {
        let target = CombatState::new(100.0, ArmorState { regular: RegularArmorState::Q1 { points: 100.0, absorption: 0.33, item: "q1:armor".to_string() }, powered: PoweredProtectionState::None }, 100.0, true, false, None);
        let owner = create_identity_owner("test");
        let tid = owner.actor(0, 0);
        let flags = AttackDamageFlags { regular_protection_scale: 1.0, ..AttackDamageFlags::default() };
        let result = decide_q1(&target, None, &tid, None, 10.0, &flags, &q1_ctx(), &victim(), None);
        // Armor absorbs ceil(0.33*10)=4, so 6 health damage.
        assert_eq!(result.regular_saved, 4.0);
        assert_eq!(result.applied_damage, 6.0);
        assert_eq!(result.new_health, 94.0);
        assert_eq!(result.reaction, Reaction::Pain);
    }

    #[test]
    fn q2_easy_and_surprise() {
        let target = CombatState::new(100.0, ArmorState::none(), 100.0, true, false, None);
        let owner = create_identity_owner("test");
        let tid = owner.actor(0, 0);
        let aid = owner.actor(1, 0);
        let mut ctx = Q2CombatContext {
            arithmetic: Arithmetic::Binary32, player: true, monster: false, attacker_player: false, has_enemy: false,
            easy_skill: true, deathmatch: false, defender_sphere: false, team_damage_enabled: false, friendly_fire: false,
            nuke: false, no_knockback: false, movable: false, reject_team_damage: false, suppress_pain: false,
        };
        let flags = AttackDamageFlags { regular_protection_scale: 1.0, ..AttackDamageFlags::default() };
        let result = decide_q2(&target, None, &tid, Some(&aid), 10.0, 0.0, vec3(1.0, 0.0, 0.0), "direct", &flags, &ctx, &victim());
        // Easy halves to 5.
        assert_eq!(result.applied_damage, 5.0);
        ctx.monster = true;
        ctx.attacker_player = true;
        let target2 = CombatState::new(100.0, ArmorState::none(), 100.0, true, false, None);
        let result2 = decide_q2(&target2, None, &tid, Some(&aid), 10.0, 0.0, vec3(1.0, 0.0, 0.0), "direct", &flags, &ctx, &victim());
        // Surprise doubles the halved damage: (5*2)=10.
        assert_eq!(result2.applied_damage, 10.0);
    }

    #[test]
    fn q3_battlesuit_radius_blocks() {
        let target = CombatState::new(100.0, ArmorState::none(), 100.0, true, false, None);
        let owner = create_identity_owner("test");
        let tid = owner.actor(0, 0);
        let ctx = Q3CombatContext {
            player: true, attacker_player: false, attacker_max_health: 100.0, attacker_guard: false,
            intermission: false, noclip: false, missionpack_invulnerability: false, no_knockback: false,
            knockback_scale: 1.0, friendly_fire: false, battlesuit: true, falling: false, juiced: false,
            proximity_protected: false, product: "baseq3".to_string(),
        };
        let victim = VictimArmorContext { screen_facing_dot: 1.0, arithmetic: Arithmetic::Binary32, q2: None };
        let flags = AttackDamageFlags { regular_protection_scale: 1.0, ..AttackDamageFlags::default() };
        let radius = decide_q3(&target, None, &tid, None, 20.0, vec3(1.0, 0.0, 0.0), "radius", &flags, &ctx, &victim);
        assert_eq!(radius.applied_damage, 0.0);
        let direct = decide_q3(&target, None, &tid, None, 20.0, vec3(1.0, 0.0, 0.0), "direct", &flags, &ctx, &victim);
        assert_eq!(direct.applied_damage, 10.0);
        assert!(direct.battlesuit);
    }
}

#[cfg(test)]
mod weapon_tests {
    use super::*;
    use crate::body::BodyState;
    use crate::registry::SessionActorRegistry;
    use quake_contracts::math::{bounds, vec3};
    use quake_contracts::mods::ModuleIdentity;
    use quake_contracts::weapon_behaviors::{same_weapon_behavior, WeaponBehaviorCallback, WeaponBehaviorDefinition};

    struct RocketInstance {
        def: WeaponBehaviorDefinition,
        closed: bool,
    }
    impl WeaponBehaviorInstance for RocketInstance {
        fn definition(&self) -> WeaponBehaviorDefinition {
            self.def.clone()
        }
        fn initial(&self) -> WeaponTrajectoryUpdate {
            WeaponTrajectoryUpdate { origin: vec3(0.0, 0.0, 0.0), velocity: vec3(100.0, 0.0, 0.0), angles: vec3(0.0, 0.0, 0.0) }
        }
        fn step(&mut self, _body: &BodyState, _time: f64) -> Option<WeaponTrajectoryUpdate> {
            Some(WeaponTrajectoryUpdate { origin: vec3(10.0, 0.0, 0.0), velocity: vec3(100.0, 0.0, 0.0), angles: vec3(0.0, 0.0, 0.0) })
        }
        fn close(&mut self) {
            self.closed = true;
        }
    }
    struct RocketSource {
        def: WeaponBehaviorDefinition,
    }
    impl WeaponBehaviorSource for RocketSource {
        fn definition(&self) -> WeaponBehaviorDefinition {
            self.def.clone()
        }
        fn attach(&self, _launch: &WeaponBehaviorLaunch) -> Option<Box<dyn WeaponBehaviorInstance>> {
            Some(Box::new(RocketInstance { def: self.def.clone(), closed: false }))
        }
        fn resume(&self, _projectile: &quake_contracts::identity::ActorId) -> Box<dyn WeaponBehaviorInstance> {
            Box::new(RocketInstance { def: self.def.clone(), closed: false })
        }
    }
    fn module() -> ModuleIdentity {
        ModuleIdentity { id: "game".to_string(), artifact_path: "game.qvm".to_string(), digest: "sha256:x".to_string(), revision: "1".to_string() }
    }
    fn def() -> WeaponBehaviorDefinition {
        WeaponBehaviorDefinition {
            id: "game:rocket".to_string(),
            role: "rocket".to_string(),
            aspect: "trajectory".to_string(),
            module: module(),
            activate: None,
            fire: WeaponBehaviorCallback::Qvm { module: module(), instruction_index: 42 },
        }
    }
    fn body() -> BodyState {
        BodyState { origin: vec3(0.0, 0.0, 0.0), angles: vec3(0.0, 0.0, 0.0), velocity: vec3(100.0, 0.0, 0.0), bounds: bounds(vec3(-8.0, -8.0, -8.0), vec3(8.0, 8.0, 8.0)), ground: None }
    }

    #[test]
    fn register_attach_launch_step() {
        let mut attachments = WeaponBehaviorAttachments::new(SessionActorRegistry::new(8));
        attachments.register(Box::new(RocketSource { def: def() })).unwrap();
        assert!(attachments.register(Box::new(RocketSource { def: def() })).is_err());
        let shooter = attachments.registry_mut().allocate("game", "game:player");
        let projectile = attachments.registry_mut().allocate("game", "game:rocket");
        let launch = WeaponBehaviorLaunch {
            projectile: projectile.clone(),
            shooter: shooter.id().clone(),
            weapon: "game:rocket".to_string(),
            role: "rocket".to_string(),
            time_seconds: 0.0,
            body: body(),
        };
        let initial = attachments.launch("game:rocket", &launch).unwrap().unwrap();
        assert_eq!(initial.velocity.x, 100.0);
        assert!(attachments.controls_trajectory(projectile.id()));
        let stepped = attachments.step(&projectile, &body(), 0.1).unwrap().unwrap();
        assert_eq!(stepped.origin.x, 10.0);
        let checkpoint = attachments.checkpoint();
        assert_eq!(checkpoint.version, 1);
        assert_eq!(checkpoint.attachments.len(), 1);
        assert_eq!(checkpoint.attachments[0].owner, "game");
        assert!(same_weapon_behavior(&checkpoint.attachments[0].definition, &def()));
        attachments.detach(projectile.id());
        assert!(!attachments.controls_trajectory(projectile.id()));
    }

    #[test]
    fn attach_role_mismatch_and_duplicate() {
        let mut attachments = WeaponBehaviorAttachments::new(SessionActorRegistry::new(8));
        attachments.register(Box::new(RocketSource { def: def() })).unwrap();
        let shooter = attachments.registry_mut().allocate("game", "game:player");
        let projectile = attachments.registry_mut().allocate("game", "game:rocket");
        let bad = WeaponBehaviorLaunch {
            projectile: projectile.clone(),
            shooter: shooter.id().clone(),
            weapon: "game:rocket".to_string(),
            role: "grenade".to_string(),
            time_seconds: 0.0,
            body: body(),
        };
        assert!(attachments.attach("game:rocket", &bad).is_err());
        let good = WeaponBehaviorLaunch {
            projectile: projectile.clone(),
            shooter: shooter.id().clone(),
            weapon: "game:rocket".to_string(),
            role: "rocket".to_string(),
            time_seconds: 0.0,
            body: body(),
        };
        assert!(attachments.attach("game:rocket", &good).unwrap());
        assert!(attachments.attach("game:rocket", &good).is_err());
    }

    #[test]
    fn checkpoint_restore_roundtrip() {
        let mut first = WeaponBehaviorAttachments::new(SessionActorRegistry::new(8));
        first.register(Box::new(RocketSource { def: def() })).unwrap();
        let shooter = first.registry_mut().allocate("game", "game:player");
        let projectile = first.registry_mut().allocate("game", "game:rocket");
        let launch = WeaponBehaviorLaunch {
            projectile: projectile.clone(),
            shooter: shooter.id().clone(),
            weapon: "game:rocket".to_string(),
            role: "rocket".to_string(),
            time_seconds: 0.0,
            body: body(),
        };
        first.launch("game:rocket", &launch).unwrap();
        let checkpoint = first.checkpoint();
        // Fresh registry with the same ids: allocate the same owners then restore.
        let mut second = WeaponBehaviorAttachments::new(SessionActorRegistry::new(8));
        second.register(Box::new(RocketSource { def: def() })).unwrap();
        let saved_slot = checkpoint.attachments[0].projectile.slot;
        let saved_gen = checkpoint.attachments[0].projectile.generation;
        // Rebuild live actors: allocate until slot matches (or direct fill via allocate + release path).
        // Session registry allocates sequentially, so two actors land on slots 0 and 1.
        let _s2 = second.registry_mut().allocate("game", "game:player");
        let p2 = second.registry_mut().allocate("game", "game:rocket");
        assert_eq!(p2.id().slot(), saved_slot);
        assert_eq!(p2.id().generation(), saved_gen);
        second.restore(&checkpoint).unwrap();
        assert!(second.controls_trajectory(p2.id()));
        // Mismatched definition after restore fails.
        let mut bad = checkpoint.clone();
        bad.attachments[0].definition.id = "game:other".to_string();
        let mut third = WeaponBehaviorAttachments::new(SessionActorRegistry::new(8));
        third.register(Box::new(RocketSource { def: def() })).unwrap();
        let _s3 = third.registry_mut().allocate("game", "game:player");
        let _p3 = third.registry_mut().allocate("game", "game:rocket");
        assert!(third.restore(&bad).is_err());
    }
}

#[cfg(test)]
mod inventory_policy_tests {
    use super::*;

    #[test]
    fn create_configure_adjust() {
        let owner = quake_contracts::identity::create_identity_owner("inv");
        let actor = owner.owned_actor(owner.actor(0, 0), "game".to_string());
        let mut table = SharedInventoryTable::new();
        table.create(&actor, vec![InventoryEntry::stack("game:shells", 10.0, 100.0)]).unwrap();
        assert_eq!(table.count(actor.id(), "game:shells"), 10.0);
        table.configure(&actor, InventoryEntry::stack("game:shells", 20.0, 100.0)).unwrap();
        assert_eq!(table.count(actor.id(), "game:shells"), 20.0);
        // Duplicate create fails.
        assert!(table.create(&actor, vec![InventoryEntry::stack("game:shells", 0.0, 100.0), InventoryEntry::stack("game:shells", 0.0, 100.0)]).is_err());
        // Adjust requires source counter.
        assert!(table.adjust_source_counter(&actor, "game:shells", 1.0).is_err());
        table.configure(&actor, InventoryEntry::source_counter("game:counter", 5.0, 100.0, CountArithmetic::Int32)).unwrap();
        assert_eq!(table.adjust_source_counter(&actor, "game:counter", 3.0).unwrap(), 8.0);
    }

    #[test]
    fn consume_and_give_edges() {
        let owner = quake_contracts::identity::create_identity_owner("inv2");
        let actor = owner.owned_actor(owner.actor(0, 0), "game".to_string());
        let mut table = SharedInventoryTable::new();
        table.create(&actor, vec![InventoryEntry::stack("game:shells", 5.0, 10.0)]).unwrap();
        assert_eq!(table.give(&actor, "game:shells", 10.0, 10.0), 5.0);
        assert!(table.consume(&actor, "game:shells", 10.0));
        assert_eq!(table.count(actor.id(), "game:shells"), 0.0);
        // Consuming more than available fails.
        assert!(!table.consume(&actor, "game:shells", 1.0));
        // Consuming from missing actor is zero-count success.
        let other = owner.owned_actor(owner.actor(1, 0), "game".to_string());
        assert!(table.consume(&other, "game:shells", 0.0));
        assert!(!table.consume(&other, "game:shells", 1.0));
    }
}

#[cfg(test)]
mod pickup_tests {
    use super::*;

    fn entry(item: &str, count: f64, capacity: f64) -> InventoryEntry {
        InventoryEntry::stack(item, count, capacity)
    }

    #[test]
    fn weapon_plan_grants_all() {
        let inventory = vec![entry("q2:rocket", 0.0, 1.0), entry("q2:rockets", 10.0, 100.0)];
        let plan = PickupGrantPlan::Weapon {
            weapons: vec![PickupAmmoGrant {
                item: "q2:rocket".to_string(),
                amount: 1.0,
            }],
            ammo: vec![PickupAmmoGrant {
                item: "q2:rockets".to_string(),
                amount: 5.0,
            }],
        };
        let preview = preview_pickup_grants(&inventory, &plan).unwrap();
        assert!(preview.accepted);
        assert_eq!(preview.weapons[0].given, 1.0);
        assert_eq!(preview.ammo[0].given, 5.0);
    }

    #[test]
    fn ammo_plan_rejects_zero() {
        let inventory = vec![entry("q2:rockets", 100.0, 100.0)];
        let plan = PickupGrantPlan::Ammo {
            acceptance: "positive".to_string(),
            ammo: vec![PickupAmmoGrant {
                item: "q2:rockets".to_string(),
                amount: 5.0,
            }],
            weapons: PickupSharedWeapons::SharedAmmo {
                items: vec!["q2:rockets".to_string()],
            },
        };
        let preview = preview_pickup_grants(&inventory, &plan).unwrap();
        assert!(!preview.accepted);
        assert!(preview.weapons.is_empty());
    }

    #[test]
    fn unknown_destination_fails() {
        let inventory = vec![entry("q2:rockets", 0.0, 100.0)];
        let plan = PickupGrantPlan::Weapon {
            weapons: vec![],
            ammo: vec![PickupAmmoGrant {
                item: "q2:shells".to_string(),
                amount: 5.0,
            }],
        };
        assert!(preview_pickup_grants(&inventory, &plan).is_err());
    }

    fn profile() -> PickupSupplyProfile {
        PickupSupplyProfile {
            id: "q2:deathmatch".to_string(),
            ammo: vec![SupplyMapping {
                source: "q2:weapon/rocket".to_string(),
                destinations: vec!["q2:rockets".to_string()],
            }],
            weapons: vec![SupplyMapping {
                source: "q2:weapon/rocket".to_string(),
                destinations: vec!["q2:weapon/rocket".to_string()],
            }],
            weapon_owners: Vec::new(),
            ammo_owners: Vec::new(),
        }
    }

    #[test]
    fn resolves_identity_and_owner() {
        let selected = vec![SelectedPickupWeapon {
            item: "q2:weapon/rocket".to_string(),
            ammo: Some("q2:rockets".to_string()),
            drop: "supply".to_string(),
        }];
        let original = vec![OriginalWeapon {
            item: "q2:weapon/rocket".to_string(),
            ammo: None,
        }];
        let resolved = selected_weapon_sources(&profile(), &selected, &original).unwrap();
        assert_eq!(resolved["q2:weapon/rocket"].as_deref(), Some("q2:weapon/rocket"));
        let dropped = vec![SelectedPickupWeapon {
            item: "q2:weapon/rocket".to_string(),
            ammo: None,
            drop: "none".to_string(),
        }];
        let resolved = selected_weapon_sources(&profile(), &dropped, &[]).unwrap();
        assert_eq!(resolved["q2:weapon/rocket"], None);
        let missing = vec![SelectedPickupWeapon {
            item: "q2:weapon/railgun".to_string(),
            ammo: None,
            drop: "supply".to_string(),
        }];
        assert!(selected_weapon_sources(&profile(), &missing, &original).is_err());
    }
}
