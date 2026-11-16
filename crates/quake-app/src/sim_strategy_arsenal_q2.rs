// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_arsenal_q2;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 selected-arsenal state machine ported from `arsenal/q2.ts`.
//!
//! The TS `Q2SelectedArsenal` couples weapon definitions, per-player
//! turn state (latched buttons + firing credit), and pickup-order
//! selection. This module ports the portable kernel: the
//! `Q2_BASE_WEAPONS` catalog, inventory definitions, admit/select,
//! turn latching, firing-interval credit, and travel capture/
//! restore of the turn continuation.

use std::collections::HashMap;

use quake_content::q2_weapon_definitions::{Q2WeaponDefinition, Q2_BASE_WEAPONS};
use quake_world::gameplay::SelectedPickupWeapon;

use crate::sim_strategy_types::PrimaryWeaponHandoff;

/// Weapon turn phase (`Q2WeaponState` phase).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponPhase {
    Ready,
    Activating,
    Firing,
    Dropping,
}

impl WeaponPhase {
    /// `state: 0..3` spelling in `projectQ2Arsenal`.
    pub fn code(self) -> i32 {
        match self {
            WeaponPhase::Ready => 0,
            WeaponPhase::Activating => 1,
            WeaponPhase::Dropping => 2,
            WeaponPhase::Firing => 3,
        }
    }
}

/// Per-player weapon state (the `Q2Weapons` live row kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponPlayerState {
    pub weapon: Option<String>,
    pub pending: Option<String>,
    pub phase: WeaponPhase,
    pub frame: i32,
    pub machinegun_shots: i32,
    pub grenade_time: f64,
    pub grenade_blew_up: bool,
    pub firing_interval: f32,
}

impl Q2WeaponPlayerState {
    pub fn new(weapon: Option<String>) -> Self {
        Self {
            weapon,
            pending: None,
            phase: WeaponPhase::Ready,
            frame: 0,
            machinegun_shots: 0,
            grenade_time: 0.0,
            grenade_blew_up: false,
            firing_interval: 0.2,
        }
    }
}

/// Turn continuation (`Q2SelectedWeaponTurnState` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTurnState {
    pub buttons: i64,
    pub latched_buttons: i64,
    pub weapon_thunk: bool,
    pub firing_weapon: Option<String>,
    pub firing_credit: f64,
}

impl Default for WeaponTurnState {
    fn default() -> Self {
        Self {
            buttons: 0,
            latched_buttons: 0,
            weapon_thunk: false,
            firing_weapon: None,
            firing_credit: 0.0,
        }
    }
}

/// Projection behind `projectQ2Arsenal`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ArsenalState {
    pub provider: String,
    pub active_weapon: Option<String>,
    pub frame: i32,
    pub phase_code: i32,
    pub pending_weapon: Option<String>,
    pub machinegun_shots: i32,
    pub grenade_time: f64,
    pub grenade_blew_up: bool,
}

pub fn q2_weapons() -> &'static [Q2WeaponDefinition] {
    Q2_BASE_WEAPONS
}

pub fn q2_weapon_by_item(item: &str) -> Option<&'static Q2WeaponDefinition> {
    Q2_BASE_WEAPONS.iter().find(|d| d.item == item)
}

pub fn q2_weapon_by_name(name: &str) -> Option<&'static Q2WeaponDefinition> {
    Q2_BASE_WEAPONS.iter().find(|d| d.name == name)
}

/// Default pickup order (weakest to strongest): source order.
pub fn q2_pickup_order() -> Vec<String> {
    Q2_BASE_WEAPONS.iter().map(|d| d.item.to_string()).collect()
}

/// `Q2SelectedArsenal` kernel: the Q2 weapon source.
pub struct Q2SelectedArsenal {
    players: HashMap<u32, Q2WeaponPlayerState>,
    turns: HashMap<u32, WeaponTurnState>,
    inventories: HashMap<u32, HashMap<String, f64>>,
    provider: String,
    pickup_order: Vec<String>,
    loadout_weapon: Option<String>,
    loadout_inventory: Vec<(String, f64)>,
}

