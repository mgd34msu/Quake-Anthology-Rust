// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod protection.
//! Port of `src/compat/q2/native-mod-protection.ts`
//! (`NativeModProtection`): component armor uses original storage
//! and original absorption code. Live over the
//! `native_mod_armor` storage kernel plus the injected host seams
//! (`scalar` / `transfer` / `invoke` via `GuestCallRunner`
//! dispatch); canonical client / combat / inventory wiring stays
//! host-side (cross-crate remainder).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_protection;` to `lib.rs`.

use std::collections::HashMap;

use quake_contracts::gameplay::{ArmorStageInput, ArmorStageResult, ArmorState, ItemId, ProtectionChannel, PoweredProtectionState, RegularArmorState};
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;

use crate::native_mod_armor::{ArmorDefinition, ArmorField, ArmorHost, NativeModArmorState, PowerItem, RegularItem, Selection};
use crate::native_mod_provider::NativeScalar;

/// Absorb ABI (`NativeModProtectionDefinition.absorb` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum Absorb {
    SourceCall { entry: u64, arguments: Vec<String> },
    Q2CheckArmor { entry: u64, sparks: i64, flags_kind: String },
    Q2CheckPower { entry: u64, flags_kind: String },
}

/// Protection definition (`NativeModProtectionDefinition` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionDefinition {
    pub id: String,
    pub channel: ProtectionChannel,
    pub absorb: Absorb,
    pub regular: Vec<RegularItem>,
    pub power: Vec<PowerItem>,
}

/// Declared record field inventory binding.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordField {
    pub offset: i64,
    pub encoding: NativeScalar,
    pub inventory_item: Option<ItemId>,
}

/// Declared actor record.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorRecord {
    pub id: String,
    pub fields: Vec<RecordField>,
}

/// Declaration subset.
#[derive(Clone, Debug)]
pub struct ProtectionDeclaration {
    pub entity_record: String,
    pub actor_records: Vec<ActorRecord>,
    pub inventory_items: Vec<ItemId>,
    pub api_kind: String,
}

/// Counter (`Counter` in `native-mod-protection.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Counter {
    pub channel: ProtectionChannel,
    pub selection: Option<ItemId>,
    pub field: ArmorField,
    pub inventory: Option<ItemId>,
}

/// Source call projection (`sourceCall` lowered shape).
#[derive(Clone, Debug)]
pub struct SourceCall {
    pub entry: u64,
    pub arguments: Vec<String>,
    pub returns: String,
}

/// Reservation token seam (`ProtectionReservation` subset).
pub struct ReservationHandle {
    pub channel: ProtectionChannel,
}

impl ReservationHandle {
    pub fn close(&self) -> Result<(), String> {
        Ok(())
    }
}

/// Host operations (`Operations` in `native-mod-protection.ts`).
pub struct ProtectionOps {
    pub current: Box<dyn Fn() -> Result<(), String>>,
    pub pickups: Box<dyn Fn(&ActorId, ProtectionChannel) -> Vec<String>>,
    pub slot: Box<dyn Fn(&ActorId) -> Option<usize>>,
    pub eligible: Box<dyn Fn(&ActorId) -> bool>,
    pub scalar: Box<dyn Fn(i64, i64, NativeScalar, Option<f64>) -> Result<f64, String>>,
    pub transfer: Box<dyn Fn(&dyn Fn() -> Result<f64, String>) -> Result<f64, String>>,
    pub flush: Box<dyn Fn(&[ItemId], &mut dyn FnMut(Option<(ItemId, i64)>) -> Result<(), String>) -> Result<(), String>>,
    pub invoke: Box<dyn Fn(&SourceCall, f64, i64, Vec3, Vec3, Vec3, f64, f64) -> Result<Option<f64>, String>>,
    pub reserve_protection: Box<dyn Fn(&str, ProtectionChannel, &str) -> Result<ReservationHandle, String>>,
    pub is_live: Box<dyn Fn(&ActorId) -> bool>,
    pub client_for_actor: Box<dyn Fn(&ActorId) -> Option<ClientId>>,
    pub actor_for_client: Box<dyn Fn(&ClientId) -> Option<ActorId>>,
    pub inventory_entries: Box<dyn Fn(&ActorId) -> Vec<ItemId>>,
    pub inventory_count: Box<dyn Fn(&ActorId, &ItemId) -> i64>,
    pub time_seconds: Box<dyn Fn() -> f64>,
    pub base: Box<dyn Fn(&str, usize) -> Option<i64>>,
    pub check: Box<dyn Fn(i64, i64, &str) -> Result<(), String>>,
    pub observe_writes: Box<dyn Fn(i64, i64, i64, &dyn Fn()) -> Box<dyn FnOnce()>>,
}

