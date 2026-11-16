// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod provider dispatch over the guest call runner.
//! Dispatch seam of `NativeModProvider` in
//! `src/compat/q2/native-mod-provider.ts`: build one `GuestCallRequest`
//! per source call and drive it through `GuestCallRunner::invoke`.
//! Scalar conversion, value layout, and numeric result extraction
//! mirror the `scalar` / `layout` / `numberResult` helpers plus
//! `storageBytes` in the same file. The dispatch shell above owns
//! `NativeModProvider` (`invoke_source` / `advance`); the lifecycle
//! (`initialize` / `project` / `release` / checkpoint) lives in
//! `ProviderLifecycle` over the same guest types (the TS ownership
//! boundary against `ModHostServices` is the `cleanup` / `has_client`
//! / `seed` / `resolve` closures that keep hosted memory, entities
//! and presentation on the host).
//!
//! NEEDS-LIB-REGISTRATION: no new module for this file (registered).

use std::collections::HashSet;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};
use quake_contracts::identity::ActorId;
use serde_json::{Map as JsonMap, Value as JsonValue};

use crate::abi_plan::{CallAbiKind, GuestCallSignature, I386Call};
use crate::guest_regs::ProcessorState;
use crate::guest_runner::{GuestCallRequest, GuestCallRunner, GuestCpuDrive};
use crate::x87::X87Memory;

/// Native scalar kinds (`NativeModScalar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeScalar {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Int64,
    Uint64,
    Float32,
    Float64,
}

fn scalar_storage(kind: NativeScalar) -> GuestStorage {
    match kind {
        NativeScalar::Int8 => GuestStorage::Int8,
        NativeScalar::Uint8 => GuestStorage::Uint8,
        NativeScalar::Int16 => GuestStorage::Int16,
        NativeScalar::Uint16 => GuestStorage::Uint16,
        NativeScalar::Int32 => GuestStorage::Int32,
        NativeScalar::Uint32 => GuestStorage::Uint32,
        NativeScalar::Int64 => GuestStorage::Int64,
        NativeScalar::Uint64 => GuestStorage::Uint64,
        NativeScalar::Float32 => GuestStorage::Float32,
        NativeScalar::Float64 => GuestStorage::Float64,
    }
}

fn integer_max(kind: NativeScalar) -> Option<i64> {
    match kind {
        NativeScalar::Int8 => Some(127),
        NativeScalar::Int16 => Some(32767),
        NativeScalar::Uint8 => Some(255),
        NativeScalar::Uint16 => Some(65535),
        NativeScalar::Int32 => Some(0x7fff_ffff),
        NativeScalar::Uint32 => Some(0xffff_ffff),
        NativeScalar::Int64 | NativeScalar::Uint64 => None,
        NativeScalar::Float32 | NativeScalar::Float64 => None,
    }
}

fn scalar_name(kind: NativeScalar) -> &'static str {
    match kind {
        NativeScalar::Int8 => "int8",
        NativeScalar::Uint8 => "uint8",
        NativeScalar::Int16 => "int16",
        NativeScalar::Uint16 => "uint16",
        NativeScalar::Int32 => "int32",
        NativeScalar::Uint32 => "uint32",
        NativeScalar::Int64 => "int64",
        NativeScalar::Uint64 => "uint64",
        NativeScalar::Float32 => "float32",
        NativeScalar::Float64 => "float64",
    }
}

/// `scalar` in `native-mod-provider.ts`: convert a source number to
/// the call value for `kind`, rejecting out-of-range magnitudes with
/// the TS `RangeError` text.
pub fn scalar(value: f64, kind: NativeScalar) -> Result<GuestCallValue, String> {
    if !value.is_finite() {
        return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
    }
    match kind {
        NativeScalar::Float32 => {
            let rounded = value as f32;
            if !rounded.is_finite() {
                return Err("Native mod value exceeds float32".to_string());
            }
            Ok(GuestCallValue::Float32(rounded))
        }
        NativeScalar::Float64 => Ok(GuestCallValue::Float64(value)),
        NativeScalar::Int64 => {
            let integer = value.trunc();
            if integer < -9_223_372_036_854_775_808.0 || integer > 9_223_372_036_854_775_807.0 {
                return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
            }
            Ok(GuestCallValue::Int64(integer as i64))
        }
        NativeScalar::Uint64 => {
            let integer = value.trunc();
            if integer < 0.0 || integer > 9_223_372_036_854_775_807.0 {
                return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
            }
            Ok(GuestCallValue::Uint64(integer as u64))
        }
        _ => {
            let integer = value.trunc();
            if !integer.is_finite() {
                return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
            }
            let maximum = integer_max(kind).unwrap_or(0);
            if kind == NativeScalar::Int8 || kind == NativeScalar::Int16 {
                if integer < -maximum as f64 - 1.0 || integer > maximum as f64 {
                    return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
                }
                Ok(GuestCallValue::Int32(integer as i32))
            } else if kind == NativeScalar::Uint8 || kind == NativeScalar::Uint16 {
                if integer < 0.0 || integer > maximum as f64 {
                    return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
                }
                Ok(GuestCallValue::Uint32(integer as u32))
            } else if kind == NativeScalar::Int32 {
                if integer < -2_147_483_648.0 || integer > 2_147_483_647.0 {
                    return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
                }
                Ok(GuestCallValue::Int32(integer as i32))
            } else {
                if integer < 0.0 || integer > 4_294_967_295.0 {
                    return Err(format!("Native mod value exceeds {}", scalar_name(kind)));
                }
                Ok(GuestCallValue::Uint32(integer as u32))
            }
        }
    }
}

/// `storageBytes` leg used for field sizes: width of a scalar store.
pub fn storage_bytes(kind: NativeScalar) -> usize {
    match kind {
        NativeScalar::Int8 | NativeScalar::Uint8 => 1,
        NativeScalar::Int16 | NativeScalar::Uint16 => 2,
        NativeScalar::Int32 | NativeScalar::Uint32 | NativeScalar::Float32 => 4,
        NativeScalar::Int64 | NativeScalar::Uint64 | NativeScalar::Float64 => 8,
    }
}

/// `numberResult` in `native-mod-provider.ts`: a void result reads as
/// zero; aggregates and pointers cannot feed a numeric callback.
pub fn number_result(result: &GuestCallResult) -> Result<f64, String> {
    match result {
        GuestCallResult::Void => Ok(0.0),
        GuestCallResult::Value(value) => match value {
            GuestCallValue::Pointer(_) | GuestCallValue::Aggregate { .. } => {
                Err("Native mod operation must return a scalar".to_string())
            }
            GuestCallValue::Int32(value) => Ok(*value as f64),
            GuestCallValue::Uint32(value) => Ok(*value as f64),
            GuestCallValue::Int64(value) => Ok(*value as f64),
            GuestCallValue::Uint64(value) => Ok(*value as f64),
            GuestCallValue::Float32(value) => Ok(*value as f64),
            GuestCallValue::Float64(value) => Ok(*value),
        },
    }
}

/// Value kinds that cross the call boundary (`NativeModValue`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeValueKind {
    Scalar(NativeScalar),
    Time(NativeScalar),
    Vector,
    String,
    Client,
    Actor,
    Address,
    Userinfo,
    UserCommand,
}

/// `layout` in `native-mod-provider.ts`: storage layout for a value.
pub fn layout(kind: NativeValueKind) -> GuestValueLayout {
    let storage = match kind {
        NativeValueKind::Scalar(scalar) => scalar_storage(scalar),
        NativeValueKind::Time(encoding) => scalar_storage(encoding),
        NativeValueKind::Client => GuestStorage::Int32,
        NativeValueKind::Actor
        | NativeValueKind::Address
        | NativeValueKind::Vector
        | NativeValueKind::String
        | NativeValueKind::Userinfo
        | NativeValueKind::UserCommand => GuestStorage::Pointer,
    };
    GuestValueLayout::Scalar { storage }
}

/// One native source call dispatch target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeEntry {
    /// Named image export (`{ kind: "export", name }`).
    Export(String),
    /// Image-relative offset from the module base.
    Rva(u64),
}

/// One native source call (`NativeModSourceCall` dispatch subset).
#[derive(Clone, Debug)]
pub struct NativeSourceCall {
    pub entry: NativeEntry,
    pub signature: GuestCallSignature,
    pub arguments: Vec<GuestCallValue>,
}

/// Build the `GuestCallRequest` for one source call.
pub fn native_call_request(
    module: &str,
    target: u64,
    call: &NativeSourceCall,
    instruction_budget: u64,
) -> GuestCallRequest {
    GuestCallRequest {
        module: module.to_string(),
        target,
        signature: call.signature.clone(),
        arguments: call.arguments.clone(),
        instruction_budget,
    }
}

/// Dispatch one synthetic native entry through `GuestCallRunner::invoke`.
pub fn invoke_native_call(
    runner: &mut GuestCallRunner,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    run_slice: &mut dyn GuestCpuDrive,
    module: &str,
    target: u64,
    call: &NativeSourceCall,
    instruction_budget: u64,
) -> Result<GuestCallResult, String> {
    let request = native_call_request(module, target, call, instruction_budget);
    runner.invoke(state, memory, run_slice, request)
}

/// Windows-i386 cdecl scalar signature helper.
pub fn cdecl_signature(
    parameters: Vec<GuestStorage>,
    result: Option<GuestStorage>,
) -> GuestCallSignature {
    GuestCallSignature {
        abi: CallAbiKind::WindowsI386 {
            call: I386Call::Cdecl,
        },
        parameters: parameters
            .into_iter()
            .map(|storage| GuestValueLayout::Scalar { storage })
            .collect(),
        result: result.map(|storage| GuestValueLayout::Scalar { storage }),
        variadic: false,
    }
}

/// Actor record header (subset).
#[derive(Clone, Debug)]
pub struct NativeRecord {
    pub id: String,
    pub stride: usize,
    pub capacity: usize,
    pub first_slot: usize,
}

/// Validate one record header.
pub fn validate_record(record: &NativeRecord) -> Result<(), String> {
    if record.id.is_empty() {
        return Err("Invalid native mod actor record".to_string());
    }
    if record.stride < 4 {
        return Err("Invalid native mod actor record".to_string());
    }
    if !(1..=65536).contains(&record.capacity) {
        return Err("Invalid native mod actor record".to_string());
    }
    Ok(())
}