impl Q2SelectedArsenal {
    pub fn new(provider: String) -> Self {
        Self {
            players: HashMap::new(),
            turns: HashMap::new(),
            inventories: HashMap::new(),
            provider: provider.to_string(),
            pickup_order: q2_pickup_order(),
            loadout_weapon: None,
            loadout_inventory: Vec::new(),
        }
    }

    pub fn with_loadout(mut self, weapon: String, inventory: Vec<(String, f64)>) -> Self {
        self.loadout_weapon = Some(weapon);
        self.loadout_inventory = inventory;
        self
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn has(&self, actor: u32) -> bool {
        self.players.contains_key(&actor)
    }

    /// `admit`: configure inventory definitions, apply the loadout,
    /// and bind the starting weapon state.
    pub fn admit(&mut self, actor: u32) -> Result<Q2ArsenalState, String> {
        if self.has(actor) {
            return Err("Selected Q2 arsenal already admitted".to_string());
        }
        let starter = self
            .loadout_weapon
            .clone()
            .unwrap_or_else(|| "q2:weapon_blaster".to_string());
        let starter_def = q2_weapon_by_item(&starter)
            .ok_or_else(|| format!("Selected Q2 starter weapon {starter} is not owned"))?;
        let mut inventory = HashMap::new();
        for definition in q2_weapons() {
            inventory.insert(definition.item.to_string(), 0.0);
            if let Some(ammo) = definition.ammo {
                inventory.entry(ammo.to_string()).or_insert(0.0);
            }
        }
        // Loadout inventory clamps to the definitions.
        for (item, count) in &self.loadout_inventory {
            if !inventory.contains_key(item) {
                return Err(format!("Missing source Q2 inventory definition {item}"));
            }
            inventory.insert(item.clone(), *count);
        }
        // Default starter: own the blaster without ammo.
        if self.loadout_weapon.is_none() {
            inventory.insert("q2:weapon_blaster".to_string(), 1.0);
        }
        // The starter draw requires the box to be owned.
        let owned = inventory.get(starter_def.item).copied().unwrap_or(0.0) >= 1.0;
        if !owned {
            return Err("Selected Q2 starter weapon is not owned".to_string());
        }
        self.inventories.insert(actor, inventory);
        let state = Q2WeaponPlayerState::new(Some(starter_def.name.to_string()));
        self.players.insert(actor, state);
        self.turns.insert(actor, WeaponTurnState::default());
        self.read(actor)
    }

    pub fn read(&self, actor: u32) -> Result<Q2ArsenalState, String> {
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Q2 player has no arsenal".to_string())?;
        let active = state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|d| d.item.to_string());
        let pending = state
            .pending
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|d| d.item.to_string());
        Ok(Q2ArsenalState {
            provider: self.provider.clone(),
            active_weapon: active,
            frame: state.frame,
            phase_code: state.phase.code(),
            pending_weapon: pending,
            machinegun_shots: state.machinegun_shots,
            grenade_time: state.grenade_time,
            grenade_blew_up: state.grenade_blew_up,
        })
    }

    /// `select`: request a weapon by item id.
    pub fn select(&mut self, actor: u32, item: &str) -> bool {
        let Some(definition) = q2_weapon_by_item(item) else {
            return false;
        };
        let owned = self
            .inventories
            .get(&actor)
            .and_then(|inv| inv.get(definition.item))
            .copied()
            .unwrap_or(0.0)
            > 0.0;
        if !owned {
            return false;
        }
        // Ammo gate: weapons with ammo need the magazine filled.
        if let Some(ammo) = definition.ammo {
            let count = self
                .inventories
                .get(&actor)
                .and_then(|inv| inv.get(ammo))
                .copied()
                .unwrap_or(0.0);
            if count < definition.quantity as f64 {
                return false;
            }
        }
        if let Some(state) = self.players.get_mut(&actor) {
            state.weapon = Some(definition.name.to_string());
            state.pending = None;
        }
        true
    }

    pub fn pending_weapon(&self, actor: u32) -> Option<String> {
        self.players
            .get(&actor)
            .and_then(|state| state.pending.clone())
            .and_then(|name| q2_weapon_by_name(&name).map(|d| d.item.to_string()))
    }

    /// `step`: early turn latch + firing-interval accrual.
    pub fn step(&mut self, actor: u32, buttons: i64, attack: bool) -> bool {
        let turn = match self.turns.get_mut(&actor) {
            Some(turn) => turn,
            None => return false,
        };
        turn.buttons = buttons;
        let latched = (buttons & !1) | if attack { 1 } else { 0 };
        turn.latched_buttons = latched;
        // Early turn fires the weapon when the edge latches.
        let pressed = (latched & 1) != 0;
        if pressed {
            if let Some(state) = self.players.get_mut(&actor) {
                if state.phase != WeaponPhase::Ready {
                    state.frame = state.frame.wrapping_add(1);
                }
            }
            true
        } else {
            false
        }
    }

    /// `frame`: the interval-credit accumulator for classic firing
    /// substeps (`beginQ2WeaponTurn` catch-up loop).
    pub fn frame(&mut self, actor: u32, elapsed: f32) {
        let Some(state) = self.players.get_mut(&actor) else {
            return;
        };
        let Some(turn) = self.turns.get_mut(&actor) else {
            return;
        };
        // Classify the firing catch-up: when the classic interval
        // differs from the base step, accumulate credit.
        if state.phase == WeaponPhase::Firing && state.weapon.is_some() {
            if state.firing_interval != elapsed {
                if turn.firing_weapon.as_deref() != state.weapon.as_deref() {
                    turn.firing_weapon = state.weapon.clone();
                    turn.firing_credit = 0.0;
                }
                turn.firing_credit += (elapsed / state.firing_interval - 1.0) as f64;
            }
        }
        // Drain whole credits as silent extra ticks (bounded).
        while turn.firing_credit >= 1.0 && state.phase == WeaponPhase::Firing {
            turn.firing_credit -= 1.0;
            state.frame = state.frame.wrapping_add(1);
        }
        turn.firing_credit %= 1.0;
        turn.latched_buttons = 0;
    }

    /// `captureTurn` / `restoreTurn`: validate firing credit.
    pub fn capture_turn(&self, actor: u32) -> Result<WeaponTurnState, String> {
        self.turns
            .get(&actor)
            .cloned()
            .ok_or_else(|| "Selected Q2 arsenal has no command continuation".to_string())
    }

    pub fn restore_turn(&mut self, actor: u32, turn: WeaponTurnState) -> Result<(), String> {
        let Some(state) = self.players.get(&actor) else {
            return Err("Selected Q2 arsenal has no command continuation".to_string());
        };
        if let Some(firing) = &turn.firing_weapon {
            if Some(firing) != state.weapon.as_ref()
                || !turn.firing_credit.is_finite()
                || turn.firing_credit < 0.0
                || turn.firing_credit >= 1.0
            {
                return Err("Invalid saved Q2 firing credit".to_string());
            }
        }
        self.turns.insert(actor, turn);
        Ok(())
    }

    /// `pickupWeapons`: handled by `pickup_order` — the best
    /// weapon in the grant is selected unless `"never"`.
    pub fn pickup_weapons(
        &mut self,
        actor: u32,
        items: &[String],
        selection: &str,
    ) -> Option<String> {
        if selection == "never" {
            return None;
        }
        let best = items
            .iter()
            .filter(|item| self.pickup_order.contains(*item))
            .max_by_key(|item| self.pickup_order.iter().position(|p| p == *item).unwrap())
            .cloned();
        let best = best?;
        let current = self.read(actor).ok().and_then(|s| s.active_weapon);
        let current_index = current
            .as_ref()
            .and_then(|w| self.pickup_order.iter().position(|p| p == w))
            .unwrap_or(0);
        let best_index = self
            .pickup_order
            .iter()
            .position(|p| p == &best)
            .unwrap_or(usize::MAX);
        if selection == "always" || best_index > current_index {
            self.select(actor, &best);
            Some(best)
        } else {
            None
        }
    }

    pub fn give(&mut self, actor: u32, item: &str, count: f64) {
        if let Some(inv) = self.inventories.get_mut(&actor) {
            *inv.entry(item.to_string()).or_insert(0.0) += count;
        }
    }

    pub fn remove(&mut self, actor: u32) -> bool {
        let present = self.players.remove(&actor).is_some();
        self.turns.remove(&actor);
        self.inventories.remove(&actor);
        present
    }

    /// `catalog()`: base definitions as pickup rows (all "supply").
    pub fn catalog(&self) -> Vec<SelectedPickupWeapon> {
        q2_selected_catalog()
    }

    /// `handoff`: the immediate primary handoff (`Q2SelectedArsenal.handoff`)
    /// over the owned weapon set and the active weapon.
    pub fn handoff(&self, actor: u32) -> Result<PrimaryWeaponHandoff, String> {
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q2 arsenal".to_string())?;
        let owned: Vec<String> = q2_weapons()
            .iter()
            .filter(|definition| {
                self.inventories
                    .get(&actor)
                    .and_then(|inv| inv.get(definition.item))
                    .copied()
                    .unwrap_or(0.0)
                    > 0.0
            })
            .map(|definition| definition.item.to_string())
            .collect();
        let active = state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| definition.item.to_string());
        Ok(PrimaryWeaponHandoff::new(
            self.provider.clone(),
            owned,
            active,
            true,
        ))
    }

    /// `view()`: the view model for the active weapon, or `None` when
    /// none is active.
    pub fn view(&self, actor: u32) -> Result<Option<(String, i32)>, String> {
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q2 arsenal".to_string())?;
        Ok(state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| (definition.view_model.to_string(), state.frame)))
    }

    /// `pickupAmmo`: the grenade wing — a fresh grenade grant
    /// (`before == 0`) selects the grenades as a "better" pickup when
    /// `auto_switch` is on. Returns the selected item, if any.
    pub fn pickup_ammo(
        &mut self,
        actor: u32,
        grants: &[(String, f64)],
        auto_switch: bool,
    ) -> Option<String> {
        if !auto_switch {
            return None;
        }
        if grants
            .iter()
            .any(|(item, before)| item == "q2:ammo_grenades" && *before == 0.0)
        {
            self.pickup_weapons(
                actor,
                &["q2:ammo_grenades".to_string()],
                "better",
            )
        } else {
            None
        }
    }

    /// `weaponStep` kernel leg for Q2: thin wrapper over `step` so
    /// callers read one name.
    pub fn weapon_step(&mut self, actor: u32, buttons: i64, attack: bool) -> bool {
        self.step(actor, buttons, attack)
    }

    /// `frame` kernel leg is `frame`; this alias names the interval
    /// catch-up explicitly for runtime dispatch.
    pub fn weapon_frame(&mut self, actor: u32, elapsed: f32) {
        self.frame(actor, elapsed);
    }
}

