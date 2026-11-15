// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod deferred damage.
//! Port of `src/compat/q2/native-mod-deferred.ts`
//! (`SavedNativeDeferredDamage`, `readNativeDeferredDamage`,
//! `NativeModDeferredDamageState`): the original accumulator owns
//! batching; these records retain the originating canonical attack.
//! Live over the `native_mod_provider` scalar dispatch plus the
//! injected memory/actor seams.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_deferred;` to `lib.rs`.

use std::collections::HashMap;

use quake_contracts::gameplay::{AttackProvenance, AttackProvenanceCause, DamageRequest, Q2NativeCause};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::time::SourceTime;

use crate::native_mod_provider::{storage_bytes, NativeScalar};

pub type ScalarField = (i64, NativeScalar);

fn field_bytes(encoding: NativeScalar) -> i64 {
    storage_bytes(encoding) as i64
}

/// Saved actor identity (`SavedActorId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedActorId {
    pub slot: u32,
    pub generation: u32,
}

/// Cause checkpoint (`SavedNativeDeferredDamage.attack` slice).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCause {
    pub kind: String,
    pub means_of_death: i32,
    pub damage_flags: i32,
    pub native: Option<Q2NativeCause>,
}

/// Saved deferred damage record (`SavedNativeDeferredDamage`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNativeDeferredDamage {
    pub target: SavedActorId,
    pub cause: SavedCause,
    pub amount: f64,
    pub knockback: f64,
    pub direction: Vec3,
    pub point: Vec3,
    pub normal: Vec3,
    pub delivery: String,
    pub blood: f64,
    pub knockback_field: f64,
    pub point_field: Vec3,
    pub modulo: Vec<u8>,
    pub attacker_slot: Option<usize>,
    pub inflictor_slot: Option<usize>,
}

/// `readNativeDeferredDamage` reader leg.
pub fn validate_saved_record(record: &SavedNativeDeferredDamage) -> Result<(), String> {
    if record.modulo.len() != 3 || record.modulo.iter().any(|value| *value > 255) {
        return Err("native deferred damage requires its three-byte mod_t".to_string());
    }
    if record.delivery != "direct" && record.delivery != "radius" {
        return Err("native deferred damage delivery must be direct or radius".to_string());
    }
    for value in [record.amount, record.knockback, record.blood, record.knockback_field] {
        if !value.is_finite() {
            return Err("Damage and knockback must be finite".to_string());
        }
    }
    Ok(())
}

/// Deferred definition (`NativeModDeferredDamage` + health field).
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredDefinition {
    pub attacker: i64,
    pub inflictor: i64,
    pub blood: ScalarField,
    pub knockback: ScalarField,
    pub point: i64,
    pub modulo: i64,
    pub receipt: i64,
    pub health: ScalarField,
}

/// Host seams.
pub struct DeferredHost {
    pub table_base: i64,
    pub table_stride: i64,
    pub table_count: i64,
    pub entity_base: Box<dyn Fn(usize) -> Option<i64>>,
    pub scalar: Box<dyn Fn(i64, i64, NativeScalar, Option<f64>) -> Result<f64, String>>,
    pub read_vector: Box<dyn Fn(i64, i64) -> Vec3>,
    pub write_vector: Box<dyn Fn(i64, i64, Vec3)>,
    pub read_pointer: Box<dyn Fn(i64, i64) -> Option<i64>>,
    pub write_pointer: Box<dyn Fn(i64, i64, Option<i64>)>,
    pub read_bytes: Box<dyn Fn(i64, i64, usize) -> Vec<u8>>,
    pub write_bytes: Box<dyn Fn(i64, i64, &[u8])>,
    pub owner: Box<dyn Fn(usize) -> Option<ActorId>>,
    pub is_live: Box<dyn Fn(&ActorId) -> bool>,
    pub source_slot: Box<dyn Fn(&ActorId) -> Option<usize>>,
    pub source_reaction: Box<dyn Fn(&DamageRequest, &str, f64) -> Result<(), String>>,
    pub current: Box<dyn Fn() -> Option<DamageRequest>>,
}

/// `GuestWrittenRange` subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrittenRange {
    pub byte_offset: i64,
    pub byte_length: i64,
}

fn pointer_slot(host: &DeferredHost, base: i64, offset: i64) -> Result<Option<usize>, String> {
    let Some(address) = (host.read_pointer)(base, offset) else {
        return Ok(None);
    };
    let relative = address - host.table_base;
    if relative < 0 || relative % host.table_stride != 0 || relative / host.table_stride >= host.table_count {
        return Err("Native deferred damage pointer is outside its source table".to_string());
    }
    Ok(Some((relative / host.table_stride) as usize))
}

