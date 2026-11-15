// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mapped ammo regeneration.
//! Port of `Q3MappedAmmoRegeneration` from
//! `src/app/bootstrap/simulation/arsenal/q3-ammo-regen.ts`:
//! independent destination counters driven by actual primary
//! Team Arena timer steps.

use std::collections::{HashMap, HashSet};

use quake_content::q3_weapon_items::Q3_WEAPON_ITEMS;
use quake_contracts::identity::{same_actor, ActorId, OwnedActor};
use quake_contracts::pickups::PickupSupplyProfile;
use quake_persistence::save_image::{SavedActorId, saved_actor_id};
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use serde_json::{json, Value};

/// Q3 original ammo regeneration rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3AmmoRegenerationRule {
    pub weapon: i32,
    pub max: i32,
    pub increment: i32,
    pub time: i32,
}

/// `ammoRegeneration` in Team Arena client effects.
pub fn q3_ammo_regeneration_rule(weapon: i32) -> Result<Q3AmmoRegenerationRule, String> {
    let rule = match weapon {
        2 => Q3AmmoRegenerationRule { weapon, max: 50, increment: 4, time: 1000 },
        3 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 1500 },
        4 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 2000 },
        5 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 1750 },
        6 => Q3AmmoRegenerationRule { weapon, max: 50, increment: 5, time: 1500 },
        7 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 1750 },
        8 => Q3AmmoRegenerationRule { weapon, max: 50, increment: 5, time: 1500 },
        9 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 4000 },
        11 => Q3AmmoRegenerationRule { weapon, max: 10, increment: 1, time: 1250 },
        12 => Q3AmmoRegenerationRule { weapon, max: 5, increment: 1, time: 2000 },
        13 => Q3AmmoRegenerationRule { weapon, max: 100, increment: 5, time: 1000 },
        _ => return Err("Weapon has no original Ammo Regen rule".to_string()),
    };
    Ok(rule)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3MappedAmmoTimer {
    pub item: String,
    pub source: String,
    pub rule: Q3AmmoRegenerationRule,
    pub elapsed_milliseconds: i32,
}

pub trait Q3MappedAmmoInventory {
    fn ammo_count(&self, actor: &ActorId, item: &str) -> Option<i32>;

    fn set_ammo_count(&mut self, actor: &ActorId, item: &str, count: i32) -> Result<(), String>;
}

pub struct Q3MappedAmmoRegeneration {
    pub profile: PickupSupplyProfile,
    bindings: Vec<Q3MappedBinding>,
    timers: HashMap<ActorId, Vec<Q3MappedAmmoTimer>>,
    closed: bool,
}

#[derive(Clone, Debug)]
struct Q3MappedBinding {
    item: String,
    source: String,
    rule: Q3AmmoRegenerationRule,
}

impl Q3MappedAmmoRegeneration {
    /// `Q3MappedAmmoRegeneration` constructor.
    pub fn new(profile: PickupSupplyProfile) -> Result<Self, String> {
        let mut seen = HashSet::new();
        let mut bindings = Vec::new();
        for owner in &profile.ammo_owners {
            if !seen.insert(owner.item.clone()) {
                return Err("Periodic ammo pool has multiple owners".to_string());
            }
            let source = Q3_WEAPON_ITEMS
                .iter()
                .find(|entry| entry.ammo == Some(owner.source.as_str()))
                .ok_or_else(|| "Periodic ammo rule requires original source ammunition".to_string())?;
            bindings.push(Q3MappedBinding {
                item: owner.item.clone(),
                source: owner.source.clone(),
                rule: q3_ammo_regeneration_rule(source.weapon)?,
            });
        }
        Ok(Self {
            profile,
            bindings,
            timers: HashMap::new(),
            closed: false,
        })
    }

    pub fn remove_actor(&mut self, actor: &ActorId) {
        self.timers.remove(actor);
    }

    pub fn timers(
        &mut self,
        actor: &OwnedActor,
        inventory: &dyn Q3MappedAmmoInventory,
    ) -> Result<&[Q3MappedAmmoTimer], String> {
        if self.closed {
            return Err("Mapped ammo timer owner is closed".to_string());
        }
        if self.timers.contains_key(actor.id()) {
            let timers = self.timers.get(actor.id()).unwrap();
            return Ok(timers);
        }
        let mut timers: Vec<Q3MappedAmmoTimer> = self
            .bindings
            .iter()
            .map(|binding| Q3MappedAmmoTimer {
                item: binding.item.clone(),
                source: binding.source.clone(),
                rule: binding.rule,
                elapsed_milliseconds: 0,
            })
            .collect();
        for timer in &timers {
            if inventory.ammo_count(actor.id(), &timer.item).is_none() {
                return Err("Mapped ammo pool is not admitted by the selected inventory".to_string());
            }
        }
        self.timers.insert(actor.id().clone(), timers);
        Ok(self.timers.get(actor.id()).unwrap())
    }

    pub fn stored(&mut self, actor: &ActorId, weapon: i32, value: i32) {
        if let Some(timers) = self.timers.get_mut(actor) {
            for timer in timers {
                if timer.rule.weapon == weapon {
                    timer.elapsed_milliseconds = value;
                }
            }
        }
    }

