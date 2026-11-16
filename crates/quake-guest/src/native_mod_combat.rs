// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod combat dispatch tables and bind/ensure legs.
//! Port of `NativeModCombat` in
//! `src/compat/q2/native-mod-combat.ts`: callback parameter layouts
//! by edition (classic vs rerelease), actor `slot` decoding from a
//! pointer delta, signature construction, cause decoding
//! (classic integer MOD vs rerelease `mod_t` aggregate),
//! damage-request field indices, and the `eligible` /
//! `allowsPain` / `allowsDie` / `allowsTouch` gates, plus the live
//! `bind` / `ensure` / `watch` legs over
//! [`crate::native_mod_entries::bind_native_mod_entry`] and the
//! `GuestCallbackTable` seam. The `source` / `apply` bodies drive
//! `services.combat` and `services.callbacks` and stay on the
//! host side; `native_combat_call.rs` covers
//! `native-combat-call.ts` argument projection and is separate.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_combat;` to `lib.rs`.

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestLayout, GuestStorage, GuestValueLayout};

use crate::abi_plan::{CallAbiKind, GuestCallSignature};
use crate::guest_runner::GuestCallbackTable;
use crate::native_mod_entries::{bind_native_mod_entry, NativeModEntryBinding};

fn pointer() -> GuestValueLayout {
    GuestValueLayout::Scalar { storage: GuestStorage::Pointer }
}

fn int32() -> GuestValueLayout {
    GuestValueLayout::Scalar { storage: GuestStorage::Int32 }
}

fn float32() -> GuestValueLayout {
    GuestValueLayout::Scalar { storage: GuestStorage::Float32 }
}

fn uint8() -> GuestValueLayout {
    GuestValueLayout::Scalar { storage: GuestStorage::Uint8 }
}

/// Callback kinds observed on a bound slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackKind {
    Use,
    Touch,
    Pain,
    Die,
}

impl CallbackKind {
    pub fn name(self) -> &'static str {
        match self {
            CallbackKind::Use => "use",
            CallbackKind::Touch => "touch",
            CallbackKind::Pain => "pain",
            CallbackKind::Die => "die",
        }
    }
}

/// `parameters` in `native-mod-combat.ts`: per-callback ABI shapes.
pub fn callback_parameters(kind: CallbackKind, rerelease: bool) -> Vec<GuestValueLayout> {
    match kind {
        CallbackKind::Use => vec![pointer(), pointer(), pointer()],
        CallbackKind::Touch => {
            if rerelease {
                vec![pointer(), pointer(), pointer(), uint8()]
            } else {
                vec![pointer(), pointer(), pointer(), pointer()]
            }
        }
        CallbackKind::Pain => {
            if rerelease {
                vec![pointer(), pointer(), float32(), int32(), pointer()]
            } else {
                vec![pointer(), pointer(), float32(), int32()]
            }
        }
        CallbackKind::Die => {
            if rerelease {
                vec![pointer(), pointer(), pointer(), int32(), pointer(), pointer()]
            } else {
                vec![pointer(), pointer(), pointer(), int32(), pointer()]
            }
        }
    }
}

/// Damage entry signature: ten arguments, void result.
pub fn damage_signature(abi: CallAbiKind, classic: bool) -> GuestCallSignature {
    let cause = if classic {
        int32()
    } else {
        GuestValueLayout::Aggregate { layout: rerelease_mod_layout() }
    };
    GuestCallSignature {
        abi,
        parameters: vec![pointer(), pointer(), pointer(), pointer(), pointer(), pointer(), int32(), int32(), int32(), cause],
        result: None,
        variadic: false,
    }
}