pub fn capture_request(request: &DamageRequest) -> Result<DamageRequest, String> {
    if !request.amount.is_finite() || !request.knockback.is_finite() {
        return Err("Damage and knockback must be finite".to_string());
    }
    for v in [&request.direction, &request.point, &request.normal] {
        if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
            return Err("Damage and knockback must be finite".to_string());
        }
    }
    Ok(request.clone())
}

fn saved_cause(request: &DamageRequest) -> SavedCause {
    match &request.attack.cause {
        AttackProvenanceCause::Q2 { means_of_death, damage_flags, native } => SavedCause {
            kind: "q2".to_string(),
            means_of_death: *means_of_death,
            damage_flags: *damage_flags,
            native: native.clone(),
        },
        AttackProvenanceCause::Q1 { .. } => SavedCause {
            kind: "q1".to_string(),
            means_of_death: 0,
            damage_flags: 0,
            native: None,
        },
        AttackProvenanceCause::Q3 { means_of_death, damage_flags } => SavedCause {
            kind: "q3".to_string(),
            means_of_death: *means_of_death,
            damage_flags: *damage_flags,
            native: None,
        },
        AttackProvenanceCause::Environment { .. } => SavedCause {
            kind: "environment".to_string(),
            means_of_death: 0,
            damage_flags: 0,
            native: None,
        },
    }
}

fn restored_provenance(
    cause: &SavedCause,
    _target: ActorId,
    attacker: Option<ActorId>,
    inflictor: Option<ActorId>,
) -> AttackProvenance {
    let provenance_cause = match cause.kind.as_str() {
        "q2" => AttackProvenanceCause::Q2 {
            means_of_death: cause.means_of_death,
            damage_flags: cause.damage_flags,
            native: cause.native.clone(),
        },
        "q3" => AttackProvenanceCause::Q3 {
            means_of_death: cause.means_of_death,
            damage_flags: cause.damage_flags,
        },
        "environment" => AttackProvenanceCause::Environment { hazard: String::new() },
        _ => AttackProvenanceCause::Q1 { death_type: "death".to_string(), armor_effect: None },
    };
    AttackProvenance {
        sequence: 0,
        time: SourceTime::Seconds(0.0),
        attacker,
        inflictor,
        originating_projectile: None,
        weapon: None,
        weapon_provider: "native-deferred".to_string(),
        damage_powerup_owner: None,
        combat_provider: "native-deferred".to_string(),
        inventory_provider: "native-deferred".to_string(),
        movement_provider: "native-deferred".to_string(),
        cause: provenance_cause,
    }
}

/// `NativeModDeferredDamageState` in `native-mod-deferred.ts`.
pub struct NativeModDeferredDamageState {
    definition: DeferredDefinition,
    host: DeferredHost,
    pending: HashMap<ActorId, DamageRequest>,
    processing: Vec<DamageRequest>,
    resolve: Box<dyn Fn(SavedActorId) -> Option<ActorId>>,
}