    pub fn step(
        &mut self,
        actor: &OwnedActor,
        milliseconds: i32,
        inventory: &mut dyn Q3MappedAmmoInventory,
    ) -> Result<(), String> {
        let timers = self.timers(actor, inventory)?.to_vec();
        for timer in timers {
            let count = inventory
                .ammo_count(actor.id(), &timer.item)
                .ok_or_else(|| "Mapped ammo pool is not admitted by the selected inventory".to_string())?;
            let result = step_q3_ammo_regeneration(&timer.rule, count, timer.elapsed_milliseconds, milliseconds);
            if result.count.is_some() {
                let count = result.count.unwrap();
                inventory.set_ammo_count(actor.id(), &timer.item, count)?;
            }
            self.stored(actor.id(), timer.rule.weapon, result.milliseconds);
        }
        Ok(())
    }

    pub fn capture(&mut self, actors: &[OwnedActor], inventory: &dyn Q3MappedAmmoInventory) -> Result<Value, String> {
        let mut actor_rows = Vec::new();
        for actor in actors {
            let timers = self.timers(actor, inventory)?;
            actor_rows.push(json!({
                "actor": {
                    "slot": actor.id().slot(),
                    "generation": actor.id().generation(),
                },
                "timers": timers.iter().map(|timer| json!({
                    "item": timer.item,
                    "source": timer.source,
                    "elapsedMilliseconds": timer.elapsed_milliseconds,
                })).collect::<Vec<_>>(),
            }));
        }
        Ok(json!({
            "profile": self.profile.id,
            "actors": actor_rows,
        }))
    }

    pub fn restore(
        &mut self,
        value: Option<&Value>,
        actors: &[OwnedActor],
        inventory: &dyn Q3MappedAmmoInventory,
        resolve_saved: &dyn Fn(SavedActorId) -> Option<OwnedActor>,
    ) -> Result<(), SaveFormatError> {
        let Some(value) = value else {
            return SaveReader::with_path(&Value::Null, "q3.mapped-ammo").fail("Mapped ammo checkpoint is missing");
        };
        let reader = SaveReader::with_path(value, "q3.mapped-ammo");
        if reader.raw() == Some(&Value::Null) {
            return reader.fail("Mapped ammo checkpoint is missing");
        }
        let profile = reader.field("profile")?.string()?;
        if profile != self.profile.id {
            return reader.fail("Mapped ammo profile differs from selected supply");
        }
        let mut remaining: Vec<OwnedActor> = actors.to_vec();
        let actor_items = match reader.field("actors")?.raw() {
            Some(Value::Array(items)) => items.clone(),
            _ => return reader.field("actors")?.fail("expected an array"),
        };
        for (index, item) in actor_items.iter().enumerate() {
            let saved = SaveReader::with_path(item, &format!("q3.mapped-ammo.actors[{index}]"));
            let saved_actor = quake_persistence::q1_foundation::read_saved_actor(&saved.field("actor")?)?;
            let actor = resolve_saved(saved_actor)
                .ok_or_else(|| SaveFormatError {
                    path: "q3.mapped-ammo.actors".to_string(),
                    message: "Mapped ammo actor is missing or duplicated".to_string(),
                })?;
            let position = remaining.iter().position(|candidate| same_actor(candidate.id(), actor.id()));
            if position.is_none() {
                return Err(SaveFormatError {
                    path: "q3.mapped-ammo.actors".to_string(),
                    message: "Mapped ammo actor is missing or duplicated".to_string(),
                });
            }
            let actor = remaining.remove(position.unwrap());
            let timers = self
                .timers(&actor, inventory)
                .map(|timers| timers.to_vec())
                .map_err(|error| SaveFormatError {
                    path: "q3.mapped-ammo.actors".to_string(),
                    message: error,
                })?;
            let mut unused: Vec<bool> = vec![true; timers.len()];
            let timer_items = match saved.field("timers")?.raw() {
                Some(Value::Array(items)) => items.clone(),
                _ => return saved.field("timers")?.fail("expected an array"),
            };
            for timer_item in &timer_items {
                let entry = SaveReader::with_path(timer_item, "q3.mapped-ammo.actors[].timers[]");
                let item = entry.field("item")?.string()?;
                let source = entry.field("source")?.string()?;
                let position = timers
                    .iter()
                    .position(|timer| timer.item == item && timer.source == source);
                if position.is_none() {
                    return entry.fail("Mapped ammo pool or original rule differs from selected supply");
                }
                let position = position.unwrap();
                if !unused[position] {
                    return entry.fail("Mapped ammo pool or original rule differs from selected supply");
                }
                unused[position] = false;
                let elapsed = entry.field("elapsedMilliseconds")?.integer(0)?;
                let rule = timers[position].rule;
                self.validate_elapsed(&entry, elapsed, rule)?;
                self.stored(actor.id(), rule.weapon, elapsed as i32);
            }
            if unused.iter().any(|value| *value) {
                return Err(SaveFormatError {
                    path: "q3.mapped-ammo.actors".to_string(),
                    message: "Saved mapped ammo pool is missing".to_string(),
                });
            }
        }
        if !remaining.is_empty() {
            return reader.fail("Saved mapped ammo actor is missing");
        }
        Ok(())
    }

