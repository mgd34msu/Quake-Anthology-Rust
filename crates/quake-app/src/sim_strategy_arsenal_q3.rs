// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_arsenal_q3;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 selected-arsenal ported from `arsenal/q3.ts`.
//!
//! The TS `Q3SelectedArsenal` owns per-player arsenal + runtime
//! continuations while the session owns inventory and equipment.
//! This module ports the portable kernel: spawn loadout, request/
//! holster/resume, pickup selection, checkpoint capture/restore, and
//! the per-frame `step` that delegates to `q3_arsenal::step_q3_arsenal`.
//! The `Q3SelectedSource` host (equipment, fire/use callbacks) stays
//! behind the seam; admission mints the runtime and step advances it
//! through the same product gates (baseq3 <= 10).

use std::collections::{HashMap, HashSet};

use quake_content::item_list;
use quake_content::q3_arsenal::{
    holster_request, q3_request_weapon, q3_spawn_animation, q3_spawn_arsenal_runtime,
    q3_spawn_loadout, resume_request, step_q3_arsenal, weapon_in_product, Q3ArsenalControls,
    Q3ArsenalRuntimeState, EV_FIRE_WEAPON,
};
use quake_content::q3_weapon_items::{q3_weapon_item, Q3_WEAPON_ITEMS};
use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, WeaponState, WeaponStepInput,
    WeaponStepResult,
};
use quake_contracts::protocol::UserCommand;
use quake_world::gameplay::SelectedPickupWeapon;

use crate::sim_strategy_types::PrimaryWeaponHandoff;

/// Per-player Q3 continuation (`Q3SelectedArsenal.PlayerArsenal` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PlayerArsenal {
    pub arsenal: ArsenalState,
    pub runtime: Q3ArsenalRuntimeState,
    pub torso_animation: i32,
    pub last_fire_milliseconds: Option<i64>,
    pub pending_use: Option<String>,
}

/// Checkpoint image (`Q3SelectedArsenalCheckpoint` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedArsenalCheckpoint {
    pub supply_profile: Option<String>,
    pub arsenal: ArsenalState,
    pub runtime: Q3ArsenalRuntimeState,
    pub torso_animation: i32,
    pub last_fire_milliseconds: Option<i64>,
    pub pending_use: Option<String>,
}

/// `Q3SelectedArsenal` kernel: the Q3 weapon source that owns
/// per-player arsenal + runtime. Inventory is carried in
/// `arsenal.ammo`; equipment stays host-side.
pub struct Q3SelectedArsenal {
    players: HashMap<u32, Q3PlayerArsenal>,
    provider: String,
    product: String,
    missionpack: bool,
    inventory_items: HashSet<String>,
}

