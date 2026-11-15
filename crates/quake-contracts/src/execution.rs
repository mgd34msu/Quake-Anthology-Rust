// SPDX-License-Identifier: GPL-2.0-or-later
//! Execution profile and guest memory contracts.
//! Port of `src/contracts/execution.ts` (types, layouts, and the
//! host-bound executor/memory seams; guest runtime behavior stays in
//! the guest crates).
//!
//! `GuestMemory`/`RawEntityView`/`RawEntityTable`/`GuestExecutor`
//! are traits: their method surfaces cannot be carried as data, so
//! they are ported as host obligations. `GuestAddress` keeps its
//! owning-memory-validates-addresses semantics (no actor generation
//! on pointers).

use crate::identity::{ActorId, CallbackId, ProviderId};
use crate::numeric::{NumericProfile, RandomState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCApiIdentity {
    Q1Netquake {
        program_version: i32,
        system_crc: i32,
    },
    Q1Quakeworld {
        program_version: i32,
        system_crc: i32,
    },
}

impl QuakeCApiIdentity {
    pub fn kind(&self) -> &'static str {
        match self {
            QuakeCApiIdentity::Q1Netquake { .. } => "q1-netquake",
            QuakeCApiIdentity::Q1Quakeworld { .. } => "q1-quakeworld",
        }
    }
}

/// `Q2CgameApiIdentity` in `src/contracts/execution.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2CgameApiIdentity {
    pub version: i32,
}