    fn validate_elapsed(&self, reader: &SaveReader<'_>, value: i64, rule: Q3AmmoRegenerationRule) -> Result<(), SaveFormatError> {
        if !(0..rule.time as i64).contains(&value) {
            return reader.fail("Invalid original ammo regeneration counter");
        }
        Ok(())
    }

    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.timers.clear();
        }
    }
}

/// `stepQ3AmmoRegeneration`.
pub fn step_q3_ammo_regeneration(
    rule: &Q3AmmoRegenerationRule,
    count: i32,
    milliseconds: i32,
    milliseconds_delta: i32,
) -> StepQ3AmmoRegenerationResult {
    let mut elapsed = milliseconds.wrapping_add(milliseconds_delta);
    if count >= rule.max {
        elapsed = 0;
    }
    if elapsed < rule.time {
        return StepQ3AmmoRegenerationResult {
            milliseconds: elapsed,
            count: None,
        };
    }
    while elapsed >= rule.time {
        elapsed -= rule.time;
    }
    StepQ3AmmoRegenerationResult {
        milliseconds: elapsed,
        count: Some(count.saturating_add(rule.increment).min(rule.max)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepQ3AmmoRegenerationResult {
    pub milliseconds: i32,
    pub count: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair};

    fn profile() -> PickupSupplyProfile {
        PickupSupplyProfile {
            id: "q3:team-arena".to_string(),
            ammo: Vec::new(),
            weapon_owners: Vec::new(),
            ammo_owners: vec![PickupOwnerPair {
                item: "q3:team-arena-ammo/shotgun".to_string(),
                source: "q3:ammo/shotgun".to_string(),
            }],
            weapons: Vec::new(),
        }
    }

    struct Inventory {
        counts: HashMap<ActorId, HashMap<String, i32>>,
    }

    impl Q3MappedAmmoInventory for Inventory {
        fn ammo_count(&self, actor: &ActorId, item: &str) -> Option<i32> {
            self.counts.get(actor).and_then(|counts| counts.get(item).copied())
        }

        fn set_ammo_count(&mut self, actor: &ActorId, item: &str, count: i32) -> Result<(), String> {
            self.counts
                .entry(actor.clone())
                .or_default()
                .insert(item.to_string(), count);
            Ok(())
        }
    }

    #[test]
    fn step_rule_resets_at_cap_and_advances() {
        let rule = q3_ammo_regeneration_rule(3).unwrap();
        let capped = step_q3_ammo_regeneration(&rule, rule.max, 1000, 1000);
        assert_eq!(capped.milliseconds, 0);
        assert_eq!(capped.count, None);
        let advanced = step_q3_ammo_regeneration(&rule, 9, 1000, 1000);
        assert_eq!(advanced.milliseconds, 500);
        assert_eq!(advanced.count, Some(10));
    }

    #[test]
    fn timers_step_through_inventory() {
        let owner = create_identity_owner("q3-ammo-regen");
        let actor = owner.owned_actor(owner.actor(1, 1), "q3".to_string());
        let mut regen = Q3MappedAmmoRegeneration::new(profile()).unwrap();
        let mut inventory = Inventory { counts: HashMap::new() };
        inventory
            .set_ammo_count(actor.id(), "q3:team-arena-ammo/shotgun", 9)
            .unwrap();
        regen.timers(&actor, &inventory).unwrap();
        regen.stored(actor.id(), 3, 1000);
        regen.step(&actor, 500, &mut inventory).unwrap();
        assert_eq!(inventory.ammo_count(actor.id(), "q3:team-arena-ammo/shotgun"), Some(10));
        assert_eq!(regen.timers(&actor, &inventory).unwrap()[0].elapsed_milliseconds, 0);
    }

    #[test]
    fn capture_and_restore_round_trip() {
        let owner = create_identity_owner("q3-ammo-regen-checkpoint");
        let actor = owner.owned_actor(owner.actor(1, 1), "q3".to_string());
        let mut regen = Q3MappedAmmoRegeneration::new(profile()).unwrap();
        let mut inventory = Inventory { counts: HashMap::new() };
        inventory
            .set_ammo_count(actor.id(), "q3:team-arena-ammo/shotgun", 9)
            .unwrap();
        regen.timers(&actor, &inventory).unwrap();
        regen.stored(actor.id(), 3, 1000);
        let checkpoint = regen.capture(std::slice::from_ref(&actor), &inventory).unwrap();
        let mut restored = Q3MappedAmmoRegeneration::new(profile()).unwrap();
        let checkpoint_ref = checkpoint;
        restored
            .restore(Some(&checkpoint_ref), std::slice::from_ref(&actor), &inventory, &|saved| {
                if saved.slot == actor.id().slot() as i64 && saved.generation == actor.id().generation() as i64 {
                    Some(actor.clone())
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(restored.timers(&actor, &inventory).unwrap()[0].elapsed_milliseconds, 1000);
    }
}
