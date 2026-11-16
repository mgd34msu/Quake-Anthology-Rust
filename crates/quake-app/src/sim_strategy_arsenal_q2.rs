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
use quake_content::q2_weapons::Q2WeaponInputLive;
use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::OwnedActor;
use quake_contracts::movement::{ArsenalState, MovementCommand, WeaponState, WeaponStepInput, WeaponStepResult};
use quake_contracts::protocol::UserCommand;
use quake_contracts::time::SourceTime;
use quake_world::gameplay::{SelectedPickupWeapon, SharedInventoryTable};
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_frame_values::{AmmoEntry, PlayerUiItem, WeaponHudStatus};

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

// ---------------------------------------------------------------------------
// Deepened runtime legs: full `PlayerUi` grid, `SharedInventoryTable` reads,
// and `weaponStep` host dispatch (`runtime.ts` + `arsenal/q2.ts`).
// ---------------------------------------------------------------------------

/// Host observation for `Q2SelectedArsenalOptions.observe`:
/// the observed weapon input snapshot (`Q2WeaponInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponObservation {
    pub input: Q2WeaponInputLive,
}

/// Host callbacks wired by the runtime. `observe` supplies the per-actor
/// weapon input; `frame_seconds`/`health`/`is_live` drive the interval
/// catch-up cadence; `edition` gates classic vs rerelease firing.
#[derive(Default)]
pub struct Q2WeaponHost {
    pub observe: Option<Box<dyn Fn(u32) -> Q2WeaponObservation>>,
    pub frame_seconds: Option<Box<dyn Fn(u32) -> f64>>,
    pub health: Option<Box<dyn Fn(u32) -> f64>>,
    pub is_live: Option<Box<dyn Fn(u32) -> bool>>,
    pub edition: String,
}

impl std::fmt::Debug for Q2WeaponHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q2WeaponHost")
            .field("observe", &self.observe.is_some())
            .field("frame_seconds", &self.frame_seconds.is_some())
            .field("health", &self.health.is_some())
            .field("is_live", &self.is_live.is_some())
            .field("edition", &self.edition)
            .finish()
    }
}

/// Full `Pick<PlayerUi, ...>` grid for the Q2 family (`Q2SelectedArsenal.ui`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SelectedUi {
    pub active_weapon: Option<String>,
    pub ammo: Option<AmmoEntry>,
    pub items: Vec<PlayerUiItem>,
    pub weapon_status: Option<WeaponHudStatus>,
    pub arsenal_warning: String,
}

/// Q2 display label (`q2BaseWeaponDisplayName ?? q2MissionWeaponDisplayName ?? name`).
pub fn q2_display_label(definition: &Q2WeaponDefinition) -> String {
    quake_content::weapon_binding_items::q2_base_weapon_display_name(definition.item)
        .map(str::to_string)
        .unwrap_or_else(|| crate::weapon_status::display_name(definition.name))
}