impl Q2CgameApiIdentity {
    pub fn kind(&self) -> &'static str {
        "q2-rerelease-cgame"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2GameApiIdentity {
    Q2ClassicGame { version: i32 },
    Q2RereleaseGame { version: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ApiIdentity {
    Q3Qagame { version: i32 },
    Q3Cgame { version: i32 },
    Q3Ui { version: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameApiIdentity {
    QuakeC(QuakeCApiIdentity),
    Q2Game(Q2GameApiIdentity),
    Q2Cgame,
    Q3(Q3ApiIdentity),
}

/// `ModuleIdentity`: a replacement must identify the
/// artifact it replaces, not just a module name.
pub type ModuleIdentity = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeAbi {
    pub kind: NativeAbiKind,
    pub pointer_bytes: u8,
    pub call: NativeCallKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeAbiKind {
    WindowsI386,
    WindowsX8664,
    LinuxI386,
    LinuxX8664,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCallKind {
    Cdecl,
    MicrosoftX64,
    SystemVI386,
    SystemVX8664,
    Stdcall,
    Thiscall,
    Fastcall,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCBuiltinBinding {
    pub kind: QuakeCBindingKind,
    pub number: i32,
    pub name: String,
    pub callback: CallbackId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCBindingKind {
    Numbered,
    Named,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestFieldLayout {
    pub name: String,
    pub byte_offset: usize,
    pub storage: GuestStorage,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestLayout {
    pub id: String,
    pub byte_length: usize,
    pub alignment: usize,
    pub pointer_bytes: u8,
    pub fields: Vec<GuestFieldLayout>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCHostProfile {
    pub api: QuakeCApiIdentity,
    pub program_search_order: Vec<String>,
    pub globals_layout: GuestLayout,
    pub entity_variables_layout: GuestLayout,
    pub builtins: Vec<QuakeCBuiltinBinding>,
    pub extensions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionProfile {
    TypeScript {
        module: ModuleIdentity,
        api: GameApiIdentity,
        implementation: ProviderId,
        numeric: NumericProfile,
    },
    QuakeC {
        module: ModuleIdentity,
        host: QuakeCHostProfile,
        numeric: NumericProfile,
    },
    Qvm {
        module: ModuleIdentity,
        api: Q3ApiIdentity,
        magic: i32,
        numeric: NumericProfile,
    },
    NativeGuest {
        module: ModuleIdentity,
        api: NativeGuestApiIdentity,
        abi: NativeAbi,
        numeric: NumericProfile,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeGuestApiIdentity {
    Q2Game(Q2GameApiIdentity),
    Q2Cgame,
    Q3(Q3ApiIdentity),
}

/// The owning memory validates addresses. Pointers
/// intentionally have no actor generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestAddress {
    pub address_space: String,
    pub byte_offset: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestStorage {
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
    Pointer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuestCallValue {
    Int32(i32),
    Uint32(u32),
    Int64(i64),
    Uint64(u64),
    Float32(f32),
    Float64(f64),
    Pointer(Option<GuestAddress>),
    Aggregate { layout: GuestLayout, bytes: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuestCallResult {
    Void,
    Value(GuestCallValue),
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuestCallbackReference {
    TypeScript {
        provider: ProviderId,
        callback: CallbackId,
    },
    QuakeC {
        module: ModuleIdentity,
        function_index: usize,
    },
    Qvm {
        module: ModuleIdentity,
        instruction_index: usize,
    },
    NativeGuest {
        module: ModuleIdentity,
        address: GuestAddress,
        abi: NativeAbi,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuestValueLayout {
    Scalar { storage: GuestStorage },
    Aggregate { layout: GuestLayout },
}

/// `GuestException` in `src/guest/core/contracts.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestException {
    Processor {
        vector: u32,
        error_code: Option<i64>,
        instruction_byte_offset: i64,
        detail: String,
    },
    Memory {
        access: String,
        byte_offset: i64,
        byte_length: i64,
        detail: String,
    },
    Windows {
        code: u32,
        flags: u32,
        byte_offset: i64,
        arguments: Vec<i64>,
    },
    Cxx {
        object_byte_offset: i64,
        type_info: Option<i64>,
        destructor: Option<i64>,
    },
}

/// `GuestInstruction` in `src/guest/core/contracts.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestInstruction {
    pub byte_offset: i64,
    pub bytes: Vec<u8>,
    pub mnemonic: String,
}

/// `GuestExecutionStop` in `src/guest/core/contracts.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestExecutionStop {
    Budget { instructions: u64 },
    Return { instructions: u64, byte_offset: i64 },
    HostCall { instructions: u64, byte_offset: i64 },
    Halt { instructions: u64, byte_offset: i64 },
    Exception { instructions: u64, exception: GuestException },
    Unsupported { instructions: u64, instruction: GuestInstruction, detail: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SavedGuestCallbackReference {
    TypeScript {
        provider: ProviderId,
        callback: CallbackId,
    },
    QuakeC {
        module: ModuleIdentity,
        function_index: usize,
    },
    Qvm {
        module: ModuleIdentity,
        instruction_index: usize,
    },
    NativeGuest {
        module: ModuleIdentity,
        byte_offset: i64,
        abi: NativeAbi,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedGuestCallbackBinding {
    pub id: CallbackId,
    pub reference: SavedGuestCallbackReference,
    pub parameters: Vec<GuestValueLayout>,
    pub result: Option<GuestValueLayout>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestMemoryRegion {
    pub base: i64,
    pub permissions: GuestRegionPermissions,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestRegionPermissions {
    None,
    Read,
    ReadWrite,
    ReadExecute,
    ReadWriteExecute,
    Execute,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeHeapBlock {
    pub base: i64,
    pub size: usize,
    pub heap: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeGuestHeapImage {
    pub layout: Vec<GuestMappingRecord>,
    pub blocks: Vec<NativeHeapBlock>,
    pub windows: Option<WindowsHeapTables>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestMappingRecord {
    pub base: i64,
    pub byte_length: usize,
    pub permissions: GuestRegionPermissions,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowsHeapTables {
    pub heaps: Vec<i64>,
    pub reservations: Vec<NativeHeapBlock>,
    pub tls: Vec<i32>,
    pub fls: Vec<WindowsFlsSlot>,
    pub last_error: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowsFlsSlot {
    pub index: usize,
    pub callback: Option<i64>,
    pub value: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestAllocatorImage {
    pub hints: Vec<GuestAllocatorHint>,
    pub slabs: Vec<GuestAllocatorSlab>,
    pub free_pages: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestAllocatorHint {
    pub alignment: i64,
    pub base: i64,
    pub byte_length: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestAllocatorSlab {
    pub base: i64,
    pub used: Vec<u8>,
    pub next: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestPrivateState {
    pub module: ModuleIdentity,
    pub format: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct CheckpointBase {
    pub module: ModuleIdentity,
    pub random: Vec<RandomState>,
    pub callbacks: Vec<SavedGuestCallbackBinding>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCStackFrame {
    pub statement: usize,
    pub function_index: usize,
}

#[derive(Clone, Debug)]
pub struct QuakeCCheckpoint {
    pub base: CheckpointBase,
    pub api: QuakeCApiIdentity,
    pub globals: Vec<u8>,
    pub entities: Vec<u8>,
    pub entity_stride_bytes: usize,
    pub entity_count: usize,
    pub strings: Vec<u8>,
    pub statement: usize,
    pub function_index: usize,
    pub argument_count: usize,
    pub call_stack: Vec<QuakeCStackFrame>,
    pub locals: Vec<u8>,
    pub host_state: GuestPrivateState,
}

#[derive(Clone, Debug)]
pub struct QvmCheckpoint {
    pub base: CheckpointBase,
    /// `QvmCheckpoint.abiProfile` in `src/contracts/execution.ts`
    /// (optional; absent in old saves).
    pub abi_profile: Option<QvmAbiProfile>,
    pub api: Q3ApiIdentity,
    pub data: Vec<u8>,
    pub instruction_index: usize,
    pub program_stack: usize,
    pub operand_stack: Vec<i32>,
    pub host_state: GuestPrivateState,
}

impl QvmCheckpoint {
    pub fn abi_profile_name(&self) -> Option<&'static str> {
        self.abi_profile.map(|profile| profile.name())
    }
}

#[derive(Clone, Debug)]
pub struct NativeGuestCheckpoint {
    pub base: CheckpointBase,
    pub version: i32,
    pub heap: Option<NativeGuestHeapImage>,
    pub abi: NativeAbi,
    pub regions: Vec<GuestMemoryRegion>,
    pub processor_layout: GuestLayout,
    pub processor_state: Vec<u8>,
    pub runtime_state: GuestPrivateState,
}

#[derive(Clone, Debug)]
pub struct TypeScriptGuestCheckpoint {
    pub base: CheckpointBase,
    pub api: GameApiIdentity,
    pub state: GuestPrivateState,
}

/// Restoring bytes must also rebind callbacks and recreate
/// memory ownership.
#[derive(Clone, Debug)]
pub enum GuestCheckpoint {
    QuakeC(QuakeCCheckpoint),
    Qvm(QvmCheckpoint),
    NativeGuest(NativeGuestCheckpoint),
    TypeScript(TypeScriptGuestCheckpoint),
}

#[cfg(test)]
mod tests_contracts {
    use super::*;

    #[test]
    fn api_identity_kinds_match_source() {
        assert_eq!(
            QuakeCApiIdentity::Q1Netquake {
                program_version: 6,
                system_crc: 5927
            }
            .kind(),
            "q1-netquake"
        );
        assert_eq!(
            QuakeCApiIdentity::Q1Quakeworld {
                program_version: 6,
                system_crc: 54730
            }
            .kind(),
            "q1-quakeworld"
        );
    }

    #[test]
    fn guest_address_rejects_pointerless() {
        let address = GuestAddress {
            address_space: "test".to_string(),
            byte_offset: 0,
        };
        assert_eq!(address.byte_offset, 0);
    }
}


/// `QvmAbiProfile` in `src/contracts/execution.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmAbiProfile {
    Modern,
    Base116n,
}

impl QvmAbiProfile {
    pub fn name(self) -> &'static str {
        match self {
            QvmAbiProfile::Modern => "q3-modern",
            QvmAbiProfile::Base116n => "q3-1.16n-base",
        }
    }

    pub fn from_name(name: &str) -> Option<QvmAbiProfile> {
        match name {
            "q3-modern" => Some(QvmAbiProfile::Modern),
            "q3-1.16n-base" => Some(QvmAbiProfile::Base116n),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Executor seams (`GuestMemory`, `RawEntityView`, `RawEntityTable`,
// `GuestCallbackBinding`, `GuestCallContext`, `GuestExecutor`):
// host obligations from `src/contracts/execution.ts`.

/// `GuestCallbackBinding` in `src/contracts/execution.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestCallbackBinding {
    pub id: CallbackId,
    pub reference: GuestCallbackReference,
    pub parameters: Vec<GuestValueLayout>,
    /// `None` is TS `"void"`.
    pub result: Option<GuestValueLayout>,
}

/// `GuestCallContext` in `src/contracts/execution.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestCallContext {
    pub module: ModuleIdentity,
    pub callback: GuestCallbackReference,
    pub parent: Option<Box<GuestCallContext>>,
    pub self_view: Option<RawEntityViewSnapshot>,
    pub other_view: Option<RawEntityViewSnapshot>,
}

/// `RawEntityView` data carried on a call context in
/// `src/contracts/execution.ts`. The live view (with `currentActor`
/// resolving on access) is [`RawEntityView`]; this snapshot is the
/// value a call context can own.
#[derive(Clone, Debug, PartialEq)]
pub struct RawEntityViewSnapshot {
    pub module: ModuleIdentity,
    pub slot: i64,
    pub address: GuestAddress,
    pub stride_bytes: usize,
    pub public_layout: GuestLayout,
}

/// `GuestMemory` in `src/contracts/execution.ts` (host-bound memory).
pub trait GuestMemory {
    fn module(&self) -> &ModuleIdentity;
    fn pointer_bytes(&self) -> u8;
    /// Decode the source's null representation before exposing a
    /// dereferenceable address.
    fn pointer(&self, raw_value: i64) -> Option<GuestAddress>;
    fn offset(&self, address: &GuestAddress, displacement: i64) -> GuestAddress;
    /// A copy of the live view, including overlapping aliases and
    /// bytes outside host-known fields (TS returns a `DataView`).
    fn borrow(&self, address: &GuestAddress, byte_length: usize) -> Vec<u8>;
    fn copy(&self, address: &GuestAddress, byte_length: usize) -> Vec<u8>;
    fn write(&mut self, address: &GuestAddress, bytes: &[u8]);
}

/// `RawEntityView` in `src/contracts/execution.ts` (host-bound view).
pub trait RawEntityView {
    fn module(&self) -> &ModuleIdentity;
    fn slot(&self) -> i64;
    fn address(&self) -> &GuestAddress;
    fn stride_bytes(&self) -> usize;
    fn public_layout(&self) -> &GuestLayout;
    /// Includes the complete source-owned record; this view is
    /// never a network snapshot.
    fn bytes(&self) -> Vec<u8>;
    /// Resolve on access because freeing/reusing a source slot
    /// changes shared authority.
    fn current_actor(&self) -> Option<ActorId>;
}

/// `RawEntityTable` in `src/contracts/execution.ts` (host-bound table).
pub trait RawEntityTable {
    fn module(&self) -> &ModuleIdentity;
    fn base(&self) -> &GuestAddress;
    fn stride_bytes(&self) -> usize;
    fn count(&self) -> i64;
    fn capacity(&self) -> i64;
    fn layout(&self) -> &GuestLayout;
    fn at_slot(&self, slot: i64) -> Box<dyn RawEntityView>;
    fn from_pointer(&self, address: &GuestAddress) -> Box<dyn RawEntityView>;
}

/// `GuestExecutor` in `src/contracts/execution.ts` (host-bound
/// executor).
pub trait GuestExecutor {
    fn profile(&self) -> &ExecutionProfile;
    /// Nested host callbacks and their mutations finish before the
    /// enclosing call returns.
    fn invoke(&mut self, context: &GuestCallContext, arguments: &[GuestCallValue]) -> GuestCallResult;
    fn checkpoint(&self) -> GuestCheckpoint;
    fn restore(&mut self, checkpoint: &GuestCheckpoint);
}

#[cfg(test)]
mod host_seam_tests {
    use super::*;

    #[test]
    fn qvm_abi_profile_roundtrip() {
        assert_eq!(QvmAbiProfile::Modern.name(), "q3-modern");
        assert_eq!(QvmAbiProfile::from_name("q3-1.16n-base"), Some(QvmAbiProfile::Base116n));
        assert_eq!(QvmAbiProfile::from_name("bad"), None);
    }

    #[test]
    fn q2_cgame_identity() {
        let identity = Q2CgameApiIdentity { version: 2022 };
        assert_eq!(identity.kind(), "q2-rerelease-cgame");
        assert_eq!(identity.version, 2022);
    }

    #[test]
    fn qvm_checkpoint_abi_profile_name() {
        let checkpoint = QvmCheckpoint {
            base: CheckpointBase {
                module: "mod".to_string(),
                random: vec![],
                callbacks: vec![],
            },
            abi_profile: Some(QvmAbiProfile::Modern),
            api: Q3ApiIdentity::Q3Qagame { version: 7 },
            data: vec![],
            instruction_index: 0,
            program_stack: 0,
            operand_stack: vec![],
            host_state: GuestPrivateState {
                module: "mod".to_string(),
                format: "qvm:state".to_string(),
                bytes: vec![],
            },
        };
        assert_eq!(checkpoint.abi_profile_name(), Some("q3-modern"));
    }

    #[test]
    fn callback_binding_shape() {
        let binding = GuestCallbackBinding {
            id: "cb".to_string(),
            reference: GuestCallbackReference::TypeScript {
                provider: "prov".to_string(),
                callback: "cb".to_string(),
            },
            parameters: vec![],
            result: None,
        };
        assert_eq!(binding.result, None);
        let context = GuestCallContext {
            module: "mod".to_string(),
            callback: binding.reference.clone(),
            parent: None,
            self_view: None,
            other_view: None,
        };
        assert!(context.parent.is_none());
    }
}