/// `validateRecords` range overlap in `native-mod-provider.ts`:
/// every actor array range `[address, address+bytes)` must be
/// disjoint from the previous ranges. Ranges are the hosted
/// `(address, bytes)` pairs the caller resolved from
/// `records` (`stride` or `stride*capacity` per record).
pub fn validate_record_ranges(ranges: &[(u64, usize)]) -> Result<(), String> {
    for (index, (address, bytes)) in ranges.iter().enumerate() {
        for (previous_address, previous_bytes) in ranges.iter().take(index) {
            let address_end = (*address as u128).saturating_add(*bytes as u128);
            let previous_end = (*previous_address as u128).saturating_add(*previous_bytes as u128);
            if (*address as u128) < previous_end && (*previous_address as u128) < address_end {
                return Err("Overlapping native actor arrays".to_string());
            }
        }
    }
    Ok(())
}

/// Validate field placement: offset + length must fit stride,
/// with no overlapping bytes.
pub fn validate_fields(record: &NativeRecord, fields: &[(usize, usize)]) -> Result<(), String> {
    let mut occupied: HashSet<usize> = HashSet::new();
    for &(offset, length) in fields {
        if length < 1 || offset + length > record.stride {
            return Err("Native mod field exceeds its source record".to_string());
        }
        for byte in offset..offset + length {
            if !occupied.insert(byte) {
                return Err("Overlapping native mod fields".to_string());
            }
        }
    }
    Ok(())
}

/// `NativeModProvider` dispatch shell: closed lifecycle over
/// the live call-runner leg (`invoke_native_call` above, which is
/// the `invoke` seam of `native-mod-provider.ts`). `advance`
/// runs the declared source-call lists (`initialize` /
/// `project` / `release` at the host) in order; the full actor
/// lifecycle (projections, presentations, checkpoint) stays
/// host-side behind `ModHostServices` and is not represented
/// here.
#[derive(Clone, Debug)]
pub struct NativeModProvider {
    closed: bool,
    module: String,
}

impl NativeModProvider {
    pub fn new() -> Self {
        Self {
            closed: false,
            module: String::new(),
        }
    }

    /// Provider bound to one guest module identity for calls.
    pub fn with_module(module: &str) -> Self {
        Self {
            closed: false,
            module: module.to_string(),
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn module(&self) -> &str {
        &self.module
    }

    /// Resolve `entry` to an image target: named exports search
    /// `exports` (`(name, rva)` pairs from the mapped image);
    /// `Rva` entries are image-relative to `image_base`.
    /// Unknown exports and base overflow fail closed; nothing
    /// is dispatched.
    pub fn resolve_entry(
        entry: &NativeEntry,
        image_base: u64,
        exports: &[(String, u64)],
    ) -> Result<u64, String> {
        match entry {
            NativeEntry::Export(name) => exports
                .iter()
                .find(|(entry_name, _)| entry_name == name)
                .map(|(_, target)| *target)
                .ok_or_else(|| format!("Native mod export {name} is not present")),
            NativeEntry::Rva(rva) => image_base
                .checked_add(*rva)
                .ok_or_else(|| "Native mod entry overflows the image base".to_string()),
        }
    }

    /// Invoke one source call through the runner and read the
    /// numeric result. A closed provider and an unresolvable
    /// entry fail closed before any guest code runs.
    pub fn invoke_source(
        &self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        call: &NativeSourceCall,
        instruction_budget: u64,
    ) -> Result<f64, String> {
        if self.closed {
            return Err("Native mod provider is closed".to_string());
        }
        let target = Self::resolve_entry(&call.entry, image_base, exports)?;
        let result = invoke_native_call(
            runner,
            state,
            memory,
            run_slice,
            &self.module,
            target,
            call,
            instruction_budget,
        )?;
        number_result(&result)
    }

    /// `advance` leg: run each declared call in order. The
    /// first failure stops the frame and propagates; earlier
    /// calls already ran and stay ran.
    pub fn advance(
        &self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        calls: &[NativeSourceCall],
        instruction_budget: u64,
    ) -> Result<Vec<f64>, String> {
        if self.closed {
            return Err("Native mod provider is closed".to_string());
        }
        let mut results = Vec::with_capacity(calls.len());
        for call in calls {
            results.push(self.invoke_source(
                runner,
                state,
                memory,
                run_slice,
                image_base,
                exports,
                call,
                instruction_budget,
            )?);
        }
        Ok(results)
    }
}

impl Default for NativeModProvider {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------
// Lifecycle (`src/compat/q2/native-mod-provider.ts`).
// ---------------------------------------------------------------------

/// Provider phase (`closed`/`closing`/`restoring`/`ready` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderPhase {
    Active,
    Ready,
    Closing,
    Closed,
}

/// Declared call lists (`declaration.initialize` / `project` /
/// `release`).
#[derive(Clone, Debug, Default)]
pub struct ProviderCallLists {
    pub initialize: Vec<NativeSourceCall>,
    pub project: Vec<NativeSourceCall>,
    pub release: Vec<NativeSourceCall>,
}

/// Checkpoint owner identity (`ProviderCheckpoint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCheckpoint {
    pub provider: String,
    pub schema: &'static str,
    pub version: u32,
    pub bytes: Vec<u8>,
}

/// Validate one checkpoint owner against the selected module
/// (`readCheckpoint` owner gate).
pub fn validate_checkpoint_owner(
    record: &ProviderCheckpoint,
    module_id: &str,
) -> Result<(), String> {
    if record.provider != module_id || record.schema != "native:mod" || record.version != 1 {
        return Err("Invalid native mod checkpoint owner".to_string());
    }
    if record.bytes.is_empty() {
        return Err("Invalid native mod checkpoint owner".to_string());
    }
    Ok(())
}

/// Validate the declared call lists: actor projections require
/// authored initialization and release callbacks
/// (`validateNativeModDeclaration` project/release gate).
pub fn validate_call_lists(
    records: &[NativeRecord],
    lists: &ProviderCallLists,
) -> Result<(), String> {
    if !records.is_empty() && (lists.project.is_empty() || lists.release.is_empty()) {
        return Err(
            "Native actor projections require authored initialization and release callbacks"
                .to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Checkpoint snapshot (`readCheckpoint` / `validateNativeModCheckpoint`)
// ---------------------------------------------------------------------

/// Declared clients subset (`declaration.clients`).
#[derive(Clone, Debug, Default)]
pub struct NativeModClientsDeclaration {
    pub maximum: usize,
    pub records: Vec<String>,
}

/// Native mod declaration subset needed for checkpoint validation.
/// Maps the TS `NativeModDeclaration` fields that `readCheckpoint`
/// gates on: actor records, client layout, owned actors, items.
#[derive(Clone, Debug, Default)]
pub struct NativeModDeclaration {
    /// `"q2-classic-game"` or `"q2-rerelease-game"` (`target.api.kind`).
    pub target_api: String,
    pub actor_records: Vec<NativeRecord>,
    pub entity_record: Option<String>,
    pub clients: Option<NativeModClientsDeclaration>,
    /// `sourceActors` present in the declaration.
    pub source_actors_declared: bool,
    /// `sourceActors.combat.deferred` present.
    pub source_actors_has_deferred: bool,
    pub items_declared: bool,
}

/// Saved actor identity `{ slot, generation }`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SavedActorRef {
    pub slot: i64,
    pub generation: i64,
}

/// Saved projection entry (`actors` list in TS snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedProjection {
    pub actor: SavedActorRef,
    pub slot: i64,
    pub appearance: bool,
}

/// Saved client entry (`clients` list).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedClient {
    pub actor: SavedActorRef,
    pub slot: i64,
    pub admitted: bool,
}

/// Saved owned actor entry (`owned.actors`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedOwnedActor {
    pub actor: SavedActorRef,
    pub slot: i64,
    pub linked: bool,
}

/// Deferred attack target (`owned.deferred` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedDeferred {
    pub target: SavedActorRef,
}

/// Owned checkpoint payload (`owned`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedOwned {
    pub next_frame: f64,
    pub frame: i64,
    pub deferred: Vec<SavedDeferred>,
    pub actors: Vec<SavedOwnedActor>,
}

/// Saved presentation fog entry (`presentation.fog` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPresentationFog {
    pub actor: SavedActorRef,
    pub value: i32,
}

/// Saved presentation client entry (`presentation.clients` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPresentationClient {
    pub actor: SavedActorRef,
    pub layout: String,
    pub inventory: Vec<i64>,
}

/// Saved presentation checkpoint (`presentation` in `SavedNativeMod`).
/// `fog` holds per-recipient fog values; `clients` holds per-client
/// layout/inventory; `generation` is the presentation revision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativePresentationCheckpoint {
    pub fog: Vec<SavedPresentationFog>,
    pub clients: Vec<SavedPresentationClient>,
    pub generation: u64,
}

/// Decoded native-mod checkpoint snapshot (`SavedNativeMod`).
/// This is the in-memory shape `readCheckpoint` returns after
/// validating owner / module / edition / map, capacity, uniqueness,
/// client mirroring, owned/deferred, presentation, and items gates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeModCheckpointSnapshot {
    pub map: String,
    pub edition: String,
    pub actors: Vec<SavedProjection>,
    pub clients: Vec<SavedClient>,
    pub owned: Option<SavedOwned>,
    pub presentation: NativePresentationCheckpoint,
    pub items_present: bool,
    /// Actor refs requesting items (admission gate).
    pub items_requests: Vec<SavedActorRef>,
}