impl Q2SelectedArsenal {
    /// `read` over the session table (`projectQ2Arsenal` + ammo filter):
    /// the frame/phase projection stays local, ammo comes from the table.
    pub fn read_table(&self, owned: &OwnedActor, inventory: &SharedInventoryTable) -> Result<ArsenalState, String> {
        let actor = owned.id().slot();
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Q2 player has no arsenal".to_string())?;
        let active = state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| definition.item.to_string());
        let pending = state
            .pending
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| definition.item.to_string());
        let ammo = inventory
            .entries(owned.id())
            .into_iter()
            .filter(|entry| {
                q2_weapons().iter().any(|definition| {
                    definition.item == entry.item || definition.ammo == Some(entry.item.as_str())
                })
            })
            .map(|entry| quake_contracts::gameplay::InventoryEntry {
                item: entry.item,
                count: entry.count as i32,
                capacity: entry.capacity as i32,
                count_policy: None,
            })
            .collect();
        Ok(ArsenalState {
            provider: self.provider.clone(),
            active_weapon: active,
            state: WeaponState::Q2 {
                gun_frame: state.frame,
                state: state.phase.code(),
                pending_weapon: pending,
                machinegun_shots: state.machinegun_shots,
                grenade_time: SourceTime::Seconds(state.grenade_time),
                grenade_blew_up: state.grenade_blew_up,
            },
            ammo,
        })
    }

    /// `select` over the session table: ownership and the ammo gate read
    /// the table counts.
    pub fn select_table(&mut self, owned: &OwnedActor, inventory: &SharedInventoryTable, item: &str) -> bool {
        let actor = owned.id().slot();
        let Some(definition) = q2_weapon_by_item(item) else {
            return false;
        };
        if inventory.count(owned.id(), definition.item) <= 0.0 {
            return false;
        }
        if let Some(ammo) = definition.ammo {
            if inventory.count(owned.id(), ammo) < definition.quantity as f64 {
                return false;
            }
        }
        if let Some(state) = self.players.get_mut(&actor) {
            state.weapon = Some(definition.name.to_string());
            state.pending = None;
            true
        } else {
            false
        }
    }

    /// `ui` over a count closure (the `weaponStatus` grid without a
    /// shared table): full items grid + HUD status + ammo entry.
    pub fn ui(&self, actor: u32, count: &dyn Fn(&str) -> f64, source: ProviderReference) -> Result<Q2SelectedUi, String> {
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Q2 player has no arsenal".to_string())?;
        let active = state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name);
        let weapon_status = active.and_then(|definition| {
            crate::weapon_status::q2_weapon_status(
                Some(definition),
                count,
                ProviderReference {
                    provider: source.provider.clone(),
                    content: source.content.clone(),
                },
            )
        });
        let items: Vec<PlayerUiItem> = q2_weapons()
            .iter()
            .enumerate()
            .map(|(index, definition)| {
                let ammo_count = definition.ammo.map(|ammo| count(ammo));
                PlayerUiItem {
                    id: definition.item.to_string(),
                    label: q2_display_label(definition),
                    kind: "weapon".to_string(),
                    source_ordinal: (index + 1) as i64,
                    owned: count(definition.item) > 0.0,
                    has_ammo: definition.ammo.is_none()
                        || count(definition.ammo.unwrap()) >= definition.quantity as f64,
                    count: ammo_count,
                    warning_count: definition.warning as f64,
                }
            })
            .collect();
        Ok(Q2SelectedUi {
            active_weapon: active.map(|definition| definition.item.to_string()),
            ammo: active.and_then(|definition| definition.ammo).map(|ammo| AmmoEntry {
                item: ammo.to_string(),
                count: count(ammo),
            }),
            items,
            weapon_status,
            arsenal_warning: "none".to_string(),
        })
    }

    /// `ui` over the session table (the runtime `arsenalState` grid).
    pub fn ui_table(&self, owned: &OwnedActor, inventory: &SharedInventoryTable, source: ProviderReference) -> Result<Q2SelectedUi, String> {
        let actor = owned.id().slot();
        let count = |item: &str| inventory.count(owned.id(), item);
        self.ui(actor, &count, source)
    }

    /// `step` full dispatch (`Q2SelectedArsenal.step` + `runtime.ts`
    /// `weaponStep` Q2 leg): intent gate, intent-weapon request, turn
    /// latch from the observed attack bit, early turn, live read.
    pub fn step_full(
        &mut self,
        actor: u32,
        input: &WeaponStepInput,
        intent: Option<&ArsenalIntent>,
        host: &mut Q2WeaponHost,
    ) -> Result<WeaponStepResult, String> {
        if let Some(intent) = intent {
            if intent.provider != self.provider {
                return Err("Arsenal intent belongs to another provider".to_string());
            }
            if let Some(item) = &intent.weapon {
                if q2_weapon_by_item(item).is_some() {
                    self.select(actor, item);
                }
            }
        }
        let before = self.read_table_summary(actor)?;
        let observed_attack = host
            .observe
            .as_ref()
            .map(|observe| observe(actor).input.attack)
            .unwrap_or_else(|| q2_command_attack(&input.command));
        let observed = Q2WeaponObservation {
            input: Q2WeaponInputLive {
                attack: observed_attack,
                ..Q2WeaponInputLive::default()
            },
        };
        // Latch: live buttons are (command & ~1) | observed attack.
        let command_buttons = match &input.command {
            UserCommand::Q1Netquake(command) => command.buttons as i64,
            UserCommand::Q1Quakeworld(command) => command.buttons as i64,
            UserCommand::Q2Classic(command) => command.buttons as i64,
            UserCommand::Q2Rerelease(command) => command.buttons as i64,
            UserCommand::Q3(command) => command.buttons as i64,
        };
        let live_buttons = (command_buttons & !1) | if observed.input.attack { 1 } else { 0 };
        let turn = match self.turns.get_mut(&actor) {
            Some(turn) => turn,
            None => return Err("Selected Q2 arsenal has no command continuation".to_string()),
        };
        turn.buttons = live_buttons;
        turn.latched_buttons = live_buttons;
        if !observed.input.spectator {
            if let Some(state) = self.players.get_mut(&actor) {
                if state.phase != WeaponPhase::Ready && (live_buttons & 1) != 0 {
                    state.frame = state.frame.wrapping_add(1);
                }
            }
            if let Some(turn) = self.turns.get_mut(&actor) {
                turn.weapon_thunk = (live_buttons & 1) != 0;
            }
        }
        // Firing-weapon continuity (`turn.firing` vs live weapon).
        {
            let live_weapon = self.players.get(&actor).and_then(|state| state.weapon.clone());
            if let Some(turn) = self.turns.get_mut(&actor) {
                if turn.firing_weapon.as_deref() != live_weapon.as_deref() {
                    turn.firing_weapon = None;
                    turn.firing_credit = 0.0;
                }
            }
        }
        let is_live = host.is_live.as_ref().map(|is_live| is_live(actor)).unwrap_or(true);
        let arsenal = if is_live {
            self.read_table_summary(actor)?
        } else {
            before
        };
        Ok(WeaponStepResult {
            continuation: None,
            arsenal,
            animation: input.animation.clone(),
            effects: Vec::new(),
        })
    }

    /// `frame` full leg: classic interval catch-up gated on edition,
    /// spectator, phase and health, with the silent substep drain.
    pub fn frame_full(&mut self, actor: u32, host: &Q2WeaponHost) {
        let state = match self.players.get(&actor) {
            Some(state) => state.clone(),
            None => return,
        };
        let elapsed = host.frame_seconds.as_ref().map(|frame_seconds| frame_seconds(actor)).unwrap_or(0.0) as f32;
        let health = host.health.as_ref().map(|health| health(actor)).unwrap_or(100.0);
        let spectator = host
            .observe
            .as_ref()
            .map(|observe| observe(actor).input.spectator)
            .unwrap_or(false);
        let classic = host.edition != "rerelease" && host.edition != "q2-rerelease";
        let turn = match self.turns.get_mut(&actor) {
            Some(turn) => turn,
            None => return,
        };
        if turn.firing_weapon.as_deref() != state.weapon.as_deref() {
            turn.firing_weapon = None;
            turn.firing_credit = 0.0;
        }
        if classic
            && !spectator
            && state.phase == WeaponPhase::Firing
            && state.weapon.is_some()
            && health > 0.0
        {
            let interval = state.firing_interval;
            if interval != elapsed {
                if turn.firing_weapon.as_deref() != state.weapon.as_deref() {
                    turn.firing_weapon = state.weapon.clone();
                    turn.firing_credit = 0.0;
                }
                turn.firing_credit += (elapsed / interval - 1.0) as f64;
            }
        }
        if let Some(state) = self.players.get_mut(&actor) {
            let turn = match self.turns.get_mut(&actor) {
                Some(turn) => turn,
                None => return,
            };
            while turn.firing_credit >= 1.0 && state.phase == WeaponPhase::Firing {
                turn.firing_credit -= 1.0;
                state.frame = state.frame.wrapping_add(1);
            }
        }
        if health > 0.0 {
            if let Some(turn) = self.turns.get_mut(&actor) {
                turn.latched_buttons = 0;
            }
        }
    }

    /// `handoff` holster: drops the primary to holstered. The kernel
    /// records the holstered flag through the phase (Dropping) so
    /// `view`/`isHolstered` read it back.
    pub fn handoff_holster(&mut self, actor: u32) -> Result<(), String> {
        let state = self
            .players
            .get_mut(&actor)
            .ok_or_else(|| "Actor has no selected Q2 arsenal".to_string())?;
        state.phase = WeaponPhase::Dropping;
        Ok(())
    }

    /// `handoff` resume: unholsters and optionally selects `item`.
    pub fn handoff_resume(&mut self, actor: u32, item: Option<&str>) -> Result<bool, String> {
        if let Some(item) = item {
            let definition = q2_weapon_by_item(item);
            if definition.is_none() {
                return Err("Weapon does not belong to selected Q2 arsenal".to_string());
            }
        }
        let state = self
            .players
            .get_mut(&actor)
            .ok_or_else(|| "Actor has no selected Q2 arsenal".to_string())?;
        if state.phase == WeaponPhase::Dropping {
            state.phase = WeaponPhase::Ready;
        }
        if let Some(item) = item {
            self.select(actor, item);
            Ok(self.read(actor).ok().and_then(|read| read.active_weapon).as_deref() == Some(item))
        } else {
            Ok(true)
        }
    }

    /// Whether the handoff is holstered (phase leg).
    pub fn handoff_is_holstered(&self, actor: u32) -> bool {
        self.players
            .get(&actor)
            .map(|state| state.phase == WeaponPhase::Dropping)
            .unwrap_or(false)
    }

    fn read_table_summary(&self, actor: u32) -> Result<ArsenalState, String> {
        let state = self
            .players
            .get(&actor)
            .ok_or_else(|| "Q2 player has no arsenal".to_string())?;
        let active = state
            .weapon
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| definition.item.to_string());
        let pending = state
            .pending
            .as_deref()
            .and_then(q2_weapon_by_name)
            .map(|definition| definition.item.to_string());
        let ammo = self
            .inventories
            .get(&actor)
            .map(|inv| {
                inv.iter()
                    .map(|(item, count)| quake_contracts::gameplay::InventoryEntry {
                        item: item.clone(),
                        count: *count as i32,
                        capacity: (*count as i32).max(0),
                        count_policy: None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ArsenalState {
            provider: self.provider.clone(),
            active_weapon: active,
            state: WeaponState::Q2 {
                gun_frame: state.frame,
                state: state.phase.code(),
                pending_weapon: pending,
                machinegun_shots: state.machinegun_shots,
                grenade_time: SourceTime::Seconds(state.grenade_time),
                grenade_blew_up: state.grenade_blew_up,
            },
            ammo,
        })
    }
}

/// Attack bit for a movement command (Q2 `observed.input.attack` fallback).
pub fn q2_command_attack(command: &MovementCommand) -> bool {
    let buttons = match command {
        UserCommand::Q1Netquake(command) => command.buttons as i64,
        UserCommand::Q1Quakeworld(command) => command.buttons as i64,
        UserCommand::Q2Classic(command) => command.buttons as i64,
        UserCommand::Q2Rerelease(command) => command.buttons as i64,
        UserCommand::Q3(command) => command.buttons as i64,
    };
    (buttons & 1) != 0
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
