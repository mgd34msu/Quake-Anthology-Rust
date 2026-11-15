// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod provider dispatch over the guest call runner.
//! Dispatch seam of `NativeModProvider` in
//! `src/compat/q2/native-mod-provider.ts`: build one `GuestCallRequest`
//! per source call and drive it through `GuestCallRunner::invoke`.
//! Scalar conversion, value layout, and numeric result extraction
//! mirror the `scalar` / `layout` / `numberResult` helpers plus
//! `storageBytes` in the same file. The full provider lifecycle
//! (`initialize` / `project` / `release` / checkpoint) stays host-side
//! (`ModHostServices`); only the dispatch leg lives here.
//!
//! NEEDS-LIB-REGISTRATION: no new module for this file (registered).

use std::collections::HashSet;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};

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

/// Provider lifecycle shell: `initialize` / `project` / `release` /
/// `checkpoint` over the live dispatch leg (`advance` /
/// `invoke_source`). `initialize` runs the declared initialize
/// calls once and marks the provider ready; restoring skips the
/// calls (TS `initialize(restoring)`). `project` runs the project
/// calls for one actor; `release` drains releases in declaration
/// order and forwards the release to host presentation.
pub struct ProviderLifecycle {
    provider: NativeModProvider,
    lists: ProviderCallLists,
    ready: bool,
    restoring: bool,
}

impl ProviderLifecycle {
    pub fn new(module: &str, lists: ProviderCallLists) -> Self {
        Self {
            provider: NativeModProvider::with_module(module),
            lists,
            ready: false,
            restoring: false,
        }
    }

    pub fn phase(&self) -> ProviderPhase {
        if self.provider.closed() {
            ProviderPhase::Closed
        } else if self.ready {
            ProviderPhase::Ready
        } else {
            ProviderPhase::Active
        }
    }

    /// `initialize(restoring)`: run initialize calls unless restoring.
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

    /// `checkpoint`: owner-stamped snapshot of the ready provider.
    pub fn checkpoint(&self, bytes: Vec<u8>) -> Result<ProviderCheckpoint, String> {
        if self.provider.closed() {
            return Err("Native mod provider is closed".to_string());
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

    /// `close`: mark closed; later lifecycle legs fail closed.
    pub fn close(&mut self) {
        self.provider.close();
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
}
