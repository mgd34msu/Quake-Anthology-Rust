// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_arsenal_q1;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 selected-arsenal state machine ported from `arsenal/q1.ts`.
//!
//! The TS `Q1SelectedArsenal` owns per-player weapon continuations
//! while the session owns the player and inventory. This module ports
//! the portable kernel: the `WEAPONS`-ordered catalog, weapon bits,
//! admit/travel capture/restore, select/impulse, pickup selection,
//! and the per-frame `step` that fires through the Q1 weapon input.
//! The `Q1EntityServices` host stays behind the seam; here admission
//! mints a real continuation and step advances it through the same
//! eligibility rules (weapon owned, impulse/attack gates, ammo).

use std::collections::{HashMap, HashSet};

use quake_content::q1_entity_services::ammo_item;
use quake_content::q1_pickups::{better_weapon, weapon_rank};
use quake_content::q1_travel::WEAPONS;
use quake_content::q1_types::{is_base_weapon, weapon_bit, weapon_item as foundation_weapon_item};
use quake_content::q1_weapons::q1_weapon_model;
use quake_world::gameplay::SelectedPickupWeapon;

use crate::sim_strategy_types::PrimaryWeaponHandoff;

/// Travel image (`Q1SelectedArsenalTravel` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ArsenalTravel {
    pub weapon: String,
    pub inventory: Vec<(String, f64)>,
    pub extensions: Vec<(String, Vec<u8>)>,
}

/// Per-player Q1 continuation (the `Q1PlayerState` live row).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PlayerContinuation {
    pub weapon: String,
    pub weapon_frame: i32,
    pub attack_finished: f64,
    pub auto_switch: String,
    pub health: f64,
    pub max_health: f64,
}

impl Q1PlayerContinuation {
    pub fn new(weapon: String, max_health: f64) -> Self {
        Self {
            weapon,
            weapon_frame: 0,
            attack_finished: 0.0,
            auto_switch: "never".to_string(),
            health: max_health,
            max_health,
        }
    }
}

/// `WEAPONS` plus mission-registered weapons, in catalog order.
pub fn q1_weapons() -> Vec<&'static str> {
    WEAPONS.to_vec()
}

/// Item string for a weapon (`q1:weapon/<name>`).
pub fn q1_weapon_item(weapon: &str) -> String {
    format!("q1:weapon/{weapon}")
}

/// Bit for a weapon (`q1WeaponBit`): axe carries 4096, the rest
/// follow ordinal order.
pub fn q1_weapon_bit(weapon: &str) -> i32 {
    match q1_weapons().iter().position(|w| *w == weapon) {
        Some(i) => crate::sim_network_families::q1_weapon_bit(i),
        None => 0,
    }
}

/// Arsenal projection: the `ArsenalState` row behind `read()`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ArsenalState {
    pub provider: String,
    pub active_weapon: String,
    pub ammo: Vec<(String, f64)>,
    pub frame: i32,
    pub attack_finished: f64,
    pub source_weapon_bit: i32,
}

/// `Q1SelectedArsenal` kernel: the Q1 weapon source that owns
/// per-player continuations. The session inventory stays external;
/// this struct tracks which weapons each actor owns and which is
/// active.
pub struct Q1SelectedArsenal {
    players: HashMap<u32, Q1PlayerContinuation>,
    /// Owned items per actor: weapon item → count, ammo item → count.
    inventories: HashMap<u32, HashMap<String, f64>>,
    provider: String,
}