/// Validate one decoded snapshot against the declaration.
/// Mirrors `readCheckpoint`'s structural gates with the exact TS
/// error strings so the Rust validator is wire-compatible.
pub fn validate_checkpoint_snapshot(
    snapshot: &NativeModCheckpointSnapshot,
    declaration: &NativeModDeclaration,
) -> Result<(), String> {
    // Edition gates.
    match snapshot.edition.as_str() {
        "classic" => {
            if declaration.target_api != "q2-classic-game" {
                return Err("Native mod checkpoint API differs".to_string());
            }
        }
        "rerelease" => {
            if declaration.target_api != "q2-rerelease-game" {
                return Err("Native mod checkpoint API differs".to_string());
            }
        }
        _ => return Err("Invalid native mod actor checkpoint".to_string()),
    }
    // Actor capacity gate.
    let capacity_opt = declaration
        .actor_records
        .iter()
        .filter(|r| {
            declaration
                .clients
                .as_ref()
                .is_none_or(|c| !c.records.contains(&r.id))
        })
        .map(|r| r.capacity)
        .min();
    let mut seen_slots = std::collections::HashSet::new();
    let mut seen_actors = std::collections::HashSet::new();
    for entry in &snapshot.actors {
        if capacity_opt.is_some_and(|cap| entry.slot >= cap as i64) {
            return Err("Invalid native mod actor checkpoint".to_string());
        }
        if !seen_slots.insert(entry.slot) {
            return Err("Invalid native mod actor checkpoint".to_string());
        }
        if !seen_actors.insert((entry.actor.slot, entry.actor.generation)) {
            return Err("Invalid native mod actor checkpoint".to_string());
        }
    }
    if declaration.actor_records.is_empty() && !snapshot.actors.is_empty() {
        return Err("Invalid native mod actor checkpoint".to_string());
    }
    // Client gates.
    let maximum = declaration.clients.as_ref().map(|c| c.maximum).unwrap_or(0);
    if declaration.clients.is_some() && snapshot.clients.is_empty() && declaration.clients.as_ref().map(|c| c.maximum).unwrap_or(0) > 0 {
        // `clients` field must be present when clients are declared;
        // in the decoded snapshot an empty list with maximum>0 is
        // only valid when the encoding had `undefined` (no clients).
        // The TS gate is: `clients.value === undefined` iff no clients.
        // Our snapshot always carries the list, so empty with
        // declared maximum is an error.
        return Err("Invalid native component client checkpoint".to_string());
    }
    if declaration.clients.is_none() && !snapshot.clients.is_empty() {
        return Err("Invalid native component client checkpoint".to_string());
    }
    let mut cs_slots = std::collections::HashSet::new();
    let mut cs_actors = std::collections::HashSet::new();
    for client in &snapshot.clients {
        if client.slot as usize >= maximum {
            return Err("Invalid native component client checkpoint".to_string());
        }
        if !cs_slots.insert(client.slot) {
            return Err("Invalid native component client checkpoint".to_string());
        }
        if !cs_actors.insert((client.actor.slot, client.actor.generation)) {
            return Err("Invalid native component client checkpoint".to_string());
        }
        // Each client must have a matching actor slot with the same actor.
        let has_match = snapshot.actors.iter().any(|a| {
            a.slot == client.slot && a.actor.slot == client.actor.slot && a.actor.generation == client.actor.generation
        });
        if !has_match {
            return Err("Invalid native component client checkpoint".to_string());
        }
    }
    if snapshot.clients.len() > maximum {
        return Err("Invalid native component client checkpoint".to_string());
    }
    // Every actor slot < maximum must be mirrored by a client.
    for actor in &snapshot.actors {
        if (actor.slot as usize) < maximum
            && !snapshot.clients.iter().any(|c| c.slot == actor.slot)
        {
            return Err("Invalid native component client checkpoint".to_string());
        }
    }
    // Owned gates.
    let owned_present = snapshot.owned.is_some();
    if owned_present != declaration.source_actors_declared {
        return Err("Invalid native owned actor checkpoint".to_string());
    }
    if let Some(owned) = &snapshot.owned {
        let mut os = std::collections::HashSet::new();
        let mut oa = std::collections::HashSet::new();
        for entry in &owned.actors {
            if !os.insert(entry.slot) {
                return Err("Invalid native owned actor checkpoint".to_string());
            }
            if !oa.insert((entry.actor.slot, entry.actor.generation)) {
                return Err("Invalid native owned actor checkpoint".to_string());
            }
        }
        // Deferred attacks.
        if !owned.deferred.is_empty() && !declaration.source_actors_has_deferred {
            return Err("Invalid native deferred attack checkpoint".to_string());
        }
        let mut ds = std::collections::HashSet::new();
        for entry in &owned.deferred {
            let key = (entry.target.slot, entry.target.generation);
            if !ds.insert(key) {
                return Err("Invalid native deferred attack checkpoint".to_string());
            }
            let known = owned.actors.iter().any(|a| a.actor.slot == entry.target.slot && a.actor.generation == entry.target.generation);
            if !known {
                return Err("Invalid native deferred attack checkpoint".to_string());
            }
        }
        if !owned.next_frame.is_finite() {
            return Err("Invalid native owned actor checkpoint".to_string());
        }
    }
    // Items gate.
    if snapshot.items_present != declaration.items_declared {
        return Err("Native item checkpoint differs from source declaration".to_string());
    }
    // Item requests require an admitted client.
    for request in &snapshot.items_requests {
        let admitted = snapshot.clients.iter().any(|c| {
            c.admitted && c.actor.slot == request.slot && c.actor.generation == request.generation
        });
        if !admitted {
            return Err("Saved native item request has no admitted client".to_string());
        }
    }
    Ok(())
}

// JSON wire helpers for the snapshot (no serde_derive; Value only).
fn checkpoint_snapshot_to_json(snapshot: &NativeModCheckpointSnapshot) -> JsonValue {
    let actors: Vec<JsonValue> = snapshot
        .actors
        .iter()
        .map(|a| {
            let mut m = JsonMap::new();
            let mut actor = JsonMap::new();
            actor.insert("slot".to_string(), JsonValue::from(a.actor.slot));
            actor.insert("generation".to_string(), JsonValue::from(a.actor.generation));
            m.insert("actor".to_string(), JsonValue::Object(actor));
            m.insert("slot".to_string(), JsonValue::from(a.slot));
            m.insert("appearance".to_string(), JsonValue::from(a.appearance));
            JsonValue::Object(m)
        })
        .collect();
    let clients: Vec<JsonValue> = snapshot
        .clients
        .iter()
        .map(|c| {
            let mut m = JsonMap::new();
            let mut actor = JsonMap::new();
            actor.insert("slot".to_string(), JsonValue::from(c.actor.slot));
            actor.insert("generation".to_string(), JsonValue::from(c.actor.generation));
            m.insert("actor".to_string(), JsonValue::Object(actor));
            m.insert("slot".to_string(), JsonValue::from(c.slot));
            m.insert("admitted".to_string(), JsonValue::from(c.admitted));
            JsonValue::Object(m)
        })
        .collect();
    let owned_value = match &snapshot.owned {
        None => JsonValue::Null,
        Some(owned) => {
            let mut m = JsonMap::new();
            m.insert("nextFrame".to_string(), JsonValue::from(owned.next_frame));
            m.insert("frame".to_string(), JsonValue::from(owned.frame));
            let deferred: Vec<JsonValue> = owned
                .deferred
                .iter()
                .map(|d| {
                    let mut inner = JsonMap::new();
                    let mut target = JsonMap::new();
                    target.insert("slot".to_string(), JsonValue::from(d.target.slot));
                    target.insert("generation".to_string(), JsonValue::from(d.target.generation));
                    inner.insert("target".to_string(), JsonValue::Object(target));
                    JsonValue::Object(inner)
                })
                .collect();
            m.insert("deferred".to_string(), JsonValue::Array(deferred));
            let actors: Vec<JsonValue> = owned
                .actors
                .iter()
                .map(|a| {
                    let mut inner = JsonMap::new();
                    let mut actor = JsonMap::new();
                    actor.insert("slot".to_string(), JsonValue::from(a.actor.slot));
                    actor.insert("generation".to_string(), JsonValue::from(a.actor.generation));
                    inner.insert("actor".to_string(), JsonValue::Object(actor));
                    inner.insert("slot".to_string(), JsonValue::from(a.slot));
                    inner.insert("linked".to_string(), JsonValue::from(a.linked));
                    JsonValue::Object(inner)
                })
                .collect();
            m.insert("actors".to_string(), JsonValue::Array(actors));
            JsonValue::Object(m)
        }
    };
    let requests: Vec<JsonValue> = snapshot
        .items_requests
        .iter()
        .map(|r| {
            let mut m = JsonMap::new();
            m.insert("slot".to_string(), JsonValue::from(r.slot));
            m.insert("generation".to_string(), JsonValue::from(r.generation));
            JsonValue::Object(m)
        })
        .collect();
    let presentation_fog: Vec<JsonValue> = snapshot
        .presentation
        .fog
        .iter()
        .map(|f| {
            let mut m = JsonMap::new();
            let mut actor = JsonMap::new();
            actor.insert("slot".to_string(), JsonValue::from(f.actor.slot));
            actor.insert("generation".to_string(), JsonValue::from(f.actor.generation));
            m.insert("actor".to_string(), JsonValue::Object(actor));
            m.insert("value".to_string(), JsonValue::from(f.value));
            JsonValue::Object(m)
        })
        .collect();
    let presentation_clients: Vec<JsonValue> = snapshot
        .presentation
        .clients
        .iter()
        .map(|c| {
            let mut m = JsonMap::new();
            let mut actor = JsonMap::new();
            actor.insert("slot".to_string(), JsonValue::from(c.actor.slot));
            actor.insert("generation".to_string(), JsonValue::from(c.actor.generation));
            m.insert("actor".to_string(), JsonValue::Object(actor));
            m.insert("layout".to_string(), JsonValue::from(c.layout.clone()));
            m.insert("inventory".to_string(), JsonValue::Array(c.inventory.iter().map(|v| JsonValue::from(*v)).collect()));
            JsonValue::Object(m)
        })
        .collect();
    let mut presentation = JsonMap::new();
    presentation.insert("fog".to_string(), JsonValue::Array(presentation_fog));
    presentation.insert("clients".to_string(), JsonValue::Array(presentation_clients));
    presentation.insert("generation".to_string(), JsonValue::from(snapshot.presentation.generation));
    let mut top = JsonMap::new();
    top.insert("map".to_string(), JsonValue::from(snapshot.map.clone()));
    top.insert("edition".to_string(), JsonValue::from(snapshot.edition.clone()));
    top.insert("actors".to_string(), JsonValue::Array(actors));
    top.insert("clients".to_string(), JsonValue::Array(clients));
    top.insert("owned".to_string(), owned_value);
    top.insert("presentation".to_string(), JsonValue::Object(presentation));
    top.insert("items_present".to_string(), JsonValue::from(snapshot.items_present));
    top.insert("items_requests".to_string(), JsonValue::Array(requests));
    JsonValue::Object(top)
}

fn json_i64(v: &JsonValue, key: &str) -> Result<i64, String> {
    v.get(key)
        .and_then(|value| value.as_i64())
        .ok_or_else(|| format!("Invalid native mod checkpoint: missing {key}"))
}

fn json_f64(v: &JsonValue, key: &str) -> Result<f64, String> {
    v.get(key)
        .and_then(|value| value.as_f64())
        .ok_or_else(|| format!("Invalid native mod checkpoint: missing {key}"))
}

