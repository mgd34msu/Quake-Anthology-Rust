// SPDX-License-Identifier: GPL-2.0-or-later
//! Gameplay authority: armor absorption, damage decisions, inventory.
//! Port of `src/world/gameplay/armor.ts` + `src/world/gameplay/inventory.ts`
//! (give/consume subset) + `src/contracts/gameplay.ts` shapes.
//!
//! Armor formulas are from Quake combat.qc, Quake II g_combat.c and
//! Quake III g_combat.c. Arithmetic follows the victim context:
//! Q3 multiplies protection in binary32; Q1/Q2 select explicitly.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, OwnedActor};

use crate::damage_modifier::DamageRequest;
use quake_contracts::math::Vec3;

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

#[derive(Clone, Debug, PartialEq)]
pub struct InventoryEntry {
    pub item: String,
    pub count: f64,
    pub capacity: f64,
    pub source_counter: bool,
}

fn source_count(entry: &InventoryEntry, value: f64) -> f64 {
    assert!(value.is_finite(), "Inventory counter must be finite");
    if !entry.source_counter {
        assert!(
            value >= 0.0,
            "Inventory quantity must be finite and nonnegative"
        );
        return value;
    }
    value
}

fn copy_entry(entry: &InventoryEntry) -> InventoryEntry {
    InventoryEntry {
        item: entry.item.clone(),
        count: source_count(entry, entry.count),
        capacity: entry.capacity,
        source_counter: entry.source_counter,
    }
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


pub fn inventory_give(entry: &InventoryEntry, count: f64) -> (Option<InventoryEntry>, f64) {
    assert!(
        count.is_finite() && count >= 0.0,
        "Inventory quantity must be finite and nonnegative"
    );
    let given = count.min((entry.capacity - entry.count).max(0.0));
    if given == 0.0 {
        return (None, 0.0);
    }
    let next = copy_entry(&InventoryEntry {
        item: entry.item.clone(),
        count: entry.count + source_count(entry, given),
        capacity: entry.capacity,
        source_counter: entry.source_counter,
    });
    let delta = next.count - entry.count;
    (Some(next), delta)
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

    pub fn entries(&self, actor: &ActorId) -> Vec<InventoryEntry> {
        self.stores
            .get(actor)
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn count(&self, actor: &ActorId, item: &str) -> f64 {
        self.stores
            .get(actor)
            .and_then(|m| m.get(item))
            .map(|e| e.count)
            .unwrap_or(0.0)
    }

    pub fn give(&mut self, actor: &OwnedActor, item: &str, count: f64, capacity: f64) -> f64 {
        let entry = self.stores.entry(actor.id().clone()).or_default();
        let current = entry.get(item).cloned().unwrap_or(InventoryEntry {
            item: item.to_string(),
            count: 0.0,
            capacity,
            source_counter: false,
        });
        let (next, delta) = inventory_give(&current, count);
        if let Some(next) = next {
            entry.insert(item.to_string(), next);
        }
        delta
    }

    pub fn consume(&mut self, actor: &OwnedActor, item: &str, count: f64) -> bool {
        let store = match self.stores.get_mut(actor.id()) {
            Some(s) => s,
            None => return false,
        };
        let Some(entry) = store.get_mut(item) else {
            return false;
        };
        if entry.count < count {
            return false;
        }
        entry.count -= count;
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
        let entry = InventoryEntry {
            item: "q1:shells".to_string(),
            count: 90.0,
            capacity: 100.0,
            source_counter: false,
        };
        let (next, delta) = inventory_give(&entry, 20.0);
        assert_eq!(delta, 10.0);
        assert_eq!(next.unwrap().count, 100.0);
    }
}

#[cfg(test)]
mod pickup_tests {
    use super::*;

    fn entry(item: &str, count: f64, capacity: f64) -> InventoryEntry {
        InventoryEntry {
            item: item.to_string(),
            count,
            capacity,
            source_counter: false,
        }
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