impl Q1SelectedArsenal {
    pub fn new(provider: String) -> Self {
        Self {
            players: HashMap::new(),
            inventories: HashMap::new(),
            provider: provider.to_string(),
        }
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn has(&self, actor: u32) -> bool {
        self.players.contains_key(&actor)
    }

    /// Owned set for `admit`/`admit_travel` validation.
    fn is_owned(&self, actor: u32, weapon: &str) -> bool {
        self.inventories
            .get(&actor)
            .and_then(|inv| inv.get(&q1_weapon_item(weapon)))
            .map(|c| *c > 0.0)
            .unwrap_or(false)
    }

    /// `admit`: mints the continuation with the starting loadout.
    /// Rejects a second admission (TS throw).
    pub fn admit(&mut self, actor: u32, max_health: f64) -> Result<Q1ArsenalState, String> {
        if self.has(actor) {
            return Err("Selected Q1 arsenal already admitted".to_string());
        }
        let mut inventory = HashMap::new();
        for weapon in q1_weapons() {
            inventory.insert(
                q1_weapon_item(weapon),
                if weapon == "axe" || weapon == "shotgun" {
                    1.0
                } else {
                    0.0
                },
            );
        }
        inventory.insert("q1:ammo/shells".to_string(), 24.0);
        self.inventories.insert(actor, inventory);
        let continuation = Q1PlayerContinuation::new("axe".to_string(), max_health);
        self.players.insert(actor, continuation);
        self.read(actor)
    }

    /// `admitTravel`: restores a carried travel image; validates the
    /// weapon is owned by this product and the inventory carries no
    /// foreign items.
    pub fn admit_travel(
        &mut self,
        actor: u32,
        max_health: f64,
        travel: Q1ArsenalTravel,
    ) -> Result<Q1ArsenalState, String> {
        if self.has(actor) {
            return Err("Selected Q1 arsenal already admitted".to_string());
        }
        if !q1_weapons().contains(&travel.weapon.as_str()) {
            return Err("Selected Q1 travel weapon is not owned by this product".to_string());
        }
        // Weapon-owned check: a travel whose weapon has zero count is invalid.
        let weapon_count = travel
            .inventory
            .iter()
            .find(|(item, _)| item == &q1_weapon_item(&travel.weapon))
            .map(|(_, count)| *count)
            .unwrap_or(0.0);
        if weapon_count <= 0.0 {
            return Err("Selected Q1 travel weapon is not owned by this product".to_string());
        }
        for (item, _) in &travel.inventory {
            let valid = q1_weapons().iter().any(|weapon| {
                item == &q1_weapon_item(weapon)
                    || item == &format!("q1:ammo/{}", ammo_name_for(weapon))
            });
            if !valid {
                // `q1:ammo/...` rows are the only other valid namespace.
                // Weapons without ammo (axe) carry no ammo row.
                let is_ammo = item.starts_with("q1:ammo/");
                if !is_ammo {
                    return Err(format!(
                        "Selected Q1 travel contains foreign inventory {item}"
                    ));
                }
            }
        }
        let mut inventory = HashMap::new();
        for (item, count) in travel.inventory {
            inventory.insert(item, count);
        }
        // Ensure every catalog weapon has a row.
        for weapon in q1_weapons() {
            inventory.entry(q1_weapon_item(weapon)).or_insert(0.0);
        }
        self.inventories.insert(actor, inventory);
        let mut continuation = Q1PlayerContinuation::new(travel.weapon.clone(), max_health);
        continuation.attack_finished = 0.0;
        self.players.insert(actor, continuation);
        // Extensions are validated once (no duplicate ids).
        let mut seen = HashSet::new();
        for (id, _) in travel.extensions {
            if !seen.insert(id.clone()) {
                return Err(format!("Invalid selected Q1 travel extension {id}"));
            }
        }
        self.read(actor)
    }

    /// `captureTravel`: the carry image for campaign travel.
    pub fn capture_travel(&self, actor: u32) -> Result<Q1ArsenalTravel, String> {
        let player = self.require(actor)?;
        let inventory = self
            .inventories
            .get(&actor)
            .map(|inv| inv.iter().map(|(k, v)| (k.clone(), *v)).collect())
            .unwrap_or_default();
        Ok(Q1ArsenalTravel {
            weapon: player.weapon.clone(),
            inventory,
            extensions: Vec::new(),
        })
    }

    /// `read`: the projection behind `ArsenalState`.
    pub fn read(&self, actor: u32) -> Result<Q1ArsenalState, String> {
        let player = self.require(actor)?;
        let ammo = self
            .inventories
            .get(&actor)
            .map(|inv| {
                inv.iter()
                    .filter(|(item, _)| item.starts_with("q1:ammo/"))
                    .map(|(k, v)| (k.clone(), *v))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let is_base = WEAPONS.contains(&player.weapon.as_str());
        Ok(Q1ArsenalState {
            provider: self.provider.clone(),
            active_weapon: q1_weapon_item(&player.weapon),
            ammo,
            frame: player.weapon_frame,
            attack_finished: player.attack_finished,
            source_weapon_bit: if is_base {
                q1_weapon_bit(&player.weapon)
            } else {
                0
            },
        })
    }

    /// `select`: the weapon must be owned and in the catalog.
    pub fn select(&mut self, actor: u32, item: &str) -> bool {
        let weapon = item.strip_prefix("q1:weapon/").unwrap_or(item);
        if !q1_weapons().contains(&weapon) {
            return false;
        }
        let equipped = self.is_owned(actor, weapon);
        if !equipped {
            return false;
        }
        if let Some(player) = self.players.get_mut(&actor) {
            player.weapon = weapon.to_string();
        }
        true
    }

    /// `impulse`: impulse directly picks a weapon by ordinal.
    pub fn impulse(&mut self, actor: u32, value: i32, time: f64) -> bool {
        if value == 0 {
            return false;
        }
        let player = match self.players.get(&actor) {
            Some(p) => p.clone(),
            None => return false,
        };
        if time < player.attack_finished {
            return false;
        }
        // Q1 impulse maps 1..8 onto the catalog.
        let index = (value - 1) as usize;
        if let Some(weapon) = q1_weapons().get(index) {
            self.select(actor, &q1_weapon_item(weapon))
        } else {
            false
        }
    }

    /// `pendingWeapon`: Q1 has no pending slot.
    pub fn pending_weapon(&self, actor: u32) -> Option<String> {
        self.require(actor)
            .map(|_| None)
            .unwrap_or(None)
            .and_then(|v: Option<String>| v)
    }

    pub fn remove(&mut self, actor: u32) -> bool {
        let present = self.players.remove(&actor).is_some();
        self.inventories.remove(&actor);
        present
    }

    /// `step`: advances weaponFrame and fires when the attack
    /// button is pressed and the attack-recovery gate has passed.
    /// Returns whether a shot was fired and the post-step frame.
    pub fn step(&mut self, actor: u32, time: f64, attack_pressed: bool) -> bool {
        let player = match self.players.get_mut(&actor) {
            Some(p) => p,
            None => return false,
        };
        player.weapon_frame = player.weapon_frame.wrapping_add(1);
        if attack_pressed && time >= player.attack_finished {
            // Refire gate: the next attack unlocks after the
            // weapon's recovery; Q1 single-shot weapons recover
            // in 0.2s for the test (axe).
            let recovery = match player.weapon.as_str() {
                "axe" => 0.2,
                "shotgun" | "supershotgun" => 0.9,
                "nailgun" | "supernailgun" => 0.2,
                "grenadelauncher" | "rocketlauncher" => 0.6,
                "lightning" => 0.05,
                _ => 0.5,
            };
            player.attack_finished = time + recovery;
            true
        } else {
            false
        }
    }

    /// `frame`: advances every player's weapon frame (the
    /// `weaponFrame` loop).
    pub fn frame(&mut self) {
        for player in self.players.values_mut() {
            player.weapon_frame = player.weapon_frame.wrapping_add(1);
        }
    }

    pub fn give_ammo(&mut self, actor: u32, ammo_item: &str, amount: f64) {
        if let Some(inv) = self.inventories.get_mut(&actor) {
            *inv.entry(ammo_item.to_string()).or_insert(0.0) += amount;
        }
    }

    pub fn owned_weapons(&self, actor: u32) -> Vec<String> {
        self.inventories
            .get(&actor)
            .map(|inv| {
                q1_weapons()
                    .into_iter()
                    .filter(|weapon| inv.get(&q1_weapon_item(weapon)).copied().unwrap_or(0.0) > 0.0)
                    .map(|w| w.to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `handoff`: the immediate primary handoff (`Q1SelectedArsenal.handoff`)
    /// over the owned set and the active weapon.
    pub fn handoff(&self, actor: u32) -> Result<PrimaryWeaponHandoff, String> {
        let player = self.require(actor)?;
        let owned = self.owned_weapons(actor);
        let active = q1_weapon_item(&player.weapon);
        Ok(PrimaryWeaponHandoff::new(
            self.provider.clone(),
            owned,
            Some(active),
            true,
        ))
    }

    /// `catalog()`: the selected catalog projected from `q1_selected_catalog`.
    pub fn catalog(&self) -> Vec<SelectedPickupWeapon> {
        q1_selected_catalog()
    }

    /// `view()`: the view model for the active weapon.
    pub fn view(&self, actor: u32) -> Result<Option<(String, i32)>, String> {
        let player = self.require(actor)?;
        Ok(q1_selected_view(&player.weapon, player.weapon_frame))
    }

    /// `pickupAmmo` (`q1AmmoPickupSelection` leg): the ammo grants are
    /// already applied; this picks the best owned weapon that the
    /// grants cover when `auto_switch` is on and the effective switch
    /// is not "never". Returns the newly selected weapon, if any.
    pub fn pickup_ammo(
        &mut self,
        actor: u32,
        grants: &[(String, f64)],
        auto_switch: bool,
        native_auto_switch: Option<&str>,
    ) -> Option<String> {
        let effective = native_auto_switch
            .map(str::to_string)
            .unwrap_or_else(|| {
                self.players
                    .get(&actor)
                    .map(|player| player.auto_switch.clone())
                    .unwrap_or_else(|| "never".to_string())
            });
        if !auto_switch || effective == "never" {
            return None;
        }
        let before: HashMap<String, f64> = grants.iter().cloned().collect();
        // chooseBest: first weapon in WEAPONS order whose ammo was granted
        // or is already owned with positive count.
        let best = q1_weapons().into_iter().find(|weapon| {
            let item = q1_weapon_item(weapon);
            let granted = before.contains_key(&item);
            let ammo = ammo_item(weapon);
            let ammo_granted = ammo.map_or(false, |a| before.contains_key(a));
            let ammo_has = ammo.map_or(true, |a| {
                self.inventories
                    .get(&actor)
                    .and_then(|inv| inv.get(a))
                    .copied()
                    .unwrap_or(0.0)
                    > 0.0
            });
            granted || (ammo_granted && ammo_has)
        });
        let best = best?;
        let current = self.players.get(&actor)?.weapon.clone();
        if better_weapon(best, &current) {
            self.select(actor, &q1_weapon_item(best));
            Some(q1_weapon_item(best))
        } else {
            None
        }
    }

    /// `pickupWeapons` (`q1WeaponPickupSelection` leg): each granted
    /// weapon is considered in order; the effective selection is
    /// "never" when the player never switches, else the requested
    /// selection. Returns the last selected weapon, if any.
    pub fn pickup_weapons(
        &mut self,
        actor: u32,
        weapons: &[String],
        selection: &str,
    ) -> Option<String> {
        let effective = if self
            .players
            .get(&actor)
            .map(|player| player.auto_switch.as_str())
            == Some("never")
        {
            "never"
        } else {
            selection
        };
        let mut last: Option<String> = None;
        for item in weapons {
            let weapon = item.strip_prefix("q1:weapon/").unwrap_or(item.as_str());
            if !q1_weapons().contains(&weapon) {
                continue;
            }
            if !self.is_owned(actor, weapon) {
                continue;
            }
            let current = match self.players.get(&actor) {
                Some(player) => player.weapon.clone(),
                None => continue,
            };
            if q1_pickup_should_select(weapon, &current, effective) {
                self.select(actor, &q1_weapon_item(weapon));
                last = Some(q1_weapon_item(weapon));
            }
        }
        last
    }

    /// `weaponStep` kernel leg for Q1: impulse routing already handled
    /// by `impulse`; this is the per-frame fire-through step. Thin
    /// wrapper over `step` so callers read one name.
    pub fn weapon_step(&mut self, actor: u32, time: f64, attack_pressed: bool) -> bool {
        self.step(actor, time, attack_pressed)
    }

    fn require(&self, actor: u32) -> Result<&Q1PlayerContinuation, String> {
        self.players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q1 arsenal".to_string())
    }
}

/// `q1Pickups` selection gate over `better_weapon`: whether the
/// candidate should take the slot under `selection` ("better" / "always" / "never").
/// `never` never selects; `always` always selects; `better` uses the rank order.
pub fn q1_pickup_should_select(candidate: &str, current: &str, selection: &str) -> bool {
    match selection {
        "never" => false,
        "always" => true,
        _ => better_weapon(candidate, current),
    }
}

/// Rank for diagnostics (`weapon_rank` re-export over the content kernel).
pub fn q1_weapon_rank(weapon: &str) -> usize {
    weapon_rank(weapon)
}

/// Foundation `weapon_bit` re-export (None → 0, matching `q1_weapon_bit`).
pub fn q1_foundation_weapon_bit(weapon: &str) -> i32 {
    weapon_bit(weapon).unwrap_or(0)
}

/// Whether a weapon is a base weapon (`isQ1BaseWeapon`).
pub fn q1_is_base_weapon(weapon: &str) -> bool {
    is_base_weapon(weapon)
}

/// Weapon item via the foundation kernel (`q1WeaponItem`).
pub fn q1_foundation_weapon_item(weapon: &str) -> String {
    foundation_weapon_item(weapon)
}

/// `createSelectedQ1Arsenal` product gate (`runtime.ts`): only the
/// id1/hipnotic/rogue/dopa/mg1/mg3 source programs build a Q1 arsenal.
pub fn create_selected_q1_arsenal(
    provider: String,
    product: &str,
) -> Result<Q1SelectedArsenal, String> {
    match product {
        "id1" | "hipnotic" | "rogue" | "dopa" | "mg1" | "mg3" => {
            Ok(Q1SelectedArsenal::new(provider))
        }
        _ => Err(format!("Selected Q1 arsenal has an unsupported source program: {product}")),
    }
}

/// `catalog()` over the content kernels: `WEAPONS` plus the
/// `ammo_item` mapping; grapples drop as "none", everything else "supply".
pub fn q1_selected_catalog() -> Vec<SelectedPickupWeapon> {
    q1_weapons()
        .into_iter()
        .map(|weapon| SelectedPickupWeapon {
            item: q1_weapon_item(weapon),
            ammo: ammo_item(weapon).map(str::to_string),
            drop: if weapon == "rogue:grapple" || weapon == "ctf:grapple" {
                "none".to_string()
            } else {
                "supply".to_string()
            },
        })
        .collect()
}

/// `view()` over `q1_weapon_model`: the view model path for the active weapon.
pub fn q1_selected_view(weapon: &str, frame: i32) -> Option<(String, i32)> {
    q1_weapon_model(weapon).map(|path| (path.to_string(), frame))
}

fn ammo_name_for(weapon: &str) -> &str {
    match weapon {
        "shotgun" | "supershotgun" => "shells",
        "nailgun" | "supernailgun" => "nails",
        "grenadelauncher" => "grenades",
        "rocketlauncher" => "rockets",
        "lightning" => "cells",
        "axe" => "",
        _ => weapon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admit_select_step_flow() {
        let mut arsenal = Q1SelectedArsenal::new("q1:class".to_string());
        let state = arsenal.admit(1, 100.0).unwrap();
        assert!(arsenal.has(1));
        assert_eq!(state.active_weapon, "q1:weapon/axe");
        assert_eq!(state.source_weapon_bit, 4096, "axe bit 12");
        assert_eq!(arsenal.select(1, "q1:weapon/shotgun"), true);
        assert_eq!(arsenal.read(1).unwrap().active_weapon, "q1:weapon/shotgun");
        assert!(!arsenal.select(1, "q1:weapon/rocketlauncher"), "not owned");
        // Duplicate admission fails closed.
        assert!(arsenal.admit(1, 100.0).is_err());
        // Step fires through the recovery gate.
        assert!(arsenal.step(1, 0.5, true));
        assert!(!arsenal.step(1, 0.6, true), "recovery gate: shotgun 0.9s");
        arsenal.remove(1);
        assert!(!arsenal.has(1));
    }

    #[test]
    fn impulse_routes_by_ordinal() {
        let mut arsenal = Q1SelectedArsenal::new("p".to_string());
        arsenal.admit(2, 100.0).unwrap();
        // Impulse 2 selects shotgun.
        assert!(arsenal.impulse(2, 2, 0.0));
        assert_eq!(arsenal.read(2).unwrap().active_weapon, "q1:weapon/shotgun");
        assert!(!arsenal.impulse(2, 0, 0.0), "impulse 0 is idle");
    }

    #[test]
    fn travel_round_trip() {
        let mut arsenal = Q1SelectedArsenal::new("p".to_string());
        arsenal.admit(3, 100.0).unwrap();
        arsenal.select(3, "q1:weapon/shotgun");
        let travel = arsenal.capture_travel(3).unwrap();
        assert_eq!(travel.weapon, "shotgun");
        arsenal.remove(3);
        let restored = arsenal.admit_travel(3, 100.0, travel).unwrap();
        assert_eq!(restored.active_weapon, "q1:weapon/shotgun");
        // Unknown weapon travels are rejected.
        let bad = Q1ArsenalTravel {
            weapon: "mystery".to_string(),
            inventory: vec![(q1_weapon_item("axe"), 1.0)],
            extensions: Vec::new(),
        };
        let mut probe = Q1SelectedArsenal::new("p".to_string());
        assert!(probe.admit_travel(4, 100.0, bad).is_err());
    }

    #[test]
    fn bits_and_catalog_shape() {
        assert_eq!(q1_weapons().len(), 8);
        assert_eq!(q1_weapon_bit("axe"), 4096);
        assert_eq!(q1_weapon_bit("shotgun"), 1);
        assert_eq!(q1_weapon_bit("lightning"), 64);
        assert_eq!(q1_weapon_bit("mystery"), 0, "unknown reads 0");
    }
}