/// Rerelease `mod_t` layout (three bytes).
pub fn rerelease_mod_layout() -> GuestLayout {
    quake_contracts::execution::GuestLayout {
        id: "q2-rerelease:mod_t".to_string(),
        byte_length: 3,
        alignment: 1,
        pointer_bytes: 8,
        fields: vec![
            quake_contracts::execution::GuestFieldLayout {
                name: "id".to_string(),
                byte_offset: 0,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
            quake_contracts::execution::GuestFieldLayout {
                name: "friendly_fire".to_string(),
                byte_offset: 1,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
            quake_contracts::execution::GuestFieldLayout {
                name: "no_point_loss".to_string(),
                byte_offset: 2,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
        ],
    }
}

/// `slot` in `native-mod-combat.ts`: pointer delta to a table row.
pub fn table_slot(address: u64, table_base: u64, stride: u64, count: u64) -> Result<usize, String> {
    if address < table_base || stride == 0 {
        return Err("Native callback actor is outside its source table".to_string());
    }
    let difference = address - table_base;
    if difference % stride != 0 || difference / stride >= count {
        return Err("Native callback actor is outside its source table".to_string());
    }
    Ok((difference / stride) as usize)
}

/// A decoded native cause (`Q2NativeCause`).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeCause {
    Classic { value: i32 },
    Rerelease { id: u8, friendly_fire: bool, no_point_loss: bool },
}

impl NativeCause {
    /// `mod_t` aggregate bytes for a rerelease cause.
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            NativeCause::Classic { .. } => Vec::new(),
            NativeCause::Rerelease { id, friendly_fire, no_point_loss } => {
                vec![*id, u8::from(*friendly_fire), u8::from(*no_point_loss)]
            }
        }
    }
}

/// `native` in `native-mod-combat.ts`: decode one cause value.
pub fn decode_cause(value: &GuestCallValue, classic: bool) -> Result<NativeCause, String> {
    if classic {
        return match value {
            GuestCallValue::Int32(raw) => Ok(NativeCause::Classic { value: *raw }),
            _ => Err("Classic damage requires integer MOD".to_string()),
        };
    }
    match value {
        GuestCallValue::Aggregate { bytes, .. } if bytes.len() == 3 => Ok(NativeCause::Rerelease {
            id: bytes[0],
            friendly_fire: bytes[1] != 0,
            no_point_loss: bytes[2] != 0,
        }),
        _ => Err("Rerelease damage requires its declared mod_t aggregate".to_string()),
    }
}

/// `eligible`: every actor is null or eligible.
pub fn eligible(actors: &[bool]) -> bool {
    actors.iter().all(|actor| *actor)
}

/// `delivery`: `flags & 1` selects radius damage.
pub fn delivery(flags: i32) -> &'static str {
    if flags & 1 != 0 {
        "radius"
    } else {
        "direct"
    }
}

/// Pointing at `scalarBytes` sizing by encoding suffix.
pub fn scalar_bytes(encoding: &str) -> usize {
    if encoding.ends_with("64") {
        8
    } else if encoding.ends_with("16") {
        2
    } else if encoding.ends_with("8") {
        1
    } else {
        4
    }
}

/// Deferred-damage field bounds (`validate` deferred leg).
pub struct DeferredFields {
    pub attacker: i64,
    pub inflictor: i64,
    pub blood_offset: i64,
    pub blood_encoding: String,
    pub knockback_offset: i64,
    pub knockback_encoding: String,
    pub point: Option<i64>,
    pub mod_offset: Option<i64>,
    pub receipt: Option<i64>,
}

/// `validate` deferred-damage bounds leg.
pub fn validate_deferred(fields: &DeferredFields, stride: i64, pointer_bytes: i64) -> Result<(), String> {
    let bounds = [
        (fields.attacker, pointer_bytes),
        (fields.inflictor, pointer_bytes),
        (fields.blood_offset, scalar_bytes(&fields.blood_encoding) as i64),
        (fields.knockback_offset, scalar_bytes(&fields.knockback_encoding) as i64),
    ];
    for (offset, bytes) in bounds {
        if offset < 0 || offset + bytes > stride {
            return Err("Native deferred damage field exceeds its source actor".to_string());
        }
    }
    let extended = [
        (fields.point, 12),
        (fields.mod_offset, 3),
        (fields.receipt, 1),
    ];
    for (offset, bytes) in extended {
        let Some(offset) = offset else {
            return Err("Native deferred damage field exceeds its source actor".to_string());
        };
        if offset < 0 || offset + bytes > stride {
            return Err("Native deferred damage field exceeds its source actor".to_string());
        }
    }
    Ok(())
}

// -----------------------------------------------------------------
// LIVE BIND/ENSURE LEGS: `NativeModCombat` constructor damage /
// deferred-process binds plus `ensure` / `watch` / `changed` /
// `call` over `bind_native_mod_entry` (`native-mod-combat.ts`).
// The `execute` body (which dispatches to `source` / `apply` /
// `transfer`) and the `suspended` gate are injected by the host,
// mirroring TS closures that capture `this`.
// -----------------------------------------------------------------