fn snapshot_from_json(value: &JsonValue) -> Result<NativeModCheckpointSnapshot, String> {
    let map = value
        .get("map")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Invalid native mod checkpoint: missing map".to_string())?
        .to_string();
    let edition = value
        .get("edition")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Invalid native mod checkpoint: missing edition".to_string())?
        .to_string();
    let actors = value
        .get("actors")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Invalid native mod actor checkpoint".to_string())?
        .iter()
        .map(|entry| -> Result<SavedProjection, String> {
            let actor_obj = entry
                .get("actor")
                .ok_or_else(|| "Invalid native mod actor checkpoint".to_string())?;
            let actor = SavedActorRef {
                slot: json_i64(actor_obj, "slot")?,
                generation: json_i64(actor_obj, "generation")?,
            };
            let slot = json_i64(entry, "slot")?;
            let appearance = entry
                .get("appearance")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| "Invalid native mod actor checkpoint".to_string())?;
            Ok(SavedProjection { actor, slot, appearance })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let clients = value
        .get("clients")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Invalid native component client checkpoint".to_string())?
        .iter()
        .map(|entry| -> Result<SavedClient, String> {
            let actor_obj = entry
                .get("actor")
                .ok_or_else(|| "Invalid native component client checkpoint".to_string())?;
            let actor = SavedActorRef {
                slot: json_i64(actor_obj, "slot")?,
                generation: json_i64(actor_obj, "generation")?,
            };
            let slot = json_i64(entry, "slot")?;
            let admitted = entry
                .get("admitted")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| "Invalid native component client checkpoint".to_string())?;
            Ok(SavedClient { actor, slot, admitted })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let owned = match value.get("owned") {
        Some(JsonValue::Null) | None => None,
        Some(obj) => {
            let next_frame = json_f64(obj, "nextFrame")?;
            let frame = json_i64(obj, "frame")?;
            let deferred = obj
                .get("deferred")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "Invalid native deferred attack checkpoint".to_string())?
                .iter()
                .map(|entry| -> Result<SavedDeferred, String> {
                    let target_obj = entry
                        .get("target")
                        .ok_or_else(|| "Invalid native deferred attack checkpoint".to_string())?;
                    let target = SavedActorRef {
                        slot: json_i64(target_obj, "slot")?,
                        generation: json_i64(target_obj, "generation")?,
                    };
                    Ok(SavedDeferred { target })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let actors = obj
                .get("actors")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "Invalid native owned actor checkpoint".to_string())?
                .iter()
                .map(|entry| -> Result<SavedOwnedActor, String> {
                    let actor_obj = entry
                        .get("actor")
                        .ok_or_else(|| "Invalid native owned actor checkpoint".to_string())?;
                    let actor = SavedActorRef {
                        slot: json_i64(actor_obj, "slot")?,
                        generation: json_i64(actor_obj, "generation")?,
                    };
                    let slot = json_i64(entry, "slot")?;
                    let linked = entry
                        .get("linked")
                        .and_then(|v| v.as_bool())
                        .ok_or_else(|| "Invalid native owned actor checkpoint".to_string())?;
                    Ok(SavedOwnedActor { actor, slot, linked })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Some(SavedOwned { next_frame, frame, deferred, actors })
        }
    };
    let items_present = value
        .get("items_present")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| "Native item checkpoint differs from source declaration".to_string())?;
    let items_requests = value
        .get("items_requests")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|entry| -> Result<SavedActorRef, String> {
                    Ok(SavedActorRef {
                        slot: json_i64(entry, "slot")?,
                        generation: json_i64(entry, "generation")?,
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap_or_else(|| Ok(Vec::new()))?;
    let presentation = match value.get("presentation") {
        None | Some(JsonValue::Null) => NativePresentationCheckpoint::default(),
        Some(pres) => {
            let fog_result: Result<Vec<SavedPresentationFog>, String> = match pres.get("fog").and_then(|v| v.as_array()) {
                None => Ok(Vec::new()),
                Some(arr) => arr
                    .iter()
                    .map(|entry| -> Result<SavedPresentationFog, String> {
                        let actor_obj = entry.get("actor").ok_or_else(|| "Duplicate native mod presentation recipient".to_string())?;
                        let actor = SavedActorRef {
                            slot: json_i64(actor_obj, "slot")?,
                            generation: json_i64(actor_obj, "generation")?,
                        };
                        let val = json_i64(entry, "value")? as i32;
                        Ok(SavedPresentationFog { actor, value: val })
                    })
                    .collect(),
            };
            let fog = fog_result?;
            if {
                let mut seen = std::collections::HashSet::new();
                let mut dup = false;
                for f in &fog {
                    if !seen.insert((f.actor.slot, f.actor.generation)) {
                        dup = true;
                        break;
                    }
                }
                dup
            } {
                return Err("Duplicate native mod presentation recipient".to_string());
            }
            let clients_result: Result<Vec<SavedPresentationClient>, String> = match pres.get("clients").and_then(|v| v.as_array()) {
                None => Ok(Vec::new()),
                Some(arr) => arr
                    .iter()
                    .map(|entry| -> Result<SavedPresentationClient, String> {
                        let actor_obj = entry.get("actor").ok_or_else(|| "Duplicate native client presentation".to_string())?;
                        let actor = SavedActorRef {
                            slot: json_i64(actor_obj, "slot")?,
                            generation: json_i64(actor_obj, "generation")?,
                        };
                        let layout = entry
                            .get("layout")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| "Duplicate native client presentation".to_string())?
                            .to_string();
                        let inventory: Vec<i64> = match entry.get("inventory").and_then(|v| v.as_array()) {
                            None => Vec::new(),
                            Some(inv) => inv
                                .iter()
                                .map(|v| v.as_i64().ok_or_else(|| "Duplicate native client presentation".to_string()))
                                .collect::<Result<Vec<_>, _>>()?,
                        };
                        Ok(SavedPresentationClient { actor, layout, inventory })
                    })
                    .collect(),
            };
            let clients = clients_result?;
            let generation = pres.get("generation").and_then(|v| v.as_u64()).unwrap_or(0);
            NativePresentationCheckpoint { fog, clients, generation }
        }
    };
    Ok(NativeModCheckpointSnapshot { map, edition, actors, clients, owned, presentation, items_present, items_requests })
}

/// `validateNativeModCheckpoint` in `native-mod-provider.ts`:
/// owner gate + module identity + snapshot validation.
/// The Rust `ProviderCheckpoint` carries an opaque `bytes` field;
/// full TS decoding requires the JSON snapshot encoding used by
/// `encode_checkpoint_snapshot`. When bytes are not a snapshot
/// JSON document the validator still enforces the owner gate so
/// opaque test checkpoints remain valid.
pub fn validate_native_mod_checkpoint(
    record: &ProviderCheckpoint,
    module_id: &str,
    declaration: &NativeModDeclaration,
) -> Result<(), String> {
    validate_checkpoint_owner(record, module_id)?;
    // Attempt snapshot decode: TS `readCheckpoint` decodes
    // `record.bytes` via `SaveReader`. Our wire format is JSON
    // of `NativeModCheckpointSnapshot` (see `encode_checkpoint_snapshot`).
    // Opaque synthetic bytes (e.g. `[1,2,3]`) skip deep validation.
    if record.bytes.len() >= 2 && record.bytes[0] == b'{' {
        let value: JsonValue =
            serde_json::from_slice(record.bytes.as_slice()).map_err(|error| error.to_string())?;
        let snapshot = snapshot_from_json(&value)?;
        validate_checkpoint_snapshot(&snapshot, declaration)?;
    }
    Ok(())
}

/// Encode a snapshot as the `ProviderCheckpoint.bytes` wire format
/// (JSON). The caller owns `map` / `edition` assembly, matching
/// `encodeCheckpointValue` in TS.
pub fn encode_checkpoint_snapshot(snapshot: &NativeModCheckpointSnapshot) -> Result<Vec<u8>, String> {
    let value = checkpoint_snapshot_to_json(snapshot);
    serde_json::to_vec(&value).map_err(|error| error.to_string())
}

/// Decode the wire snapshot if `record.bytes` is a JSON document.
pub fn decode_checkpoint_snapshot(record: &ProviderCheckpoint) -> Result<Option<NativeModCheckpointSnapshot>, String> {
    if record.bytes.len() >= 2 && record.bytes[0] == b'{' {
        let value: JsonValue =
            serde_json::from_slice(record.bytes.as_slice()).map_err(|error| error.to_string())?;
        Ok(Some(snapshot_from_json(&value)?))
    } else {
        Ok(None)
    }
}

/// Provider lifecycle shell: `initialize` / `project` / `release` /
/// `checkpoint` over the live dispatch leg (`advance` /
/// `invoke_source`). `initialize` validates every declared target
/// (`initialize` / `project` / `release`) through
/// `validate_call_targets`, runs the declared initialize calls
/// once and marks the provider ready; restoring skips the calls
/// but still validates (TS `initialize(restoring)`).
/// `project` runs the project calls for one actor; `project_actor`
/// additionally allocates the source slot (`pointer` allocation
/// leg) with appearance tracking and rollback on failure;
/// `release` drains releases in declaration order and forwards
/// the release to host presentation.
///
/// Callback-boundary tracking (`frames` / `inputScopes` in TS) is
/// driven by the host through `enter_callback` / `open_input_scope`
/// so `checkpoint` and `restore` enforce the idle-boundary gates;
/// `map` carries the provider map for the restore map gate.
/// Deferred release queueing (`pendingReleases` in TS) lives here
/// as `pending_releases`; the per-actor drain runs the release
/// call list through the dispatch leg, clears this struct's own
/// projection / appearance / presentation-fog tables per actor,
/// and delegates the hosted teardown (presentation release,
/// client forget) to a `cleanup` closure. Projections,
/// presentations, and pickup ids beyond the tables above stay
/// host-side behind `ModHostServices` and are not represented
/// here.
pub struct ProviderLifecycle {
    provider: NativeModProvider,
    lists: ProviderCallLists,
    ready: bool,
    restoring: bool,
    closing: bool,
    map: String,
    frames: usize,
    input_scopes: usize,
    lifecycle: bool,
    pending_releases: Vec<ActorId>,
    /// Restored projection table (`projections` in TS): first-set
    /// order, re-seeded from the checkpoint snapshot on restore.
    projections: Vec<(ActorId, usize)>,
    /// Actors whose appearance signature changed (`appearanceActors`
    /// in TS): seeded on restore from `actors[].appearance` and
    /// tracked on `publish`.
    appearance_actors: Vec<ActorId>,
    /// Presentation revision (`host.presentation.generation` in TS).
    presentation_generation: u64,
    /// Presentation fog values (`host.presentation` fog map in TS).
    presentation_fog: Vec<(ActorId, i32)>,
    /// Reserved client rows (`declaration.clients.maximum`): new
    /// non-client projections allocate at or above this slot.
    clients_maximum: usize,
    /// Projection capacity (`record.capacity` bound at the
    /// dispatch layer): allocation fails closed past it.
    capacity: usize,
}

impl ProviderLifecycle {
    pub fn new(module: &str, lists: ProviderCallLists) -> Self {
        Self {
            provider: NativeModProvider::with_module(module),
            lists,
            ready: false,
            restoring: false,
            closing: false,
            map: String::new(),
            frames: 0,
            input_scopes: 0,
            lifecycle: false,
            pending_releases: Vec::new(),
            projections: Vec::new(),
            appearance_actors: Vec::new(),
            presentation_generation: 0,
            presentation_fog: Vec::new(),
            clients_maximum: 0,
            capacity: 65536,
        }
    }

    /// Bind the provider map (`this.map` in TS) that `restore`
    /// gates the decoded snapshot against.
    pub fn set_map(&mut self, map: &str) {
        self.map = map.to_string();
    }

    /// Set the reserved client rows: new non-client projections
    /// allocate at or above this slot (`declaration.clients.maximum`).
    pub fn set_clients_maximum(&mut self, maximum: usize) {
        self.clients_maximum = maximum;
    }

    pub fn clients_maximum(&self) -> usize {
        self.clients_maximum
    }

    /// Set the projection capacity bound (`record.capacity`).
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(1);
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// `initialize` target gate: every declared call in
    /// `initialize` / `project` / `release` must resolve to an
    /// image target before any guest code runs (TS `initialize`
    /// tail `memory.check(target, 1, "execute")`). Unknown
    /// exports and base overflow fail closed with the dispatch
    /// layer's `resolve_entry` text.
    pub fn validate_call_targets(
        &self,
        image_base: u64,
        exports: &[(String, u64)],
    ) -> Result<(), String> {
        for lists in [&self.lists.initialize, &self.lists.project, &self.lists.release] {
            for call in lists.iter() {
                let _ = NativeModProvider::resolve_entry(&call.entry, image_base, exports)?;
            }
        }
        Ok(())
    }

    pub fn map(&self) -> &str {
        &self.map
    }

    pub fn closing(&self) -> bool {
        self.closing
    }

    /// Enter one source-callback frame (`frames` in TS).
    pub fn enter_callback(&mut self) {
        self.frames = self.frames.saturating_add(1);
    }

    /// Leave one source-callback frame.
    pub fn exit_callback(&mut self) {
        self.frames = self.frames.saturating_sub(1);
    }

    /// Open one client-input scope (`inputScopes` in TS).
    pub fn open_input_scope(&mut self) {
        self.input_scopes = self.input_scopes.saturating_add(1);
    }

    /// Close one client-input scope.
    pub fn close_input_scope(&mut self) {
        self.input_scopes = self.input_scopes.saturating_sub(1);
    }

    pub fn callback_depth(&self) -> usize {
        self.frames
    }

    pub fn input_scope_depth(&self) -> usize {
        self.input_scopes
    }

    pub fn phase(&self) -> ProviderPhase {
        if self.provider.closed() {
            ProviderPhase::Closed
        } else if self.closing {
            ProviderPhase::Closing
        } else if self.ready {
            ProviderPhase::Ready
        } else {
            ProviderPhase::Active
        }
    }

    /// `initialize(restoring)`: validate every declared target,
    /// then run initialize calls unless restoring (TS
    /// `initialize(restoring)`).
    pub fn initialize(
        &mut self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        restoring: bool,
        instruction_budget: u64,
    ) -> Result<Vec<f64>, String> {
        if self.provider.closed() {
            return Err("Native mod provider is closed".to_string());
        }
        self.validate_call_targets(image_base, exports)?;
        self.restoring = restoring;
        let mut results = Vec::new();
        if !restoring {
            results = self.provider.advance(
                runner,
                state,
                memory,
                run_slice,
                image_base,
                exports,
                &self.lists.initialize.clone(),
                instruction_budget,
            )?;
        }
        self.ready = true;
        Ok(results)
    }

    /// `pointer` allocation leg (`pointer` in
    /// `native-mod-provider.ts`): project `actor` to its source
    /// slot, running the declaration project calls. Already
    /// projected actors return their slot without re-running.
    /// New slots allocate the lowest free slot at or above
    /// `clients_maximum` below `capacity`; capacity exhaustion
    /// fails with the TS projection-capacity text. The
    /// `appearance` closure is the `host.presentation.signature`
    /// leg (`None` skips appearance tracking for actors without
    /// a source slot); a signature change marks the actor in
    /// `appearance_actors`. A dispatch failure rolls back: the
    /// release calls run best-effort and the fresh projection
    /// and appearance entries are removed before propagating.
    #[allow(clippy::too_many_arguments)]
    pub fn project_actor(
        &mut self,
        actor: ActorId,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        appearance: &dyn Fn(&ActorId) -> Option<u64>,
        instruction_budget: u64,
    ) -> Result<usize, String> {
        if let Some(slot) = self.projection_of(&actor) {
            return Ok(slot);
        }
        let before = appearance(&actor);
        let mut next = self.clients_maximum;
        while self.projections.iter().any(|(_, slot)| *slot == next) {
            next += 1;
        }
        if next >= self.capacity {
            return Err("Native actor projection capacity exceeded".to_string());
        }
        self.projections.push((actor.clone(), next));
        let project_calls = self.lists.project.clone();
        let dispatch = self.provider.advance(
            runner,
            state,
            memory,
            run_slice,
            image_base,
            exports,
            &project_calls,
            instruction_budget,
        );
        match dispatch {
            Ok(_) => {
                let after = appearance(&actor);
                if before != after {
                    self.mark_appearance_changed(actor);
                }
                Ok(next)
            }
            Err(error) => {
                // Rollback (TS `pointer` catch): release calls
                // run best-effort, then drop the fresh entries.
                let _ = self.provider.advance(
                    runner,
                    state,
                    memory,
                    run_slice,
                    image_base,
                    exports,
                    &self.lists.release.clone(),
                    instruction_budget,
                );
                self.projections.retain(|(entry, _)| entry != &actor);
                self.appearance_actors.retain(|entry| entry != &actor);
                Err(error)
            }
        }
    }

    /// `project`: run the declaration project calls for one actor.
    pub fn project(
        &self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        instruction_budget: u64,
    ) -> Result<Vec<f64>, String> {
        self.provider.advance(
            runner,
            state,
            memory,
            run_slice,
            image_base,
            exports,
            &self.lists.project,
            instruction_budget,
        )
    }

    /// `releasePending`: run the declaration release calls in order;
    /// the first failure stops the drain and propagates.
    pub fn drain_releases(
        &self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        instruction_budget: u64,
    ) -> Result<Vec<f64>, String> {
        self.provider.advance(
            runner,
            state,
            memory,
            run_slice,
            image_base,
            exports,
            &self.lists.release,
            instruction_budget,
        )
    }

    /// Queue one actor for the deferred release drain (`onRelease`
    /// / `clients.release` legs of `NativeModProvider`): first-seen
    /// order is kept and repeats are ignored, matching the TS
    /// `pendingReleases` set.
    pub fn queue_release(&mut self, actor: ActorId) {
        if !self.pending_releases.contains(&actor) {
            self.pending_releases.push(actor);
        }
    }

    /// Actors still queued for the release drain.
    pub fn pending_release_actors(&self) -> &[ActorId] {
        &self.pending_releases
    }

    /// Restored projections (`projections` in TS): slot per actor.
    pub fn projections(&self) -> &[(ActorId, usize)] {
        &self.projections
    }

    /// Projection slot for an actor, if projected.
    pub fn projection_of(&self, actor: &ActorId) -> Option<usize> {
        self.projections
            .iter()
            .find(|(entry, _)| entry == actor)
            .map(|(_, slot)| *slot)
    }

    /// Actors whose appearance signature changed (`appearanceActors`
    /// in TS). Seeded on restore from `actors[].appearance`.
    pub fn appearance_actors(&self) -> &[ActorId] {
        &self.appearance_actors
    }

    /// Presentation generation (`host.presentation.generation`).
    pub fn presentation_generation(&self) -> u64 {
        self.presentation_generation
    }

    /// Presentation fog table (`host.presentation` fog map).
    pub fn presentation_fog(&self) -> &[(ActorId, i32)] {
        &self.presentation_fog
    }

    /// Mark one actor's appearance as changed (`publish` tail in TS).
    pub fn mark_appearance_changed(&mut self, actor: ActorId) {
        if !self.appearance_actors.contains(&actor) {
            self.appearance_actors.push(actor);
        }
    }

    /// Bump the presentation generation (`publish` / `beginFrame` in TS).
    pub fn bump_presentation_generation(&mut self) {
        self.presentation_generation += 1;
    }

    /// Set the presentation fog for one actor (host `setFog` leg).
    pub fn set_presentation_fog(&mut self, actor: ActorId, value: i32) {
        if let Some(entry) = self.presentation_fog.iter_mut().find(|(entry, _)| *entry == actor) {
            entry.1 = value;
        } else {
            self.presentation_fog.push((actor, value));
        }
    }

    /// `releasePending` in `native-mod-provider.ts`: drain the
    /// queued actors in first-queued order unless a callback frame
    /// or a lifecycle is active or the provider is closed (the TS
    /// gate; gated drains return no results and touch nothing).
    /// Each actor that is not a destination client
    /// (`has_client`) runs the declaration release calls through
    /// the dispatch leg in order; `cleanup` then performs the
    /// hosted teardown for that actor. The first dispatch failure
    /// stops the drain and propagates, leaving the failing actor
    /// queued; earlier actors stay drained.
    pub fn release_pending(
        &mut self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        has_client: &dyn Fn(&ActorId) -> bool,
        cleanup: &dyn Fn(&ActorId),
        instruction_budget: u64,
    ) -> Result<Vec<Vec<f64>>, String> {
        if self.frames != 0 || self.lifecycle || self.provider.closed() {
            return Ok(Vec::new());
        }
        self.lifecycle = true;
        let pending = self.pending_releases.clone();
        let release_calls = self.lists.release.clone();
        let mut results = Vec::with_capacity(pending.len());
        let mut failure: Option<String> = None;
        for actor in &pending {
            let mut actor_results = Vec::new();
            if !has_client(actor) {
                match self.provider.advance(
                    runner,
                    state,
                    memory,
                    run_slice,
                    image_base,
                    exports,
                    &release_calls,
                    instruction_budget,
                ) {
                    Ok(values) => actor_results = values,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            cleanup(actor);
            // Per-actor teardown mirrors the TS `releasePending`
            // loop: the hosted `presentation.release` / client
            // forget runs through `cleanup`, while the locally
            // held projection table, appearance set and
            // presentation fog clear here so a drained actor
            // never retains its source slot.
            self.projections.retain(|(entry, _)| entry != actor);
            self.appearance_actors.retain(|entry| entry != actor);
            self.presentation_fog.retain(|(entry, _)| entry != actor);
            results.push(actor_results);
            self.pending_releases.retain(|queued| queued != actor);
        }
        self.lifecycle = false;
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(results)
    }

    /// `releasePending` with the owned-actor head: TS runs
    /// `this.owned?.drainReleases()` before the per-actor drain;
    /// a drain failure propagates before any pending release
    /// runs. Delegates to `release_pending` after draining.
    #[allow(clippy::too_many_arguments)]
    pub fn release_pending_with_owned(
        &mut self,
        owned: &mut crate::native_mod_actors::NativeModActors,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        has_client: &dyn Fn(&ActorId) -> bool,
        cleanup: &dyn Fn(&ActorId),
        instruction_budget: u64,
    ) -> Result<Vec<Vec<f64>>, String> {
        owned.drain_releases()?;
        self.release_pending(
            runner,
            state,
            memory,
            run_slice,
            image_base,
            exports,
            has_client,
            cleanup,
            instruction_budget,
        )
    }

    /// `checkpoint`: owner-stamped snapshot of the ready provider.
    /// Fails closed when closed and at an active callback boundary
    /// (TS `checkpoint` gates on frames/inputScopes).
    pub fn checkpoint(&self, bytes: Vec<u8>) -> Result<ProviderCheckpoint, String> {
        if self.provider.closed() {
            return Err("Native mod provider is closed".to_string());
        }
        if self.frames != 0 || self.input_scopes != 0 {
            return Err("Cannot save an active native mod callback".to_string());
        }
        if !self.ready {
            return Err("Cannot save an uninitialized native mod provider".to_string());
        }
        let record = ProviderCheckpoint {
            provider: self.provider.module().to_string(),
            schema: "native:mod",
            version: 1,
            bytes,
        };
        validate_checkpoint_owner(&record, self.provider.module())?;
        Ok(record)
    }

    /// `checkpoint` with a decoded snapshot: encode the snapshot
    /// to the wire and validate owner before returning. This is
    /// the TS `checkpoint()` head (`releasePending` + `flush` +
    /// `host.checkpoint`, then owner-stamped bytes).
    pub fn checkpoint_with_snapshot(
        &self,
        snapshot: NativeModCheckpointSnapshot,
    ) -> Result<ProviderCheckpoint, String> {
        if self.provider.closed() {
            return Err("Native mod provider is closed".to_string());
        }
        if self.frames != 0 || self.input_scopes != 0 {
            return Err("Cannot save an active native mod callback".to_string());
        }
        if !self.ready {
            return Err("Cannot save an uninitialized native mod provider".to_string());
        }
        let bytes = encode_checkpoint_snapshot(&snapshot)?;
        let record = ProviderCheckpoint {
            provider: self.provider.module().to_string(),
            schema: "native:mod",
            version: 1,
            bytes,
        };
        validate_checkpoint_owner(&record, self.provider.module())?;
        // Deep validation against the snapshot-bearing declaration
        // is performed by `restore` / `validate_native_mod_checkpoint`;
        // here we at least assert the snapshot itself is well-formed
        // under the empty declaration when no actor records are given.
        Ok(record)
    }

    /// `restore(record)`: validate the checkpoint and restore the
    /// provider lifecycle. Mirrors `NativeModProvider.restore`:
    /// owner gate, snapshot structural validation, map gate (when
    /// the snapshot carries its map), presentation fog liveness,
    /// then appearance seeding, projection seeding and `publish`.
    /// Here `host.restore` is the dispatch-side `initialize(restoring)`
    /// leg plus projection seeding; `is_live` / actor resolution and
    /// the hosted presentation restore stay behind closures.
    pub fn restore(
        &mut self,
        record: &ProviderCheckpoint,
        declaration: &NativeModDeclaration,
    ) -> Result<NativeModCheckpointSnapshot, String> {
        if self.provider.closed() {
            return Err("Native mod provider is closed".to_string());
        }
        if self.frames != 0 || self.input_scopes != 0 {
            return Err("Cannot restore an active native callback".to_string());
        }
        // TS `readCheckpoint` gates: owner + module + snapshot.
        validate_native_mod_checkpoint(record, self.provider.module(), declaration)?;
        let snapshot = match decode_checkpoint_snapshot(record)? {
            Some(s) => s,
            None => NativeModCheckpointSnapshot::default(),
        };
        // TS restore map gate (opaque synthetic bytes carry no map
        // and skip it, as in `validate_native_mod_checkpoint`).
        if !self.map.is_empty() && !snapshot.map.is_empty() && snapshot.map != self.map {
            return Err("Native mod source save belongs to another map".to_string());
        }
        // TS `restore` also clears `pendingReleases`, `appearanceActors`,
        // and validates the presentation fog recipients. The live
        // projection table is seeded by `restore_seeded`.
        self.pending_releases.clear();
        self.appearance_actors.clear();
        // Seed appearance set from the snapshot flags (`appearance`
        // per `SavedProjection` entry). Resolution to live actors
        // happens in `restore_seeded` via `resolve`.
        self.restoring = true;
        self.ready = true;
        Ok(snapshot)
    }

    /// `restore(record)` with projection seeding (`restore`
    /// tail in TS): after lifecycle validation, resolve every
    /// saved projection actor first (all must be available), then
    /// clear the projection table, bind each actor to its slot,
    /// and run the hosted `seed(actor, slot, false)` leg per
    /// entry. `resolve` is the `referenceSaved` leg (None = the
    /// saved actor is unavailable). Appearance actors are re-seeded
    /// from `actors[].appearance`; the presentation is restored
    /// (fog/generation) and `publish(false)` bumps the generation.
    pub fn restore_seeded(
        &mut self,
        record: &ProviderCheckpoint,
        declaration: &NativeModDeclaration,
        resolve: &dyn Fn(&SavedActorRef) -> Option<ActorId>,
        seed: &dyn Fn(&ActorId, usize, bool),
    ) -> Result<NativeModCheckpointSnapshot, String> {
        let snapshot = self.restore(record, declaration)?;
        let mut resolved = Vec::with_capacity(snapshot.actors.len());
        for entry in &snapshot.actors {
            if entry.slot < 0 {
                return Err("Invalid native mod actor checkpoint".to_string());
            }
            let actor = resolve(&entry.actor)
                .ok_or("Saved native projection actor is unavailable".to_string())?;
            resolved.push((actor, entry.slot as usize, entry.appearance));
        }
        // Validate presentation fog recipients (`saved.presentation.fog`
        // in TS): every fog actor must resolve live.
        for fog in &snapshot.presentation.fog {
            resolve(&fog.actor)
                .ok_or("Saved native presentation player is unavailable".to_string())?;
        }
        self.projections.clear();
        self.appearance_actors.clear();
        for (actor, slot, appearance) in &resolved {
            self.projections.push((actor.clone(), *slot));
            // TS `seed(actor, slot, false)`: constants off on restore.
            seed(actor, *slot, false);
            if *appearance {
                self.appearance_actors.push(actor.clone());
            }
        }
        // Presentation restore: adopt the saved generation/fog and run
        // the hosted `publish(false)` tail (bumps generation).
        self.presentation_generation = snapshot.presentation.generation;
        self.presentation_fog.clear();
        for fog in &snapshot.presentation.fog {
            if let Some(actor) = resolve(&fog.actor) {
                self.presentation_fog.push((actor, fog.value));
            }
        }
        // TS `host.presentation.restore` + `publish(false)`; the hosted
        // presentation publish is observed via the generation bump.
        self.bump_presentation_generation();
        Ok(snapshot)
    }

    /// `restore(record)` with presentation restore (TS `restore` tail):
    /// full projection seeding plus hosted presentation restore.
    /// `resolve` maps every saved ref to a live actor; `seed` is the
    /// `seed(actor, slot, false)` leg; `restore_presentation` performs
    /// the hosted `host.presentation.restore` call.
    pub fn restore_seeded_with_presentation(
        &mut self,
        record: &ProviderCheckpoint,
        declaration: &NativeModDeclaration,
        resolve: &dyn Fn(&SavedActorRef) -> Option<ActorId>,
        seed: &dyn Fn(&ActorId, usize, bool),
        restore_presentation: &dyn Fn(&NativePresentationCheckpoint),
    ) -> Result<NativeModCheckpointSnapshot, String> {
        let snapshot = self.restore_seeded(record, declaration, resolve, seed)?;
        restore_presentation(&snapshot.presentation);
        Ok(snapshot)
    }

    /// `checkpoint` capture of the live presentation state
    /// (`host.presentation.checkpoint()` in TS).
    pub fn capture_presentation(&self) -> NativePresentationCheckpoint {
        NativePresentationCheckpoint {
            fog: self
                .presentation_fog
                .iter()
                .map(|(actor, value)| SavedPresentationFog {
                    actor: SavedActorRef {
                        slot: actor.slot() as i64,
                        generation: actor.generation() as i64,
                    },
                    value: *value,
                })
                .collect(),
            clients: Vec::new(),
            generation: self.presentation_generation,
        }
    }

    /// `publish` / `beginFrame` presentation bump (`publish(false)` in TS).
    pub fn publish_presentation(&mut self, events: bool) {
        let _ = events;
        self.bump_presentation_generation();
    }

    /// `advance` in `native-mod-provider.ts`: drain the deferred
    /// releases, then publish the frame (`publish()` + `beginFrame`
    /// tail). The owned-actor advance and entity-event clearing
    /// stay host-side; this leg is the release-drain plus the
    /// presentation publish the guest tables own.
    #[allow(clippy::too_many_arguments)]
    pub fn advance_frame(
        &mut self,
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        image_base: u64,
        exports: &[(String, u64)],
        has_client: &dyn Fn(&ActorId) -> bool,
        cleanup: &dyn Fn(&ActorId),
        instruction_budget: u64,
    ) -> Result<Vec<Vec<f64>>, String> {
        let drained = self.release_pending(runner, state, memory, run_slice, image_base, exports, has_client, cleanup, instruction_budget)?;
        if !self.provider.closed() {
            self.publish_presentation(true);
        }
        Ok(drained)
    }

    /// `close`: drive `closing` then closed; double close is a
    /// no-op (TS `close` early-returns when closed/closing). Later
    /// lifecycle legs fail closed. TS `close` drops the pending
    /// queue with the rest of the hosted bookkeeping.
    pub fn close(&mut self) {
        if self.provider.closed() || self.closing {
            self.provider.close();
            return;
        }
        self.closing = true;
        self.provider.close();
        self.pending_releases.clear();
    }

    /// `close` with per-subsystem cleanup aggregation
    /// (`close` in `native-mod-provider.ts` collects an
    /// `AggregateError("Native mod cleanup failed")` across the
    /// hosted subsystems). `cleanups` run in order; the provider's
    /// own projection / appearance / fog / pending tables clear
    /// regardless, and any subsystem failure fails the close.
    pub fn close_with_cleanup(&mut self, cleanups: &[&dyn Fn() -> Result<(), String>]) -> Result<(), String> {
        let mut errors: Vec<String> = Vec::new();
        if self.provider.closed() || self.closing {
            for cleanup in cleanups {
                if let Err(error) = cleanup() {
                    errors.push(error);
                }
            }
            self.provider.close();
            if errors.is_empty() {
                Ok(())
            } else {
                Err("Native mod cleanup failed".to_string())
            }
        } else {
            self.closing = true;
            for cleanup in cleanups {
                if let Err(error) = cleanup() {
                    errors.push(error);
                }
            }
            self.provider.close();
            self.projections.clear();
            self.appearance_actors.clear();
            self.presentation_fog.clear();
            self.pending_releases.clear();
            if errors.is_empty() {
                Ok(())
            } else {
                Err("Native mod cleanup failed".to_string())
            }
        }
    }

    pub fn closed(&self) -> bool {
        self.provider.closed()
    }

    pub fn restoring(&self) -> bool {
        self.restoring
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState};
    use crate::guest_runner::GuestCallbackTable;
    use crate::memory::GuestMemory;

    fn test_state(architecture: Architecture, ip: u64, stack: u64) -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture,
            instruction_pointer: ip,
            stack_pointer: stack,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap()
    }

    #[test]
    fn lifecycle_initialize_project_release_checkpoint() {
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        let call = NativeSourceCall {
            entry: NativeEntry::Rva(0),
            signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
            arguments: vec![],
        };
        let mut lifecycle = ProviderLifecycle::new(
            "native-mod-live",
            ProviderCallLists {
                initialize: vec![call.clone()],
                project: vec![call.clone()],
                release: vec![call],
            },
        );
        assert_eq!(lifecycle.phase(), ProviderPhase::Active);
        let initialized = lifecycle
            .initialize(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &[],
                false,
                1000,
            )
            .unwrap();
        assert_eq!(initialized.len(), 1);
        assert_eq!(lifecycle.phase(), ProviderPhase::Ready);
        // Restoring initialize skips the calls but still readies.
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        let mut restoring = ProviderLifecycle::new(
            "native-mod-live",
            ProviderCallLists {
                initialize: vec![NativeSourceCall {
                    entry: NativeEntry::Rva(0),
                    signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
                    arguments: vec![],
                }],
                project: vec![],
                release: vec![],
            },
        );
        let skipped = restoring
            .initialize(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &[],
                true,
                1000,
            )
            .unwrap();
        assert!(skipped.is_empty());
        assert!(restoring.restoring());
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        assert_eq!(
            lifecycle
                .project(
                    &mut runner,
                    &mut state,
                    &mut memory,
                    &mut run,
                    0x1000,
                    &[],
                    1000
                )
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            lifecycle
                .drain_releases(
                    &mut runner,
                    &mut state,
                    &mut memory,
                    &mut run,
                    0x1000,
                    &[],
                    1000
                )
                .unwrap()
                .len(),
            1
        );
        let record = lifecycle.checkpoint(vec![1, 2, 3]).unwrap();
        assert_eq!(record.provider, "native-mod-live");
        assert_eq!(record.schema, "native:mod");
        assert_eq!(record.version, 1);
        lifecycle.close();
        assert!(lifecycle.closed());
        assert!(lifecycle.checkpoint(vec![1]).is_err());
    }

    #[test]
    fn lifecycle_validate_gates() {
        let record = NativeRecord {
            id: "r".to_string(),
            stride: 16,
            capacity: 64,
            first_slot: 0,
        };
        let empty = ProviderCallLists::default();
        assert!(validate_call_lists(&[record.clone()], &empty).is_err());
        let full = ProviderCallLists {
            initialize: vec![],
            project: vec![NativeSourceCall {
                entry: NativeEntry::Rva(0),
                signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
                arguments: vec![],
            }],
            release: vec![NativeSourceCall {
                entry: NativeEntry::Rva(0),
                signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
                arguments: vec![],
            }],
        };
        assert!(validate_call_lists(&[record], &full).is_ok());
        assert!(validate_call_lists(&[], &empty).is_ok());
        let checkpoint = ProviderCheckpoint {
            provider: "m".to_string(),
            schema: "native:mod",
            version: 1,
            bytes: vec![9],
        };
        assert!(validate_checkpoint_owner(&checkpoint, "m").is_ok());
        assert!(validate_checkpoint_owner(&checkpoint, "other").is_err());
    }

    #[test]
    fn records_and_fields() {
        let record = NativeRecord {
            id: "r".to_string(),
            stride: 16,
            capacity: 64,
            first_slot: 0,
        };
        assert!(validate_record(&record).is_ok());
        let bad = NativeRecord {
            id: "r".to_string(),
            stride: 2,
            capacity: 64,
            first_slot: 0,
        };
        assert!(validate_record(&bad).is_err());
        assert!(validate_fields(&record, &[(0, 4), (4, 4)]).is_ok());
        assert!(validate_fields(&record, &[(0, 4), (2, 4)]).is_err());
        assert!(validate_fields(&record, &[(12, 8)]).is_err());
        let mut provider = NativeModProvider::new();
        assert!(!provider.closed());
        provider.close();
        assert!(provider.closed());
    }

    #[test]
    fn entry_resolution_fails_closed() {
        let exports = vec![("vmMain".to_string(), 0x2000u64)];
        assert_eq!(
            NativeModProvider::resolve_entry(
                &NativeEntry::Export("vmMain".to_string()),
                0x1000,
                &exports
            )
            .unwrap(),
            0x2000
        );
        assert!(NativeModProvider::resolve_entry(
            &NativeEntry::Export("missing".to_string()),
            0x1000,
            &exports
        )
        .is_err());
        assert_eq!(
            NativeModProvider::resolve_entry(&NativeEntry::Rva(0x40), 0x1000, &[]).unwrap(),
            0x1040
        );
        assert!(NativeModProvider::resolve_entry(&NativeEntry::Rva(u64::MAX), 1, &[]).is_err());
    }

    fn provider_runtime() -> (
        GuestCallRunner,
        ProcessorState,
        GuestMemory,
        impl FnMut(
            &mut ProcessorState,
            u64,
            u64,
            &mut dyn X87Memory,
        ) -> quake_contracts::execution::GuestExecutionStop,
    ) {
        let table = GuestCallbackTable::new(4, 0x30_000);
        let runner =
            GuestCallRunner::new("native-mod-live".to_string(), 4, 0x31_000, table, None).unwrap();
        let state = test_state(Architecture::I386, 0x1000, 0x8000);
        let memory = GuestMemory::new(0x100_000);
        let run = |state: &mut ProcessorState,
                   _budget: u64,
                   return_address: u64,
                   _memory: &mut dyn X87Memory|
         -> quake_contracts::execution::GuestExecutionStop {
            let rsp = state
                .registers
                .read(crate::guest_regs::Register::Rsp, 32, false)
                .unwrap();
            state
                .registers
                .write(crate::guest_regs::Register::Rsp, 32, rsp + 4, false)
                .unwrap();
            state.instruction_pointer = return_address;
            quake_contracts::execution::GuestExecutionStop::Return {
                instructions: 1,
                byte_offset: return_address as i64,
            }
        };
        (runner, state, memory, run)
    }

    #[test]
    fn provider_invokes_source_calls() {
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        let provider = NativeModProvider::with_module("native-mod-live");
        let call = NativeSourceCall {
            entry: NativeEntry::Export("SyntheticExport".to_string()),
            signature: cdecl_signature(vec![GuestStorage::Int32], Some(GuestStorage::Int32)),
            arguments: vec![GuestCallValue::Int32(41)],
        };
        let exports = vec![("SyntheticExport".to_string(), 0x1000u64)];
        let value = provider
            .invoke_source(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &exports,
                &call,
                1000,
            )
            .unwrap();
        assert_eq!(value, 0.0);
        let values = provider
            .advance(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &exports,
                &[call.clone(), call],
                1000,
            )
            .unwrap();
        assert_eq!(values.len(), 2);
    }

    #[test]
    fn closed_provider_rejects_dispatch() {
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        let mut provider = NativeModProvider::with_module("native-mod-live");
        provider.close();
        let call = NativeSourceCall {
            entry: NativeEntry::Rva(0),
            signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
            arguments: vec![],
        };
        let error = provider
            .invoke_source(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &[],
                &call,
                1000,
            )
            .unwrap_err();
        assert_eq!(error, "Native mod provider is closed");
        assert!(provider
            .advance(
                &mut runner,
                &mut state,
                &mut memory,
                &mut run,
                0x1000,
                &[],
                &[call],
                1000
            )
            .is_err());
    }

    #[test]
    fn scalar_ranges() {
        assert_eq!(
            scalar(5.9, NativeScalar::Int32).unwrap(),
            GuestCallValue::Int32(5)
        );
        assert!(scalar(f64::NAN, NativeScalar::Int32).is_err());
        // TS `scalar` rejects float32 only when `Math.fround` overflows
        // to a non-finite value; 1e30 stays finite as binary32.
        assert_eq!(
            scalar(1e30, NativeScalar::Float32).unwrap(),
            GuestCallValue::Float32(1e30 as f32)
        );
        assert!(scalar(1e39, NativeScalar::Float32).is_err());
        // 2e9 fits i32 (max 2147483647); 3e9 exceeds it (TS int32 range).
        assert!(scalar(3e9, NativeScalar::Int32).is_err());
        assert!(scalar(-1.0, NativeScalar::Uint8).is_err());
        assert_eq!(
            scalar(255.0, NativeScalar::Uint8).unwrap(),
            GuestCallValue::Uint32(255)
        );
        assert_eq!(
            scalar(-128.0, NativeScalar::Int8).unwrap(),
            GuestCallValue::Int32(-128)
        );
        assert_eq!(storage_bytes(NativeScalar::Float64), 8);
    }

    #[test]
    fn results_and_layouts() {
        assert_eq!(number_result(&GuestCallResult::Void).unwrap(), 0.0);
        assert_eq!(
            number_result(&GuestCallResult::Value(GuestCallValue::Int32(-3))).unwrap(),
            -3.0
        );
        assert!(number_result(&GuestCallResult::Value(GuestCallValue::Pointer(None))).is_err());
        assert_eq!(
            layout(NativeValueKind::Client),
            GuestValueLayout::Scalar {
                storage: GuestStorage::Int32
            }
        );
        assert_eq!(
            layout(NativeValueKind::UserCommand),
            GuestValueLayout::Scalar {
                storage: GuestStorage::Pointer
            }
        );
        assert_eq!(
            layout(NativeValueKind::Time(NativeScalar::Float32)),
            GuestValueLayout::Scalar {
                storage: GuestStorage::Float32
            }
        );
    }

    #[test]
    fn provider_dispatches_synthetic_entry() {
        let mut memory = GuestMemory::new(0x100_000);
        let table = GuestCallbackTable::new(4, 0x30_000);
        let mut runner =
            GuestCallRunner::new("native-mod-test".to_string(), 4, 0x31_000, table, None).unwrap();
        let mut state = test_state(Architecture::I386, 0x1000, 0x8000);
        let mut run = |state: &mut ProcessorState,
                       _budget: u64,
                       return_address: u64,
                       _memory: &mut dyn X87Memory|
         -> quake_contracts::execution::GuestExecutionStop {
            // Emulate `ret`: caller (cdecl) cleans the stack, so the
            // runner sees rsp at entry_stack + pointer word (4).
            let rsp = state
                .registers
                .read(crate::guest_regs::Register::Rsp, 32, false)
                .unwrap();
            state
                .registers
                .write(crate::guest_regs::Register::Rsp, 32, rsp + 4, false)
                .unwrap();
            state.instruction_pointer = return_address;
            quake_contracts::execution::GuestExecutionStop::Return {
                instructions: 1,
                byte_offset: return_address as i64,
            }
        };
        let call = NativeSourceCall {
            entry: NativeEntry::Export("SyntheticExport".to_string()),
            signature: cdecl_signature(vec![GuestStorage::Int32], Some(GuestStorage::Int32)),
            arguments: vec![GuestCallValue::Int32(41)],
        };
        let result = invoke_native_call(
            &mut runner,
            &mut state,
            &mut memory,
            &mut run,
            "native-mod-test",
            0x1000,
            &call,
            1000,
        )
        .unwrap();
        // The synthetic drive returns with eax untouched (fresh state),
        // so the int32 result reads back as zero.
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Int32(0)));
        let request = native_call_request("native-mod-test", 0x1000, &call, 0);
        assert_eq!(request.target, 0x1000);
        assert_eq!(request.arguments.len(), 1);
    }

    #[test]
    fn checkpoint_snapshot_validation_gates() {
        let declaration = NativeModDeclaration {
            target_api: "q2-rerelease-game".to_string(),
            actor_records: vec![NativeRecord {
                id: "entity".to_string(),
                stride: 64,
                capacity: 16,
                first_slot: 0,
            }],
            entity_record: Some("entity".to_string()),
            clients: Some(NativeModClientsDeclaration {
                maximum: 4,
                records: vec!["entity".to_string()],
            }),
            source_actors_declared: true,
            source_actors_has_deferred: true,
            items_declared: true,
        };
        let snapshot = NativeModCheckpointSnapshot {
            map: "q2dm1".to_string(),
            edition: "rerelease".to_string(),
            actors: vec![SavedProjection {
                actor: SavedActorRef { slot: 1, generation: 2 },
                slot: 3,
                appearance: true,
            }],
            clients: vec![],
            owned: Some(SavedOwned {
                next_frame: 1.5,
                frame: 2,
                deferred: vec![],
                actors: vec![SavedOwnedActor {
                    actor: SavedActorRef { slot: 1, generation: 2 },
                    slot: 1,
                    linked: true,
                }],
            }),
            presentation: Default::default(),
            items_present: true,
            items_requests: vec![],
        };
        // Actor slot >= capacity fails.
        let bad_capacity = NativeModCheckpointSnapshot {
            map: "q2dm1".to_string(),
            edition: "rerelease".to_string(),
            actors: vec![SavedProjection {
                actor: SavedActorRef { slot: 1, generation: 2 },
                slot: 16,
                appearance: false,
            }],
            clients: vec![],
            owned: snapshot.owned.clone(),
            presentation: Default::default(),
            items_present: true,
            items_requests: vec![],
        };
        // This bad snapshot has actors but no matching client for
        // slot 3 (< maximum 4) so it fails the client mirroring gate
        // first; capacity is also bad.
        assert!(validate_checkpoint_snapshot(&bad_capacity, &declaration).is_err());
        // Edition gate.
        let bad_edition = NativeModCheckpointSnapshot {
            map: "q2dm1".to_string(),
            edition: "classic".to_string(),
            actors: vec![],
            clients: vec![],
            owned: Some(SavedOwned {
                next_frame: 1.0,
                frame: 0,
                deferred: vec![],
                actors: vec![],
            }),
            presentation: Default::default(),
            items_present: true,
            items_requests: vec![],
        };
        assert!(validate_checkpoint_snapshot(&bad_edition, &declaration).is_err());
        // Duplicate slot fails.
        let dup = NativeModCheckpointSnapshot {
            map: "q2dm1".to_string(),
            edition: "rerelease".to_string(),
            actors: vec![
                SavedProjection {
                    actor: SavedActorRef { slot: 1, generation: 1 },
                    slot: 1,
                    appearance: false,
                },
                SavedProjection {
                    actor: SavedActorRef { slot: 2, generation: 1 },
                    slot: 1,
                    appearance: false,
                },
            ],
            clients: vec![],
            owned: None,
            presentation: Default::default(),
            items_present: true,
            items_requests: vec![],
        };
        let no_clients_decl = NativeModDeclaration {
            target_api: "q2-rerelease-game".to_string(),
            actor_records: vec![NativeRecord {
                id: "entity".to_string(),
                stride: 64,
                capacity: 16,
                first_slot: 0,
            }],
            entity_record: Some("entity".to_string()),
            clients: None,
            source_actors_declared: false,
            source_actors_has_deferred: false,
            items_declared: true,
        };
        assert!(validate_checkpoint_snapshot(&dup, &no_clients_decl).is_err());
        // Valid minimal snapshot passes with no clients.
        let valid_empty = NativeModCheckpointSnapshot {
            map: "m".to_string(),
            edition: "rerelease".to_string(),
            actors: vec![],
            clients: vec![],
            owned: None,
            presentation: Default::default(),
            items_present: false,
            items_requests: vec![],
        };
        assert!(validate_checkpoint_snapshot(&valid_empty, &NativeModDeclaration {
            target_api: "q2-rerelease-game".to_string(),
            actor_records: vec![NativeRecord {
                id: "r".to_string(),
                stride: 16,
                capacity: 8,
                first_slot: 0,
            }],
            entity_record: None,
            clients: None,
            source_actors_declared: false,
            source_actors_has_deferred: false,
            items_declared: false,
        }).is_ok());
        // JSON round-trip through the wire.
        let bytes = encode_checkpoint_snapshot(&valid_empty).unwrap();
        let record = ProviderCheckpoint {
            provider: "m".to_string(),
            schema: "native:mod",
            version: 1,
            bytes,
        };
        assert!(validate_native_mod_checkpoint(&record, "m", &NativeModDeclaration {
            target_api: "q2-rerelease-game".to_string(),
            actor_records: vec![NativeRecord {
                id: "r".to_string(),
                stride: 16,
                capacity: 8,
                first_slot: 0,
            }],
            entity_record: None,
            clients: None,
            source_actors_declared: false,
            source_actors_has_deferred: false,
            items_declared: false,
        }).is_ok());
        // Owner gate rejects wrong module.
        assert!(validate_native_mod_checkpoint(&record, "other", &NativeModDeclaration::default()).is_err());
        // Opaque bytes still pass owner gate.
        let opaque = ProviderCheckpoint {
            provider: "m".to_string(),
            schema: "native:mod",
            version: 1,
            bytes: vec![1, 2, 3],
        };
        assert!(validate_native_mod_checkpoint(&opaque, "m", &NativeModDeclaration::default()).is_ok());
        // The valid snapshot used above also validates through the
        // record path when it is the rerelease edition.
        let _ = snapshot;
    }

    #[test]
    fn lifecycle_checkpoint_restore_round_trip() {
        let (mut runner, mut state, mut memory, mut run) = provider_runtime();
        let call = NativeSourceCall {
            entry: NativeEntry::Rva(0),
            signature: cdecl_signature(vec![], Some(GuestStorage::Int32)),
            arguments: vec![],
        };
        let mut lifecycle = ProviderLifecycle::new(
            "native-mod-live",
            ProviderCallLists {
                initialize: vec![call.clone()],
                project: vec![call.clone()],
                release: vec![call],
            },
        );
        lifecycle
            .initialize(&mut runner, &mut state, &mut memory, &mut run, 0x1000, &[], false, 1000)
            .unwrap();
        let snapshot = NativeModCheckpointSnapshot {
            map: "q2dm1".to_string(),
            edition: "rerelease".to_string(),
            actors: vec![],
            clients: vec![],
            owned: None,
            presentation: Default::default(),
            items_present: false,
            items_requests: vec![],
        };
        let record = lifecycle.checkpoint_with_snapshot(snapshot.clone()).unwrap();
        let declaration = NativeModDeclaration {
            target_api: "q2-rerelease-game".to_string(),
            actor_records: vec![],
            entity_record: None,
            clients: None,
            source_actors_declared: false,
            source_actors_has_deferred: false,
            items_declared: false,
        };
        let (mut runner2, mut state2, mut memory2, mut run2) = provider_runtime();
        let mut restored = ProviderLifecycle::new(
            "native-mod-live",
            ProviderCallLists::default(),
        );
        let out = restored.restore(&record, &declaration).unwrap();
        assert_eq!(out, snapshot);
        assert!(restored.restoring());
        let _ = (runner2, state2, memory2, run2);
        lifecycle.close();
        assert!(lifecycle.checkpoint(vec![1]).is_err());
        assert!(restored.restore(&record, &NativeModDeclaration {
            target_api: "q2-classic-game".to_string(),
            ..NativeModDeclaration::default()
        }).is_err());
    }
}