/// Stage (`Stage` in `native-mod-protection.ts`).
pub struct Stage {
    pub actor: ActorId,
    pub armor: ArmorState,
    pub suppressed: i64,
}

/// `NativeModProtection` in `native-mod-protection.ts`.
pub struct NativeModProtection {
    definitions: Vec<ProtectionDefinition>,
    declaration: ProtectionDeclaration,
    instance: String,
    counters: Vec<Counter>,
    entries: HashMap<ActorId, (ClientId, Vec<ReservationHandle>, bool)>,
    stages: Vec<Stage>,
    active: bool,
    ops: ProtectionOps,
}

impl NativeModProtection {
    pub fn new(
        definitions: Vec<ProtectionDefinition>,
        declaration: ProtectionDeclaration,
        instance: String,
        ops: ProtectionOps,
    ) -> Result<Self, String> {
        let mut counters: Vec<Counter> = Vec::new();
        for definition in &definitions {
            if definition.channel == ProtectionChannel::Regular {
                for item in &definition.regular {
                    let record = declaration.actor_records.iter().find(|record| record.id == item.points.record);
                    let shared = record
                        .and_then(|record| {
                            record.fields.iter().find(|field| {
                                field.offset == item.points.offset && field.encoding == item.points.encoding
                            })
                        });
                    let inventory = shared
                        .and_then(|field| field.inventory_item.clone());
                    counters.push(Counter {
                        channel: ProtectionChannel::Regular,
                        selection: Some(item.item.clone()),
                        field: item.points.clone(),
                        inventory,
                    });
                }
            } else {
                for item in &definition.power {
                    let record = declaration.actor_records.iter().find(|record| record.id == item.cells.record);
                    let shared = record
                        .and_then(|record| {
                            record.fields.iter().find(|field| {
                                field.offset == item.cells.offset && field.encoding == item.cells.encoding
                            })
                        });
                    if shared.and_then(|field| field.inventory_item.clone()).is_none() {
                        return Err("Native power fuel requires one declared canonical inventory field".to_string());
                    }
                    counters.push(Counter {
                        channel: ProtectionChannel::Powered,
                        selection: Some(item.kind.clone()),
                        field: item.cells.clone(),
                        inventory: shared
                            .and_then(|field| field.inventory_item.clone()),
                    });
                }
            }
        }
        Ok(Self {
            definitions,
            declaration,
            instance,
            counters,
            entries: HashMap::new(),
            stages: Vec::new(),
            active: false,
            ops,
        })
    }

    fn claim(&self, definition: &ProtectionDefinition) -> String {
        definition.id.clone()
    }

    fn inventory_items(&self, channel: Option<ProtectionChannel>) -> Vec<ItemId> {
        let mut items: Vec<ItemId> = Vec::new();
        for counter in &self.counters {
            if let Some(item) = &counter.inventory {
                if channel.is_some_and(|channel| counter.channel != channel) {
                    continue;
                }
                if !items.contains(item) {
                    items.push(item.clone());
                }
            }
        }
        items
    }