/// Callback field offsets on a source actor (`fields.use` and
/// `callbacks[kind]` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CombatKindOffsets {
    pub use_offset: Option<i64>,
    pub touch_offset: Option<i64>,
    pub pain_offset: Option<i64>,
    pub die_offset: Option<i64>,
}

impl CombatKindOffsets {
    pub fn offset(&self, kind: CallbackKind) -> Option<i64> {
        match kind {
            CallbackKind::Use => self.use_offset,
            CallbackKind::Touch => self.touch_offset,
            CallbackKind::Pain => self.pain_offset,
            CallbackKind::Die => self.die_offset,
        }
    }

    pub fn kinds() -> [CallbackKind; 4] {
        [CallbackKind::Use, CallbackKind::Touch, CallbackKind::Pain, CallbackKind::Die]
    }
}

/// Memory seam for the live legs (`host.memory` / `host.entity`):
/// entity row addresses and pointer loads/stores.
pub trait CombatMemoryRef {
    fn entity_address(&self, slot: usize) -> u64;
    fn read_pointer(&self, address: u64) -> Option<u64>;
}

/// `at(slot, offset)` in `native-mod-combat.ts`.
pub fn combat_at(memory: &impl CombatMemoryRef, slot: usize, offset: i64) -> u64 {
    memory.entity_address(slot) + offset as u64
}

/// Callback signature (`signature(parameters(kind))` in TS).
pub fn combat_signature(abi: CallAbiKind, kind: CallbackKind, rerelease: bool) -> GuestCallSignature {
    GuestCallSignature {
        abi,
        parameters: callback_parameters(kind, rerelease),
        result: None,
        variadic: false,
    }
}

/// Damage-entry signature (`signature([...10 args])` in TS).
pub fn combat_damage_signature(abi: CallAbiKind, classic: bool) -> GuestCallSignature {
    damage_signature(abi, classic)
}

/// `watch` field list (`watch` in TS): one pointer field per
/// bound callback kind plus the deferred watched fields.
pub fn combat_watch_fields(
    offsets: &CombatKindOffsets,
    pointer_bytes: i64,
    deferred_fields: &[(i64, usize)],
) -> Vec<(i64, usize)> {
    let mut fields = Vec::new();
    for kind in CombatKindOffsets::kinds() {
        if let Some(offset) = offsets.offset(kind) {
            fields.push((offset, pointer_bytes as usize));
        }
    }
    fields.extend(deferred_fields.iter().copied());
    fields
}

/// `changed` overlap test (`changed` in TS): does the written
/// range `[byte_offset, byte_offset + byte_length)` overlap any
/// callback pointer field?
pub fn combat_changed_kinds(
    byte_offset: i64,
    byte_length: usize,
    offsets: &CombatKindOffsets,
    pointer_bytes: i64,
) -> Vec<CallbackKind> {
    let mut hit = Vec::new();
    for kind in CombatKindOffsets::kinds() {
        let Some(offset) = offsets.offset(kind) else {
            continue;
        };
        if byte_offset < offset + pointer_bytes && offset < byte_offset + byte_length as i64 {
            hit.push(kind);
        }
    }
    hit
}

/// Live entry registry (`entries` + `watched` in TS): dedups
/// function addresses so a shared no-op keeps its first kind.
pub struct CombatRegistry {
    entries: HashMap<u64, CallbackKind>,
    watched: std::collections::HashSet<usize>,
}