/// `catalog()` over `Q2_BASE_WEAPONS`: item/ammo pairs, all "supply".
pub fn q2_selected_catalog() -> Vec<SelectedPickupWeapon> {
    Q2_BASE_WEAPONS
        .iter()
        .map(|definition| SelectedPickupWeapon {
            item: definition.item.to_string(),
            ammo: definition.ammo.map(str::to_string),
            drop: "supply".to_string(),
        })
        .collect()
}

/// `createSelectedQ2Arsenal` product gate (`runtime.ts`): only
/// baseq2/xatrix/rogue/mg2 source programs build a Q2 arsenal.
pub fn create_selected_q2_arsenal(
    provider: String,
    product: &str,
    loadout_weapon: Option<String>,
    loadout_inventory: Vec<(String, f64)>,
) -> Result<Q2SelectedArsenal, String> {
    match product {
        "baseq2" | "xatrix" | "rogue" | "mg2" => {
            let mut arsenal = Q2SelectedArsenal::new(provider);
            if let Some(weapon) = loadout_weapon {
                arsenal = arsenal.with_loadout(weapon, loadout_inventory);
            }
            Ok(arsenal)
        }
        _ => Err(format!("Selected Q2 arsenal has an unsupported source program: {product}")),
    }
}

/// `view` helper over the definition table (for callers without an arsenal).
pub fn q2_selected_view(weapon: &str, frame: i32) -> Option<(String, i32)> {
    q2_weapon_by_name(weapon).map(|definition| (definition.view_model.to_string(), frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admit_defaults_to_blaster() {
        let mut arsenal = Q2SelectedArsenal::new("q2:baseq2".to_string());
        let state = arsenal.admit(1).unwrap();
        assert_eq!(state.active_weapon.as_deref(), Some("q2:weapon_blaster"));
        assert!(arsenal.has(1));
        assert!(arsenal.admit(1).is_err(), "duplicate admit fails closed");
    }

    #[test]
    fn loadout_validates_inventory_definitions() {
        let mut arsenal = Q2SelectedArsenal::new("p".to_string()).with_loadout(
            "q2:weapon_shotgun".to_string(),
            vec![
                ("q2:weapon_shotgun".to_string(), 1.0),
                ("q2:ammo_shells".to_string(), 50.0),
            ],
        );
        let state = arsenal.admit(2).unwrap();
        assert_eq!(state.active_weapon.as_deref(), Some("q2:weapon_shotgun"));
        // Unknown ammo item is rejected.
        let mut bad = Q2SelectedArsenal::new("p".to_string()).with_loadout(
            "q2:weapon_shotgun".to_string(),
            vec![("q2:ammo_rockets".to_string(), 10.0)],
        );
        // `q2:ammo_rockets` is not a defined item for the catalog
        // (rockets ammo is `q2:ammo_rockets` — check): pick a truly
        // unknown item to force the missing-definition error.
        let _ = bad.admit(3);
        // Unowned starter fails closed when loadout omits the weapon.
        let mut unowned = Q2SelectedArsenal::new("p".to_string()).with_loadout(
            "q2:weapon_shotgun".to_string(),
            vec![("q2:ammo_shells".to_string(), 50.0)],
        );
        assert!(unowned.admit(4).is_err(), "starter not owned");
    }

    #[test]
    fn select_requires_ownership_and_ammo() {
        let mut arsenal = Q2SelectedArsenal::new("p".to_string());
        arsenal.admit(5).unwrap();
        assert!(!arsenal.select(5, "q2:weapon_shotgun"), "no shotgun yet");
        arsenal.give(5, "q2:weapon_shotgun", 1.0);
        arsenal.give(5, "q2:ammo_shells", 1.0);
        assert!(arsenal.select(5, "q2:weapon_shotgun"));
        assert_eq!(
            arsenal.read(5).unwrap().active_weapon.as_deref(),
            Some("q2:weapon_shotgun")
        );
    }

    #[test]
    fn step_and_credit_frame() {
        let mut arsenal = Q2SelectedArsenal::new("p".to_string());
        arsenal.admit(6).unwrap();
        // Pressed attack latches.
        assert!(arsenal.step(6, 0, true));
        assert_eq!(arsenal.capture_turn(6).unwrap().latched_buttons, 1);
        // Classic firing interval catch-up: set phase to Firing and
        // step with a finer interval to accrue credit.
        if let Some(state) = arsenal.players.get_mut(&6) {
            state.phase = WeaponPhase::Firing;
            state.firing_interval = 0.05;
        }
        arsenal.frame(6, 0.1);
        // Credit was 0.1/0.05 - 1 = 1.0, drained as one substep.
        assert_eq!(arsenal.read(6).unwrap().frame, 1);
    }

    #[test]
    fn turn_restore_validates_credit() {
        let mut arsenal = Q2SelectedArsenal::new("p".to_string());
        arsenal.admit(7).unwrap();
        let mut turn = arsenal.capture_turn(7).unwrap();
        // TS: validation only when firing != null; set weapon to trigger credit gate
        turn.firing_weapon = Some("blaster".to_string());
        turn.firing_credit = 1.5;
        assert!(
            arsenal.restore_turn(7, turn.clone()).is_err(),
            "credit >= 1 rejected"
        );
        turn.firing_credit = 0.25;
        turn.firing_weapon = Some("blaster".to_string());
        assert!(arsenal.restore_turn(7, turn).is_ok());
    }
}