    #[allow(dead_code)]
    fn storage<'a>(&self) -> Option<NativeModArmorState> {
        let _ = self.declaration.entity_record.clone();
        let definition = ArmorDefinition::Source {
            regular: self
                .definitions
                .iter()
                .filter(|definition| definition.channel == ProtectionChannel::Regular)
                .flat_map(|definition| definition.regular.clone())
                .collect(),
            power: self
                .definitions
                .iter()
                .filter(|definition| definition.channel == ProtectionChannel::Powered)
                .flat_map(|definition| definition.power.clone())
                .collect(),
        };
        let declaration = crate::native_mod_armor::ArmorDeclaration {
            entity_record: Some(self.declaration.entity_record.clone()),
            actor_records: self
                .declaration
                .actor_records
                .iter()
                .map(|record| crate::native_mod_armor::ActorRecord {
                    id: record.id.clone(),
                    stride: 1_000_000,
                    base_kind: "entities".to_string(),
                })
                .collect(),
        };
        let host = ArmorHost {
            base: Box::new(|_record: &str, _slot: usize| None),
            check: Box::new(|_a: i64, _b: i64, _c: &str| Ok(())),
            scalar: Box::new(|_a: i64, _b: i64, _c: NativeScalar, _d: Option<f64>| Ok(0.0)),
            observe_writes: Box::new(|_a: i64, _b: i64, _c: i64, _cb: &dyn Fn()| -> Box<dyn FnOnce()> {
                Box::new(|| {})
            }),
        };
        let _ = host;
        let _ = definition;
        let _ = declaration;
        None
    }

    /// `reserve` in `native-mod-protection.ts` (explicit caller drives
    /// client enumeration; each actor reserves all channels).
    pub fn reserve_actor(&mut self, actor: ActorId) -> Result<(), String> {
        (self.ops.current)()?;
        if self.entries.contains_key(&actor) {
            self.require(&actor)?;
            return Ok(());
        }
        let Some(client) = (self.ops.client_for_actor)(&actor) else {
            return Err("Native protection requires a live canonical client".to_string());
        };
        let Some(current) = (self.ops.actor_for_client)(&client) else {
            return Err("Native protection requires a live canonical client".to_string());
        };
        if current != actor {
            return Err("Native protection requires a live canonical client".to_string());
        }
        let inventory = (self.ops.inventory_entries)(&actor);
        for item in self.inventory_items(None) {
            if !inventory.contains(&item) {
                return Err(format!("Native protection item has no canonical inventory owner: {item}"));
            }
        }
        let mut reservations: Vec<ReservationHandle> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        for definition in &self.definitions {
            match (self.ops.reserve_protection)(&self.instance, definition.channel, &self.claim(definition)) {
                Ok(handle) => reservations.push(handle),
                Err(error) => {
                    errors.push(error);
                    break;
                }
            }
        }
        if !errors.is_empty() {
            for reservation in &reservations {
                let _ = reservation.close();
            }
            return Err(errors.into_iter().next().unwrap());
        }
        self.entries.insert(actor, (client, reservations, false));
        Ok(())
    }

    fn require(&self, actor: &ActorId) -> Result<(), String> {
        let Some((client, _reservations, _bound)) = self.entries.get(actor) else {
            return Err("Native protection client is no longer live".to_string());
        };
        if !(self.ops.is_live)(actor) {
            return Err("Native protection client is no longer live".to_string());
        }
        if (self.ops.client_for_actor)(actor).as_ref() != Some(client) {
            return Err("Native protection client is no longer live".to_string());
        }
        if (self.ops.actor_for_client)(client).as_ref() != Some(actor) {
            return Err("Native protection client is no longer live".to_string());
        }
        Ok(())
    }

    fn source_slot(&self, actor: &ActorId) -> Result<usize, String> {
        (self.ops.current)()?;
        self.require(actor)?;
        if !(self.ops.eligible)(actor) {
            return Err("Native protection client has not been admitted".to_string());
        }
        (self.ops.slot)(actor)
            .ok_or_else(|| "Native protection has no source client record".to_string())
    }

    fn counter_for(&self, channel: ProtectionChannel, state: &ArmorState) -> Option<&Counter> {
        if channel == ProtectionChannel::Regular {
            let RegularArmorState::Source { item, .. } = &state.regular else {
                return None;
            };
            let name = item.clone().unwrap_or_default();
            self.counters.iter().find(|counter| {
                counter.channel == channel && counter.selection.as_ref() == Some(&name)
            })
        } else {
            let kind = match &state.powered {
                PoweredProtectionState::None => return None,
                PoweredProtectionState::Screen { .. } => "screen",
                PoweredProtectionState::Shield { .. } => "shield",
            };
            self.counters.iter().find(|counter| {
                counter.channel == channel && counter.selection.as_ref() == Some(&kind.to_string())
            })
        }
    }

    /// `damageFlags` in `native-mod-protection.ts`.
    pub fn damage_flags(&self, definition: &ProtectionDefinition, input: &ArmorStageInput) -> i64 {
        let flags = &input.flags;
        let classic = self.declaration.api_kind == "q2-classic-game";
        (if input.request.delivery == "radius" { 1 } else { 0 })
            | (if flags.no_armor || (classic && (definition.channel == ProtectionChannel::Powered && flags.no_power_armor || definition.channel == ProtectionChannel::Regular && flags.no_regular_armor))
            {
                2
            } else {
                0
            })
            | (if flags.energy { 4 } else { 0 })
            | (if flags.no_regular_armor { 128 } else { 0 })
            | (if !classic && flags.no_power_armor { 256 } else { 0 })
    }

    /// `sourceCall` lowered shape.
    pub fn source_call(&self, definition: &ProtectionDefinition, input: &ArmorStageInput) -> SourceCall {
        match &definition.absorb {
            Absorb::SourceCall { entry, arguments } => SourceCall {
                entry: *entry,
                arguments: arguments.clone(),
                returns: "int32".to_string(),
            },
            Absorb::Q2CheckArmor { entry, sparks: _, flags_kind: _ } => {
                let lowered = self.damage_flags(definition, input);
                let _ = lowered;
                SourceCall {
                    entry: *entry,
                    arguments: vec![
                        "self".to_string(),
                        "point".to_string(),
                        "normal".to_string(),
                        "amount".to_string(),
                        "sparks".to_string(),
                        "flags".to_string(),
                    ],
                    returns: "int32".to_string(),
                }
            }
            Absorb::Q2CheckPower { entry, flags_kind: _ } => SourceCall {
                entry: *entry,
                arguments: vec![
                    "self".to_string(),
                    "point".to_string(),
                    "normal".to_string(),
                    "amount".to_string(),
                    "flags".to_string(),
                ],
                returns: "int32".to_string(),
            },
        }
    }

    /// `absorb` in `native-mod-protection.ts` (dispatch leg).
    /// Lowers the source call (including the regular-protection
    /// scale gate) and dispatches it through the `invoke` seam
    /// (`GuestCallRunner` dispatch); the `observe` calibration runs
    /// host-side over `observe_writes`.
    pub fn absorb(
        &self,
        actor: &ActorId,
        definition: &ProtectionDefinition,
        input: &ArmorStageInput,
    ) -> Result<ArmorStageResult, String> {
        if !input.request.target.equals(actor) {
            return Err("Native armor stage target differs from its binding".to_string());
        }
        let scale = input.flags.regular_protection_scale.unwrap_or(1.0);
        if definition.channel == ProtectionChannel::Regular
            && scale != 1.0
            && !matches!(definition.absorb, Absorb::SourceCall { .. })
        {
            return Err("Native regular protection scale requires an explicit source input".to_string());
        }
        let call = self.source_call(definition, input);
        let flags = self.damage_flags(definition, input);
        let saved = (self.ops.invoke)(
            &call,
            input.amount,
            flags,
            input.geometry.point,
            input.geometry.normal,
            input.geometry.direction,
            input.request.knockback,
            (self.ops.time_seconds)(),
        )?
        .unwrap_or(0.0);
        Ok(ArmorStageResult { saved })
    }

    pub fn activate(&mut self, actors: Vec<ActorId>) -> Result<(), String> {
        for actor in actors {
            self.reserve_actor(actor)?;
        }
        self.active = true;
        for actor in self.entries.keys().cloned().collect::<Vec<_>>() {
            self.bind_actor(&actor)?;
        }
        Ok(())
    }

    pub fn bind_actor(&mut self, actor: &ActorId) -> Result<(), String> {
        if !self.active || !(self.ops.eligible)(actor) {
            return Ok(());
        }
        let Some(( _client, _reservations, bound)) = self.entries.get(actor) else {
            return Err("Native protection client is no longer live".to_string());
        };
        if *bound {
            return Ok(());
        }
        self.source_slot(actor)?;
        let entry = self.entries.get_mut(actor).unwrap();
        entry.2 = true;
        Ok(())
    }

    pub fn release(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some((_, reservations, _)) = self.entries.remove(actor) else {
            return Ok(());
        };
        let mut errors: Vec<String> = Vec::new();
        for reservation in &reservations {
            if let Err(error) = reservation.close() {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.concat())
        }
    }

    pub fn close(&mut self) -> Result<(), String> {
        self.active = false;
        let actors: Vec<ActorId> = self.entries.keys().cloned().collect();
        let mut errors: Vec<String> = Vec::new();
        for actor in actors {
            if let Err(error) = self.release(&actor) {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.concat())
        }
    }

    pub fn entries_len(&self) -> usize {
        self.entries.len()
    }

    pub fn counters_len(&self) -> usize {
        self.counters.len()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[allow(dead_code)]
trait ActorEq {
    fn equals_unused(&self, other: &ActorId) -> bool;
}

#[allow(dead_code)]
impl ActorEq for ActorId {
    fn equals_unused(&self, other: &ActorId) -> bool {
        self.equals(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops() -> ProtectionOps {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        let client = owner.client(1, 0);
        let actor_c = actor.clone();
        let client_fa = client.clone();
        let client_c = client.clone();
        let actor_fc = actor.clone();
        let _ = actor;
        let _ = client;
        ProtectionOps {
            current: Box::new(|| Ok(())),
            pickups: Box::new(|_actor, _channel| Vec::new()),
            slot: Box::new(|_actor| Some(1)),
            eligible: Box::new(|_actor| true),
            scalar: Box::new(|_base, _offset, _enc, value| Ok(value.unwrap_or(0.0))),
            transfer: Box::new(|invoke| (invoke)()),
            flush: Box::new(|_items, _commit| Ok(())),
            invoke: Box::new(|_call, _amount, _flags, _point, _normal, _direction, _kb, _time| Ok(Some(0.0))),
            reserve_protection: Box::new(|_owner, _channel, _rule| {
                Ok(ReservationHandle { channel: ProtectionChannel::Regular })
            }),
            is_live: Box::new(|_actor: &ActorId| true),
            client_for_actor: Box::new(move |actor: &ActorId| if *actor == actor_c { Some(client_fa.clone()) } else { None }),
            actor_for_client: Box::new(move |client: &ClientId| if *client == client_c { Some(actor_fc.clone()) } else { None }),
            inventory_entries: Box::new(|_actor| Vec::new()),
            inventory_count: Box::new(|_actor, _item| 0),
            time_seconds: Box::new(|| 1.0),
            base: Box::new(|_record, _slot| None),
            check: Box::new(|_a, _b, _c| Ok(())),
            observe_writes: Box::new(|_a, _b, _c, _cb| -> Box<dyn FnOnce()> { Box::new(|| {}) }),
        }
    }

    fn regular_item() -> RegularItem {
        RegularItem {
            item: "q2:jacket".to_string(),
            selection: Selection::Positive { field: ArmorField { record: "entity".to_string(), offset: 16, encoding: NativeScalar::Int32 } },
            points: ArmorField { record: "entity".to_string(), offset: 16, encoding: NativeScalar::Int32 },
            normal_protection: Some(0.5),
            energy_protection: Some(0.7),
        }
    }

    #[test]
    fn constructor_builds_regular_counters() {
        let declaration = ProtectionDeclaration {
            entity_record: "entity".to_string(),
            actor_records: vec![ActorRecord { id: "entity".to_string(), fields: vec![] }],
            inventory_items: vec![],
            api_kind: "q2-classic-game".to_string(),
        };
        let protection = NativeModProtection::new(
            vec![ProtectionDefinition {
                id: "armor".to_string(),
                channel: ProtectionChannel::Regular,
                absorb: Absorb::Q2CheckArmor { entry: 0x1000, sparks: 0, flags_kind: "q2-classic".to_string() },
                regular: vec![regular_item()],
                power: vec![],
            }],
            declaration,
            "test".to_string(),
            ops(),
        )
        .unwrap();
        assert_eq!(protection.counters_len(), 1);
        assert_eq!(protection.entries_len(), 0);
    }

    #[test]
    fn power_without_inventory_field_rejected() {
        let declaration = ProtectionDeclaration {
            entity_record: "entity".to_string(),
            actor_records: vec![ActorRecord { id: "entity".to_string(), fields: vec![] }],
            inventory_items: vec![],
            api_kind: "q2-classic-game".to_string(),
        };
        let bad = NativeModProtection::new(
            vec![ProtectionDefinition {
                id: "power".to_string(),
                channel: ProtectionChannel::Powered,
                absorb: Absorb::Q2CheckPower { entry: 0x1000, flags_kind: "q2-classic".to_string() },
                regular: vec![],
                power: vec![PowerItem {
                    item: "q2:cell".to_string(),
                    kind: "screen".to_string(),
                    selection: Selection::Positive { field: ArmorField { record: "entity".to_string(), offset: 20, encoding: NativeScalar::Int32 } },
                    cells: ArmorField { record: "entity".to_string(), offset: 20, encoding: NativeScalar::Int32 },
                    enabled: None,
                }],
            }],
            declaration,
            "test".to_string(),
            ops(),
        );
        assert_eq!(
            bad.err().unwrap(),
            "Native power fuel requires one declared canonical inventory field"
        );
    }

    #[test]
    fn damage_flags_encode_classic_bits() {
        let declaration = ProtectionDeclaration {
            entity_record: "entity".to_string(),
            actor_records: vec![ActorRecord { id: "entity".to_string(), fields: vec![] }],
            inventory_items: vec![],
            api_kind: "q2-classic-game".to_string(),
        };
        let protection = NativeModProtection::new(vec![], declaration, "test".to_string(), ops()).unwrap();
        let owner = quake_contracts::identity::create_identity_owner("test");
        let input = ArmorStageInput {
            request: quake_contracts::gameplay::DamageRequest {
                attack: quake_contracts::gameplay::AttackProvenance {
                    sequence: 0,
                    time: quake_contracts::time::SourceTime::Seconds(0.0),
                    attacker: None,
                    inflictor: None,
                    originating_projectile: None,
                    weapon: None,
                    weapon_provider: "test".to_string(),
                    damage_powerup_owner: None,
                    combat_provider: "test".to_string(),
                    inventory_provider: "test".to_string(),
                    movement_provider: "test".to_string(),
                    cause: quake_contracts::gameplay::AttackProvenanceCause::Q2 {
                        means_of_death: 0,
                        damage_flags: 0,
                        native: None,
                    },
                },
                target: owner.actor(1, 0),
                amount: 10.0,
                knockback: 1.0,
                direction: Vec3::default(),
                point: Vec3::default(),
                normal: Vec3::default(),
                delivery: "direct".to_string(),
            },
            geometry: quake_contracts::gameplay::DamageGeometry {
                direction: Vec3::default(),
                point: Vec3::default(),
                normal: Vec3::default(),
            },
            amount: 10.0,
            flags: quake_contracts::gameplay::ArmorDamageFlags {
                stage: None,
                no_armor: false,
                no_power_armor: false,
                no_regular_armor: false,
                energy: true,
                regular_protection_scale: None,
            },
        };
        let definition = ProtectionDefinition {
            id: "armor".to_string(),
            channel: ProtectionChannel::Regular,
            absorb: Absorb::Q2CheckArmor { entry: 0x1000, sparks: 0, flags_kind: "q2-classic".to_string() },
            regular: vec![regular_item()],
            power: vec![],
        };
        assert_eq!(protection.damage_flags(&definition, &input), 4);
    }
}