impl CombatRegistry {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            watched: std::collections::HashSet::new(),
        }
    }

    pub fn entry_kind(&self, address: u64) -> Option<CallbackKind> {
        self.entries.get(&address).copied()
    }

    pub fn is_watched(&self, slot: usize) -> bool {
        self.watched.contains(&slot)
    }

    pub fn mark_watched(&mut self, slot: usize) {
        self.watched.insert(slot);
    }

    pub fn unwatch(&mut self) {
        self.watched.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Outcome of `ensure(kind, slot)` in `native-mod-combat.ts`.
pub enum EnsureOutcome {
    /// No field or no callback pointer: nothing to bind.
    Unbound,
    /// A new entry was bound.
    Bound(NativeModEntryBinding),
    /// The function address was already bound: the first
    /// kind's binding is kept (TS `return prior.binding`).
    AlreadyBound(CallbackKind),
}

/// `ensure(kind, slot)` in `native-mod-combat.ts`: resolve the
/// callback pointer, dedup by function address, and bind the
/// entry.
pub fn ensure_combat_entry(
    table: &mut GuestCallbackTable,
    registry: &mut CombatRegistry,
    kind: CallbackKind,
    slot: usize,
    offsets: &CombatKindOffsets,
    memory: &impl CombatMemoryRef,
    instance: &str,
    abi: CallAbiKind,
    rerelease: bool,
    invoke: Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    stack: Rc<dyn Fn() -> u64>,
    execute: Rc<
        dyn Fn(
            &[GuestCallValue],
            &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
        ) -> Result<GuestCallResult, String>,
    >,
    accepts: Rc<dyn Fn() -> bool>,
) -> Result<EnsureOutcome, String> {
    let Some(offset) = offsets.offset(kind) else {
        return Ok(EnsureOutcome::Unbound);
    };
    let address = memory.read_pointer(combat_at(memory, slot, offset));
    let Some(address) = address else {
        return Ok(EnsureOutcome::Unbound);
    };
    if let Some(prior) = registry.entry_kind(address) {
        return Ok(EnsureOutcome::AlreadyBound(prior));
    }
    let signature = combat_signature(abi, kind, rerelease);
    let binding = bind_native_mod_entry(
        table,
        address,
        format!("{instance}:actor-{}-{address}", kind.name()),
        signature,
        invoke,
        stack,
        execute,
        accepts,
    )?;
    registry.entries.insert(address, kind);
    Ok(EnsureOutcome::Bound(binding))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::execution::GuestStorage;

    #[test]
    fn callback_shapes() {
        assert_eq!(callback_parameters(CallbackKind::Use, false).len(), 3);
        assert_eq!(callback_parameters(CallbackKind::Touch, false).len(), 4);
        assert_eq!(callback_parameters(CallbackKind::Touch, true).len(), 4);
        assert_eq!(callback_parameters(CallbackKind::Touch, true)[3], uint8());
        assert!(matches!(callback_parameters(CallbackKind::Touch, false)[3], GuestValueLayout::Scalar { storage: GuestStorage::Pointer }));
        assert_eq!(callback_parameters(CallbackKind::Pain, true).len(), 5);
        assert_eq!(callback_parameters(CallbackKind::Die, true).len(), 6);
        assert_eq!(callback_parameters(CallbackKind::Die, false).len(), 5);
        assert_eq!(CallbackKind::Die.name(), "die");
    }

    #[test]
    fn slots_and_causes() {
        assert_eq!(table_slot(0x2000, 0x2000, 0x100, 16).unwrap(), 0);
        assert_eq!(table_slot(0x2300, 0x2000, 0x100, 16).unwrap(), 3);
        assert!(table_slot(0x2001, 0x2000, 0x100, 16).is_err());
        assert!(table_slot(0x1fff, 0x2000, 0x100, 16).is_err());
        assert_eq!(decode_cause(&GuestCallValue::Int32(19), true).unwrap(), NativeCause::Classic { value: 19 });
        assert!(decode_cause(&GuestCallValue::Aggregate { layout: rerelease_mod_layout(), bytes: vec![4, 1, 0] }, false).is_ok());
        assert!(decode_cause(&GuestCallValue::Int32(4), false).is_err());
        assert_eq!(
            NativeCause::Rerelease { id: 4, friendly_fire: true, no_point_loss: false }.bytes(),
            vec![4, 1, 0]
        );
    }

    #[test]
    fn gates_and_bounds() {
        assert!(eligible(&[true, true]));
        assert!(eligible(&[]));
        assert!(!eligible(&[true, false]));
        assert_eq!(delivery(1), "radius");
        assert_eq!(delivery(0), "direct");
        assert_eq!(scalar_bytes("int64"), 8);
        assert_eq!(scalar_bytes("uint16"), 2);
        let fields = DeferredFields {
            attacker: 0,
            inflictor: 8,
            blood_offset: 16,
            blood_encoding: "int32".to_string(),
            knockback_offset: 20,
            knockback_encoding: "int32".to_string(),
            point: Some(24),
            mod_offset: Some(36),
            receipt: Some(39),
        };
        assert!(validate_deferred(&fields, 64, 8).is_ok());
        let mut bad = DeferredFields {
            attacker: 0,
            inflictor: 8,
            blood_offset: 16,
            blood_encoding: "int32".to_string(),
            knockback_offset: 20,
            knockback_encoding: "int32".to_string(),
            point: None,
            mod_offset: Some(36),
            receipt: Some(39),
        };
        bad.point = Some(60);
        assert!(validate_deferred(&bad, 64, 8).is_err());
    }
}