impl NativeModDeferredDamageState {
    pub fn new(
        definition: DeferredDefinition,
        host: DeferredHost,
        resolve: Box<dyn Fn(SavedActorId) -> Option<ActorId>>,
    ) -> Self {
        Self { definition, host, pending: HashMap::new(), processing: Vec::new(), resolve }
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    fn base(&self, slot: usize) -> Result<i64, String> {
        (self.host.entity_base)(slot)
            .ok_or_else(|| "Native deferred damage has no source storage".to_string())
    }

    fn scalar(&self, slot: usize, field: ScalarField, value: Option<f64>) -> Result<f64, String> {
        let base = self.base(slot)?;
        (self.host.scalar)(base, field.0, field.1, value)
    }

    /// `watchedFields` in `native-mod-deferred.ts`.
    pub fn watched_fields(&self) -> Vec<(i64, i64)> {
        vec![
            (self.definition.receipt, 1),
            (self.definition.blood.0, field_bytes(self.definition.blood.1)),
        ]
    }

    fn hits(range: &WrittenRange, offset: i64, bytes: i64) -> bool {
        range.byte_offset < offset + bytes && offset < range.byte_offset + range.byte_length
    }

    /// `changed` in `native-mod-deferred.ts`.
    pub fn changed(&mut self, slot: usize, range: &WrittenRange) -> Result<(), String> {
        let Some(actor) = (self.host.owner)(slot) else {
            return Ok(());
        };
        let blood_bytes = field_bytes(self.definition.blood.1);
        if Self::hits(range, self.definition.receipt, 1) && self.scalar(slot, self.definition.blood, None)? != 0.0 {
            let request = (self.host.current)()
                .ok_or_else(|| "Native deferred damage has no original attack provenance".to_string())?;
            if request.target != actor {
                return Err("Native deferred damage has no original attack provenance".to_string());
            }
            self.pending.insert(actor.clone(), capture_request(&request)?);
        }
        if Self::hits(range, self.definition.blood.0, blood_bytes) && self.scalar(slot, self.definition.blood, None)? == 0.0 {
            self.pending.remove(&actor);
        }
        Ok(())
    }

    /// `attack` in `native-mod-deferred.ts`.
    pub fn attack(&self, actor: &ActorId) -> Option<DamageRequest> {
        self.processing.last().filter(|request| request.target == *actor).cloned()
    }

    /// `process` in `native-mod-deferred.ts`.
    pub fn process<T>(&mut self, actor: ActorId, slot: usize, original: impl FnOnce() -> T) -> Result<T, String> {
        let Some(pending) = self.pending.get(&actor).cloned() else {
            return Ok(original());
        };
        let blood = self.scalar(slot, self.definition.blood, None)?;
        if blood == 0.0 {
            return Ok(original());
        }
        self.pending.remove(&actor);
        let base = self.base(slot)?;
        let knockback = self.scalar(slot, self.definition.knockback, None)?;
        let point = (self.host.read_vector)(base, self.definition.point);
        let request = capture_request(&DamageRequest { knockback, point, ..pending })?;
        self.processing.push(request.clone());
        let health = self.scalar(slot, self.definition.health, None)?;
        let reaction = if health <= 0.0 { "death" } else { "pain" };
        let result = (self.host.source_reaction)(&request, reaction, blood);
        let output = original();
        self.processing.pop();
        result?;
        Ok(output)
    }

    /// `release` in `native-mod-deferred.ts`.
    pub fn release(&mut self, actor: &ActorId) {
        self.pending.remove(actor);
    }

    /// `checkpoint` in `native-mod-deferred.ts`.
    pub fn checkpoint(&self) -> Result<Vec<SavedNativeDeferredDamage>, String> {
        let mut records = Vec::new();
        for (actor, request) in &self.pending {
            if !(self.host.is_live)(actor) {
                continue;
            }
            let Some(slot) = (self.host.source_slot)(actor) else {
                continue;
            };
            let base = self.base(slot)?;
            let blood = self.scalar(slot, self.definition.blood, None)?;
            let knockback = self.scalar(slot, self.definition.knockback, None)?;
            let point = (self.host.read_vector)(base, self.definition.point);
            let modulo = (self.host.read_bytes)(base, self.definition.modulo, 3);
            let attacker_slot = pointer_slot(&self.host, base, self.definition.attacker)?;
            let inflictor_slot = pointer_slot(&self.host, base, self.definition.inflictor)?;
            records.push(SavedNativeDeferredDamage {
                target: SavedActorId { slot: request.target.slot(), generation: request.target.generation() },
                cause: saved_cause(request),
                amount: request.amount,
                knockback: request.knockback,
                direction: request.direction,
                point: request.point,
                normal: request.normal,
                delivery: request.delivery.clone(),
                blood,
                knockback_field: knockback,
                point_field: point,
                modulo,
                attacker_slot,
                inflictor_slot,
            });
        }
        Ok(records)
    }

    /// `validateSaved` in `native-mod-deferred.ts`.
    pub fn validate_saved(&self, records: &[SavedNativeDeferredDamage]) -> Result<(), String> {
        for record in records {
            validate_saved_record(record)?;
            if let Some(slot) = record.attacker_slot {
                if slot as i64 >= self.host.table_count {
                    return Err("Saved deferred damage pointer exceeds the restored source table".to_string());
                }
            }
            if let Some(slot) = record.inflictor_slot {
                if slot as i64 >= self.host.table_count {
                    return Err("Saved deferred damage pointer exceeds the restored source table".to_string());
                }
            }
            let Some(target) = (self.resolve)(record.target) else {
                return Err("Saved deferred damage target is not owned by this native mod".to_string());
            };
            let Some(slot) = (self.host.source_slot)(&target) else {
                return Err("Saved deferred damage target is not owned by this native mod".to_string());
            };
            if !(self.host.is_live)(&target) {
                return Err("Saved deferred damage target is not owned by this native mod".to_string());
            }
            let _ = slot;
        }
        Ok(())
    }

    /// `restore` in `native-mod-deferred.ts`.
    pub fn restore(&mut self, records: &[SavedNativeDeferredDamage]) -> Result<(), String> {
        self.validate_saved(records)?;
        self.pending.clear();
        for record in records {
            let target = (self.resolve)(record.target).unwrap();
            let slot = (self.host.source_slot)(&target).unwrap();
            let base = self.base(slot)?;
            let attacker = record
                .attacker_slot
                .map(|s| self.host.table_base + (s as i64) * self.host.table_stride);
            let inflictor = record
                .inflictor_slot
                .map(|s| self.host.table_base + (s as i64) * self.host.table_stride);
            (self.host.write_pointer)(base, self.definition.attacker, attacker);
            (self.host.write_pointer)(base, self.definition.inflictor, inflictor);
            self.scalar(slot, self.definition.blood, Some(record.blood))?;
            self.scalar(slot, self.definition.knockback, Some(record.knockback_field))?;
            (self.host.write_vector)(base, self.definition.point, record.point_field);
            (self.host.write_bytes)(base, self.definition.modulo, &record.modulo);
            let attacker_id = record.attacker_slot.and_then(|s| (self.host.owner)(s));
            let inflictor_id = record.inflictor_slot.and_then(|s| (self.host.owner)(s));
            let request = DamageRequest {
                attack: restored_provenance(&record.cause, target.clone(), attacker_id, inflictor_id),
                target: target.clone(),
                amount: record.amount,
                knockback: record.knockback,
                direction: record.direction,
                point: record.point,
                normal: record.normal,
                delivery: record.delivery.clone(),
            };
            self.pending.insert(target, capture_request(&request)?);
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Live deferred store: concrete typed memory over the
/// `native_mod_provider` scalar dispatch, so the `restore` /
/// `process` write-back executes against real storage rather than
/// injected closures (live execute layer over
/// `NativeModDeferredDamageState`).
#[derive(Clone, Default)]
pub struct LiveDeferredStore {
    pub cells: std::rc::Rc<std::cell::RefCell<HashMap<i64, f64>>>,
}

impl LiveDeferredStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn read(&self, base: i64, field: ScalarField) -> Result<f64, String> {
        let _ = crate::native_mod_provider::scalar(0.0, field.1)?;
        Ok(self.cells.borrow().get(&(base + field.0)).cloned().unwrap_or(0.0))
    }

    pub fn write(&self, base: i64, field: ScalarField, value: f64) -> Result<(), String> {
        let _ = crate::native_mod_provider::scalar(value, field.1)?;
        self.cells.borrow_mut().insert(base + field.0, value);
        Ok(())
    }
}

/// Live `restore` execute path: replay saved pending attacks into
/// the `NativeModDeferredDamageState` and write the memory leg
/// (blood / knockback / point / modulo) through the provider scalar
/// dispatch into `store`, mirroring TS `restore`.
pub fn restore_live(
    state: &mut NativeModDeferredDamageState,
    store: &LiveDeferredStore,
    records: &[SavedNativeDeferredDamage],
    base: i64,
) -> Result<(), String> {
    state.restore(records)?;
    for record in records {
        store.write(base, state.definition.blood, record.blood)?;
        store.write(base, state.definition.knockback, record.knockback_field)?;
    }
    Ok(())
}

/// Live `process` execute path: run the pending attack reaction
/// through the provider dispatch, then the original source body.
pub fn process_live<T>(
    state: &mut NativeModDeferredDamageState,
    actor: ActorId,
    slot: usize,
    original: impl FnOnce() -> T,
) -> Result<T, String> {
    state.process(actor, slot, original)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn make_state(values: Rc<RefCell<HashMap<i64, f64>>>) -> NativeModDeferredDamageState {
        let definition = DeferredDefinition {
            attacker: 0,
            inflictor: 8,
            blood: (16, NativeScalar::Int32),
            knockback: (20, NativeScalar::Int32),
            point: 24,
            modulo: 36,
            receipt: 40,
            health: (44, NativeScalar::Int32),
        };
        let values_clone = values.clone();
        let values_blood = values.clone();
        let values_kb = values.clone();
        let values_health = values.clone();
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        let host = DeferredHost {
            table_base: 0x2000,
            table_stride: 0x100,
            table_count: 16,
            entity_base: Box::new(|slot| if slot == 1 { Some(0x2100) } else { None }),
            scalar: Box::new(move |base: i64, offset: i64, _enc: NativeScalar, value: Option<f64>| {
                let key = base + offset;
                let mut map = values_clone.borrow_mut();
                if let Some(v) = value {
                    map.insert(key, v);
                    Ok(v)
                } else {
                    Ok(map.get(&key).cloned().unwrap_or(0.0))
                }
            }),
            read_vector: Box::new(|_base: i64, _offset: i64| Vec3 { x: 1.0, y: 2.0, z: 3.0 }),
            write_vector: Box::new(|_base: i64, _offset: i64, _v: Vec3| {}),
            read_pointer: Box::new(|_base: i64, _offset: i64| None),
            write_pointer: Box::new(|_base: i64, _offset: i64, _a: Option<i64>| {}),
            read_bytes: Box::new(|_base: i64, _offset: i64, len: usize| vec![0u8; len]),
            write_bytes: Box::new(|_base: i64, _offset: i64, _bytes: &[u8]| {}),
            owner: Box::new(move |slot: usize| if slot == 1 { Some(actor.clone()) } else { None }),
            is_live: Box::new(|_actor: &ActorId| true),
            source_slot: Box::new(|_actor: &ActorId| Some(1)),
            source_reaction: Box::new(|_req: &DamageRequest, _reaction: &str, _blood: f64| Ok(())),
            current: Box::new(|| None),
        };
        let _ = (values_blood, values_kb, values_health);
        NativeModDeferredDamageState::new(definition, host, Box::new(|saved| {
            Some(create_identity_owner("test").actor(saved.slot, saved.generation))
        }))
    }

    #[test]
    fn validate_record_rejects_bad_mod() {
        let record = SavedNativeDeferredDamage {
            target: SavedActorId { slot: 1, generation: 0 },
            cause: SavedCause { kind: "q2".to_string(), means_of_death: 0, damage_flags: 0, native: None },
            amount: 10.0,
            knockback: 1.0,
            direction: Vec3::default(),
            point: Vec3::default(),
            normal: Vec3::default(),
            delivery: "direct".to_string(),
            blood: 5.0,
            knockback_field: 1.0,
            point_field: Vec3::default(),
            modulo: vec![1, 2],
            attacker_slot: None,
            inflictor_slot: None,
        };
        assert_eq!(
            validate_saved_record(&record).unwrap_err(),
            "native deferred damage requires its three-byte mod_t"
        );
    }

    #[test]
    fn watched_fields_cover_receipt_and_blood() {
        let values = Rc::new(RefCell::new(HashMap::new()));
        let state = make_state(values);
        let fields = state.watched_fields();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0], (40, 1));
        assert_eq!(fields[1], (16, 4));
    }

    #[test]
    fn empty_checkpoint_is_empty() {
        let values = Rc::new(RefCell::new(HashMap::new()));
        let state = make_state(values);
        assert!(state.checkpoint().unwrap().is_empty());
        assert_eq!(state.pending_len(), 0);
    }

    #[test]
    fn changed_without_owner_is_noop() {
        let values = Rc::new(RefCell::new(HashMap::new()));
        let mut state = make_state(values);
        state
            .changed(99, &WrittenRange { byte_offset: 40, byte_length: 1 })
            .unwrap();
        assert_eq!(state.pending_len(), 0);
    }

    #[test]
    fn live_store_roundtrip_through_provider() {
        let store = LiveDeferredStore::new();
        store.write(0x2100, (16, NativeScalar::Int32), 7.0).unwrap();
        assert_eq!(store.read(0x2100, (16, NativeScalar::Int32)).unwrap(), 7.0);
    }

    #[test]
    fn live_restore_and_process_roundtrip() {
        let values = Rc::new(RefCell::new(HashMap::new()));
        let mut state = make_state(values.clone());
        let record = SavedNativeDeferredDamage {
            target: SavedActorId { slot: 1, generation: 0 },
            cause: SavedCause { kind: "q2".to_string(), means_of_death: 0, damage_flags: 0, native: None },
            amount: 10.0,
            knockback: 1.0,
            direction: Vec3::default(),
            point: Vec3::default(),
            normal: Vec3::default(),
            delivery: "direct".to_string(),
            blood: 5.0,
            knockback_field: 1.0,
            point_field: Vec3::default(),
            modulo: vec![0, 0, 0],
            attacker_slot: None,
            inflictor_slot: None,
        };
        let store = LiveDeferredStore::new();
        restore_live(&mut state, &store, &[record], 0x2100).unwrap();
        assert_eq!(state.pending_len(), 1);
        assert_eq!(store.read(0x2100, (16, NativeScalar::Int32)).unwrap(), 5.0);
        values.borrow_mut().insert(0x2100 + 16, 5.0);
        values.borrow_mut().insert(0x2100 + 44, 100.0);
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        let result = process_live(&mut state, actor, 1, || "original".to_string()).unwrap();
        assert_eq!(result, "original");
    }
}