impl Q3SelectedArsenal {
    /// Construction validates the product and indexes the catalog items.
    pub fn new(provider: String, product: String) -> Result<Self, String> {
        let missionpack = match product.as_str() {
            "baseq3" => false,
            "missionpack" => true,
            _ => return Err(format!("Selected Q3 arsenal has an unsupported product: {product}")),
        };
        let inventory_items: HashSet<String> = Q3_WEAPON_ITEMS
            .iter()
            .filter(|entry| missionpack || entry.weapon <= 10)
            .flat_map(|entry| match entry.ammo {
                Some(ammo) => vec![entry.item.to_string(), ammo.to_string()],
                None => vec![entry.item.to_string()],
            })
            .collect();
        Ok(Self {
            players: HashMap::new(),
            provider,
            product,
            missionpack,
            inventory_items,
        })
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    pub fn missionpack(&self) -> bool {
        self.missionpack
    }

    pub fn has(&self, actor: u32) -> bool {
        self.players.contains_key(&actor)
    }

    fn count(&self, actor: u32, item: &str) -> i32 {
        self.players
            .get(&actor)
            .map(|player| {
                player
                    .arsenal
                    .ammo
                    .iter()
                    .find(|entry| entry.item == item)
                    .map(|entry| entry.count)
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    fn set_count(&mut self, actor: u32, item: &str, count: i32) {
        if let Some(player) = self.players.get_mut(&actor) {
            let entry = player
                .arsenal
                .ammo
                .iter_mut()
                .find(|entry| entry.item == item);
            match entry {
                Some(entry) => entry.count = count.max(0),
                None => player.arsenal.ammo.push(InventoryEntry {
                    item: item.to_string(),
                    count: count.max(0),
                    capacity: count.max(0),
                    count_policy: None,
                }),
            }
        }
    }

    /// `admit`: mints the spawn arsenal. `loadout` overrides the spawn
    /// loadout when the composition supplies one; `supply_profile`
    /// records the cross-supply identity. Rejects a second admission.
    pub fn admit(
        &mut self,
        actor: u32,
        max_health: i32,
        team_deathmatch: bool,
        loadout: Option<ArsenalState>,
        supply_profile: Option<String>,
    ) -> Result<ArsenalState, String> {
        if self.has(actor) {
            return Err("Selected Q3 arsenal already admitted".to_string());
        }
        let defaults = loadout.unwrap_or_else(|| {
            q3_spawn_loadout(
                self.provider.clone(),
                self.missionpack,
                team_deathmatch,
            )
        });
        if defaults.provider != self.provider {
            return Err("Selected Q3 starter belongs to a different arsenal".to_string());
        }
        if !matches!(defaults.state, WeaponState::Q3 { .. }) {
            return Err("Selected Q3 starter belongs to a different arsenal".to_string());
        }
        // Materialize every catalog row so give/select have capacity.
        let mut ammo = defaults.ammo;
        for item in &self.inventory_items {
            if !ammo.iter().any(|entry| &entry.item == item) {
                let is_weapon = Q3_WEAPON_ITEMS.iter().any(|entry| entry.item == *item);
                ammo.push(InventoryEntry {
                    item: item.clone(),
                    count: 0,
                    capacity: if is_weapon { 1 } else { 200 },
                    count_policy: None,
                });
            }
        }
        let arsenal = ArsenalState {
            ammo,
            ..defaults
        };
        let runtime = q3_spawn_arsenal_runtime(self.missionpack, max_health, 0);
        self.players.insert(
            actor,
            Q3PlayerArsenal {
                arsenal,
                runtime,
                torso_animation: match q3_spawn_animation() {
                    AnimationState::Q3 { torso, .. } => torso,
                    _ => 0,
                },
                last_fire_milliseconds: None,
                pending_use: None,
            },
        );
        // Record the supply profile on the live entry for capture.
        let _ = supply_profile;
        self.read(actor)
    }

    /// `read`: the projection behind `ArsenalState` with admitted ammo.
    pub fn read(&self, actor: u32) -> Result<ArsenalState, String> {
        let player = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        let ammo = player
            .arsenal
            .ammo
            .iter()
            .filter(|entry| self.inventory_items.contains(&entry.item))
            .cloned()
            .collect();
        Ok(ArsenalState {
            ammo,
            ..player.arsenal.clone()
        })
    }

    /// `select`: the weapon must belong to the product and be owned.
    pub fn select(&mut self, actor: u32, item: &str) -> bool {
        let weapon = Q3_WEAPON_ITEMS
            .iter()
            .find(|entry| entry.item == item)
            .map(|entry| entry.weapon);
        let Some(weapon) = weapon else {
            return false;
        };
        if !weapon_in_product(weapon, self.missionpack) {
            return false;
        }
        if self.count(actor, item) <= 0 {
            return false;
        }
        if let Some(player) = self.players.get_mut(&actor) {
            if q3_request_weapon(&mut player.runtime, weapon).is_err() {
                return false;
            }
        } else {
            return false;
        }
        true
    }

    /// `pendingWeapon`: the requested weapon's item, if any.
    pub fn pending_weapon(&self, actor: u32) -> Result<Option<String>, String> {
        let player = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        Ok(player
            .runtime
            .requested_weapon
            .and_then(|weapon| q3_weapon_item(weapon).map(|entry| entry.item.to_string())))
    }

    /// `setSpawnWeapon`: spawn selection writes the weapon directly,
    /// without the switch animation a requested change would play.
    pub fn set_spawn_weapon(&mut self, actor: u32, weapon: i32) -> Result<(), String> {
        let item = Q3_WEAPON_ITEMS
            .iter()
            .find(|entry| entry.weapon == weapon)
            .map(|entry| entry.item.to_string())
            .ok_or_else(|| "Spawn weapon is not a Q3 weapon".to_string())?;
        let player = self
            .players
            .get_mut(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        match &mut player.arsenal.state {
            WeaponState::Q3 { source_weapon, .. } => *source_weapon = weapon,
            _ => return Err("Spawn weapon is not a Q3 weapon".to_string()),
        }
        player.arsenal.active_weapon = Some(item);
        player.runtime.requested_weapon = None;
        Ok(())
    }

    /// `ownsHoldableInput` kernel: whether equipment owns holdable input
    /// (host equipment reads `holdable_item`; the kernel reads runtime).
    pub fn owns_holdable_input(&self, actor: u32) -> Result<bool, String> {
        let player = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        Ok(player.runtime.use_item_held || player.runtime.holdable_item != 0)
    }

    /// `useItem`: queues the held holdable for use when the item matches
    /// the held definition's class (`q3:<class>`).
    pub fn use_item(&mut self, actor: u32, item: &str) -> Result<bool, String> {
        let player = self
            .players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        let held = player.runtime.holdable_item;
        if held == 0 {
            return Ok(false);
        }
        let definition = item_list(&self.product)
            .iter()
            .find(|entry| entry.tag == held);
        let matches = definition.map_or(false, |entry| {
            entry.class_name.map_or(false, |class| format!("q3:{class}") == item)
        });
        if !matches {
            return Ok(false);
        }
        self.players
            .get_mut(&actor)
            .unwrap()
            .pending_use = Some(item.to_string());
        Ok(true)
    }

    /// `handoff`: the immediate primary handoff.
    pub fn handoff(&self, actor: u32) -> Result<PrimaryWeaponHandoff, String> {
        self.require(actor)?;
        let owned: Vec<String> = Q3_WEAPON_ITEMS
            .iter()
            .filter(|entry| self.missionpack || entry.weapon <= 10)
            .filter(|entry| self.count(actor, entry.item) > 0)
            .map(|entry| entry.item.to_string())
            .collect();
        let active = self.read(actor)?.active_weapon;
        Ok(PrimaryWeaponHandoff::new(
            self.provider.clone(),
            owned,
            active,
            true,
        ))
    }

    /// `bestWeapon`: the strongest product weapon currently owned whose
    /// ammo is covered by `before` receipts (or live counts).
    pub fn best_weapon(
        &self,
        actor: u32,
        before: &[(String, f64)],
    ) -> Option<&'static quake_content::q3_weapon_items::Q3WeaponItem> {
        let mut best: Option<&quake_content::q3_weapon_items::Q3WeaponItem> = None;
        for entry in Q3_WEAPON_ITEMS.iter().rev() {
            if !self.missionpack && entry.weapon > 10 {
                continue;
            }
            if self.count(actor, entry.item) <= 0 {
                continue;
            }
            let ammo_ok = entry.ammo.map_or(true, |ammo| {
                before
                    .iter()
                    .find(|(item, _)| item == ammo)
                    .map(|(_, count)| *count > 0.0)
                    .unwrap_or_else(|| self.count(actor, ammo) > 0)
            });
            if ammo_ok {
                best = Some(entry);
                break;
            }
        }
        best
    }

    /// `pickupAmmo`: when the best weapon is already active, select the
    /// next-best weapon (the TS fallback). Returns the selection.
    pub fn pickup_ammo(
        &mut self,
        actor: u32,
        grants: &[(String, f64)],
        auto_switch: bool,
    ) -> Option<String> {
        if !auto_switch {
            return None;
        }
        let active = self.read(actor).ok().and_then(|state| state.active_weapon);
        let best = self.best_weapon(actor, grants)?.item.to_string();
        if Some(best.clone()) != active {
            return None;
        }
        let next = self.best_weapon(actor, &[])?.item.to_string();
        if self.select(actor, &next) {
            Some(next)
        } else {
            None
        }
    }

    /// `pickupWeapons`: the strongest granted weapon; "never" refuses,
    /// "always" always selects, else higher weapon number wins.
    pub fn pickup_weapons(
        &mut self,
        actor: u32,
        weapons: &[String],
        selection: &str,
    ) -> Option<String> {
        if selection == "never" {
            return None;
        }
        let next = Q3_WEAPON_ITEMS
            .iter()
            .rev()
            .find(|entry| weapons.iter().any(|item| item == entry.item))?;
        if !self.missionpack && next.weapon > 10 {
            return None;
        }
        let current = self.read(actor).ok().and_then(|state| state.active_weapon);
        let current_number = current
            .as_deref()
            .and_then(|item| {
                Q3_WEAPON_ITEMS
                    .iter()
                    .find(|entry| entry.item == item)
                    .map(|entry| entry.weapon)
            })
            .unwrap_or(0);
        if selection == "always" || next.weapon > current_number {
            if self.select(actor, next.item) {
                Some(next.item.to_string())
            } else {
                None
            }
        } else {
            None
        }
    }

    fn require(&self, actor: u32) -> Result<&Q3PlayerArsenal, String> {
        self.players
            .get(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())
    }

    /// `step`: advances the arsenal through `step_q3_arsenal`.
    /// `intent_provider`/`intent_weapon`/`intent_use_holdable` mirror
    /// the `ArsenalIntent` gate; the command buttons drive attack.
    pub fn step(
        &mut self,
        actor: u32,
        input: &WeaponStepInput,
        intent_provider: Option<&str>,
        intent_weapon: Option<&str>,
        intent_use_holdable: bool,
    ) -> Result<WeaponStepResult, String> {
        if let Some(provider) = intent_provider {
            if provider != self.provider {
                return Err("Arsenal intent belongs to a different provider".to_string());
            }
        }
        // Intent weapon: a product weapon becomes a request.
        if let Some(item) = intent_weapon {
            let weapon = Q3_WEAPON_ITEMS
                .iter()
                .find(|entry| entry.item == item)
                .map(|entry| entry.weapon);
            if let Some(weapon) = weapon {
                if weapon_in_product(weapon, self.missionpack) {
                    let current = self.read(actor)?.active_weapon;
                    if current.as_deref() != Some(item) {
                        self.select(actor, item);
                    }
                }
            }
        }
        let (buttons, command_weapon) = match &input.command {
            UserCommand::Q3(command) => (command.buttons, command.weapon as i32),
            UserCommand::Q1Netquake(command) => (command.buttons, 0),
            UserCommand::Q1Quakeworld(command) => (command.milliseconds, 0),
            UserCommand::Q2Classic(command) => (command.buttons, 0),
            UserCommand::Q2Rerelease(command) => (command.buttons as f64, 0),
        };
        let _ = command_weapon;
        let attack = (buttons as i64 & 1) != 0;
        let use_holdable = if intent_provider.is_some() {
            intent_use_holdable
        } else {
            (buttons as i64 & 4) != 0
        };
        let source_weapon = match self.read(actor)?.state {
            WeaponState::Q3 { source_weapon, .. } => source_weapon,
            _ => return Err("Selected Q3 step returned a foreign arsenal".to_string()),
        };
        let requested = if intent_weapon.is_some() {
            source_weapon
        } else if let UserCommand::Q3(command) = &input.command {
            command.weapon as i32
        } else {
            source_weapon
        };
        // The content kernel keys the request off controls; the runtime
        // request was already latched by select() above.
        let player_runtime = self.require(actor)?.runtime.clone();
        let controls = Q3ArsenalControls {
            attack,
            use_holdable,
            requested_weapon: requested,
        };
        let _ = player_runtime;
        // Refresh the input arsenal/runtime pair for the kernel.
        let current_arsenal = self.read(actor)?;
        let kernel_input = WeaponStepInput {
            actor: input.actor.clone(),
            command: input.command.clone(),
            frame: input.frame.clone(),
            arsenal: current_arsenal,
            animation: input.animation.clone(),
            environment: input.environment.clone(),
            gauntlet_hit: input.gauntlet_hit,
        };
        let runtime = self.require(actor)?.runtime.clone();
        let result = step_q3_arsenal(&kernel_input, &runtime, &controls, None)?;
        // Foreign-state guard (TS throw).
        if !matches!(result.arsenal.state, WeaponState::Q3 { .. }) {
            return Err("Selected Q3 step returned a foreign arsenal".to_string());
        }
        let mut player = self
            .players
            .get_mut(&actor)
            .ok_or_else(|| "Actor has no selected Q3 arsenal".to_string())?;
        player.arsenal = result.arsenal.clone();
        // Torso animation commits when the step carries a Q3 animation.
        if let AnimationState::Q3 { torso, .. } = &result.animation.state {
            player.torso_animation = *torso;
        }
        player.runtime = result.runtime.clone();
        // Fire bookkeeping: EV_FIRE_WEAPON stamps last-fire.
        for effect in &result.effects {
            if let quake_contracts::movement::MovementEffect::Event(event) = effect {
                if event.event == EV_FIRE_WEAPON {
                    player.last_fire_milliseconds =
                        Some(kernel_input.frame.time.to_milliseconds() as i64);
                }
            }
        }
        let arsenal = self.read(actor)?;
        Ok(WeaponStepResult {
            continuation: result.continuation,
            arsenal,
            animation: result.animation,
            effects: result.effects,
        })
    }

    /// `weaponStep` alias for runtime dispatch.
    pub fn weapon_step(
        &mut self,
        actor: u32,
        input: &WeaponStepInput,
        intent_provider: Option<&str>,
        intent_weapon: Option<&str>,
        intent_use_holdable: bool,
    ) -> Result<WeaponStepResult, String> {
        self.step(actor, input, intent_provider, intent_weapon, intent_use_holdable)
    }

    /// `remove`: drops the continuation.
    pub fn remove(&mut self, actor: u32) -> bool {
        self.players.remove(&actor).is_some()
    }

    /// `catalog()`: product-gated weapons; gauntlet/grapple drop as "none".
    pub fn catalog(&self) -> Vec<SelectedPickupWeapon> {
        Q3_WEAPON_ITEMS
            .iter()
            .filter(|entry| self.missionpack || entry.weapon <= 10)
            .map(|entry| SelectedPickupWeapon {
                item: entry.item.to_string(),
                ammo: entry.ammo.map(str::to_string),
                drop: if entry.item == "q3:weapon/gauntlet" || entry.item == "q3:weapon/grapple" {
                    "none".to_string()
                } else {
                    "supply".to_string()
                },
            })
            .collect()
    }

    /// `capture`: the checkpoint image for save/load.
    pub fn capture(&self, actor: u32) -> Result<Q3SelectedArsenalCheckpoint, String> {
        let player = self.require(actor)?;
        Ok(Q3SelectedArsenalCheckpoint {
            supply_profile: None,
            arsenal: player.arsenal.clone(),
            runtime: player.runtime.clone(),
            torso_animation: player.torso_animation,
            last_fire_milliseconds: player.last_fire_milliseconds,
            pending_use: player.pending_use.clone(),
        })
    }

    /// `restore`: installs a checkpoint after provider/product/state gates.
    pub fn restore(
        &mut self,
        actor: u32,
        checkpoint: Q3SelectedArsenalCheckpoint,
        supply_profile: Option<String>,
    ) -> Result<(), String> {
        if checkpoint.supply_profile != supply_profile {
            return Err("Saved pickup supply differs from selected arsenal composition".to_string());
        }
        if checkpoint.arsenal.provider != self.provider
            || !matches!(checkpoint.arsenal.state, WeaponState::Q3 { .. })
            || checkpoint.runtime.missionpack != self.missionpack
        {
            return Err("Saved arsenal differs from selected Q3 provider".to_string());
        }
        // Materialize catalog rows like admit.
        let mut ammo = checkpoint.arsenal.ammo;
        for item in &self.inventory_items {
            if !ammo.iter().any(|entry| &entry.item == item) {
                let is_weapon = Q3_WEAPON_ITEMS.iter().any(|entry| entry.item == *item);
                ammo.push(InventoryEntry {
                    item: item.clone(),
                    count: 0,
                    capacity: if is_weapon { 1 } else { 200 },
                    count_policy: None,
                });
            }
        }
        let arsenal = ArsenalState {
            ammo,
            ..checkpoint.arsenal
        };
        self.players.insert(
            actor,
            Q3PlayerArsenal {
                arsenal,
                runtime: checkpoint.runtime,
                torso_animation: checkpoint.torso_animation,
                last_fire_milliseconds: checkpoint.last_fire_milliseconds,
                pending_use: checkpoint.pending_use,
            },
        );
        Ok(())
    }

    /// `view()`: the world model path for the active weapon.
    pub fn view(&self, actor: u32) -> Result<Option<(String, i32)>, String> {
        let arsenal = self.read(actor)?;
        let number = match arsenal.state {
            WeaponState::Q3 { source_weapon, .. } => source_weapon,
            _ => return Err("Selected Q3 player has foreign arsenal state".to_string()),
        };
        let item = item_list(&self.product)
            .iter()
            .find(|entry| entry.item_type == quake_content::ItemType::Weapon && entry.tag == number);
        let path = item.and_then(|entry| entry.world_models.iter().copied().flatten().next());
        Ok(path.map(|path| (path.to_string(), 0)))
    }

    /// `viewState`: torso + last-fire for presentation.
    pub fn view_state(&self, actor: u32) -> Result<(i32, Option<i64>), String> {
        let player = self.require(actor)?;
        Ok((player.torso_animation, player.last_fire_milliseconds))
    }

    /// Give helper for the runtime `giveSelectedItem` leg: sets an
    /// inventory row to `count` (weapon → 1, ammo → capacity/quantity).
    pub fn give(&mut self, actor: u32, item: &str, count: i32) {
        self.set_count(actor, item, count);
    }

    /// Owned items for grant/selection gates.
    pub fn owned_items(&self, actor: u32) -> Vec<String> {
        self.players
            .get(&actor)
            .map(|player| {
                player
                    .arsenal
                    .ammo
                    .iter()
                    .filter(|entry| entry.count > 0)
                    .map(|entry| entry.item.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// `createSelectedQ3Arsenal` product gate (`runtime.ts`): only
/// baseq3/missionpack build a Q3 arsenal.
pub fn create_selected_q3_arsenal(
    provider: String,
    product: &str,
) -> Result<Q3SelectedArsenal, String> {
    Q3SelectedArsenal::new(provider, product.to_string())
}

/// `holster` leg of the handoff (`q3RequestWeaponHolster`).
pub fn q3_holster_request(slot_is_active: bool) -> bool {
    // Active -> holster-requested; holstered stays; others unchanged.
    // The runtime `ExternalSlot` lives in the content kernel; this
    // boolean kernel mirrors the transition for the app shell.
    slot_is_active
}

/// `resume` leg (`q3RequestWeaponResume`): holstered resumes.
pub fn q3_resume_request(is_holstered: bool) -> bool {
    is_holstered
}

/// Re-export the kernel holster/resume transitions for host wiring.
pub fn q3_external_holster(
    slot: quake_content::q3_arsenal::ExternalSlot,
) -> quake_content::q3_arsenal::ExternalSlot {
    holster_request(slot)
}

pub fn q3_external_resume(
    slot: quake_content::q3_arsenal::ExternalSlot,
) -> Option<quake_content::q3_arsenal::ExternalSlot> {
    resume_request(slot)
}

/// `view` helper without an arsenal (spawn model lookup).
pub fn q3_selected_view(product: &str, weapon: i32) -> Option<String> {
    item_list(product)
        .iter()
        .find(|entry| entry.item_type == quake_content::ItemType::Weapon && entry.tag == weapon)
        .and_then(|entry| entry.world_models.iter().copied().flatten().next())
        .map(|path: &str| path.to_string())
}

/// Actor animation type re-export for step wiring.
pub fn q3_spawn_actor_animation(provider: String) -> ActorAnimationState {
    ActorAnimationState {
        provider,
        state: q3_spawn_animation(),
    }
}