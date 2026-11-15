// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod callback contracts.
//! Port of `src/contracts/native-mod-callbacks.ts`,
//! `src/contracts/native-mod-region.ts`, and
//! `src/contracts/native-mod-items.ts` (declaration shapes;
//! engine wiring stays host-bound).

use crate::execution::{NativeAbiKind, Q2GameApiIdentity};
use crate::gameplay::ItemId;
use crate::identity::ProviderId;
use crate::mod_callbacks::{
    ModCallbackBinding, ModCallbackValue, ModClientInputBinding, ModClientScalarInput,
};
use crate::mod_callbacks::ModCvar;
use crate::mod_client_outputs::ModClientOutputDeclaration;
use crate::mod_client_presentation::NativeModClientPresentation;
use crate::original_pickups::ModPickupRule;
use crate::source_items::{SourceItemActionCalls, SourceItemIconDeclaration, SourceWeaponItem};
use crate::source_match::{SourceMatchField, SourceObjectiveDeclaration};

/// `NativeModScalar` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModScalar {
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

impl NativeModScalar {
    pub fn name(self) -> &'static str {
        match self {
            NativeModScalar::Int8 => "int8",
            NativeModScalar::Uint8 => "uint8",
            NativeModScalar::Int16 => "int16",
            NativeModScalar::Uint16 => "uint16",
            NativeModScalar::Int32 => "int32",
            NativeModScalar::Uint32 => "uint32",
            NativeModScalar::Int64 => "int64",
            NativeModScalar::Uint64 => "uint64",
            NativeModScalar::Float32 => "float32",
            NativeModScalar::Float64 => "float64",
        }
    }
}

/// `NativeModAddress` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModAddress {
    pub rva: u64,
    pub indirections: Vec<u64>,
}

/// `NativeModEntry` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModEntry {
    Export { name: String },
    Rva { rva: u64 },
}

/// `NativeModValue` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModValue {
    Scalar {
        kind: NativeModScalar,
        value: ModCallbackValue,
    },
    Vector { value: ModCallbackValue },
    String { value: ModCallbackValue },
    Actor { record: String, input: String },
    Client { input: String },
    Userinfo { input: String },
    UserCommand,
    Time {
        input: String,
        units: String,
        encoding: NativeModScalar,
    },
    Address { value: Option<NativeModAddress> },
}

/// `NativeModSourceCall` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModSourceCall {
    pub entry: NativeModEntryKind,
    pub arguments: Vec<NativeModValue>,
    pub globals: Vec<NativeModGlobal>,
    pub returns: NativeModReturns,
    pub skips: Vec<NativeModSkip>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModEntryKind {
    Entry(NativeModEntry),
    GameExport { name: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModGlobal {
    pub address: NativeModAddress,
    pub value: NativeModValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModReturns {
    Scalar(NativeModScalar),
    Void,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeModSkip {
    pub entry: u64,
    pub join: u64,
}

/// `NativeModCallback` (binding + source call).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCallback {
    pub call: NativeModSourceCall,
    pub binding: ModCallbackBinding,
}

/// `NativeModPickup` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPickup {
    pub rule: ModPickupRule<NativeModSourceCall>,
    pub context: Vec<NativeModPickupContext>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPickupContext {
    pub record: String,
    pub offset: usize,
    pub value: NativeModPickupValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModPickupValue {
    Scalar {
        kind: NativeModScalar,
        value: ModCallbackValue,
    },
    Vector { value: ModCallbackValue },
    Time(NativeModValue),
    Address(Option<NativeModAddress>),
}

/// `NativeModAdmissionCall` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModAdmissionCall {
    pub call: NativeModSourceCall,
    pub accepts: String,
}

/// `NativeModClientInputField` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModClientInputField {
    pub record: String,
    pub offset: usize,
    pub value: NativeModPickupValue,
}

/// `NativeModInputOutput` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModInputOutput {
    Field { record: String, offset: usize },
    Handler {
        entry: NativeModEntry,
        arguments: Vec<NativeModValue>,
        inputs: Vec<ModClientScalarInput>,
    },
}

/// `NativeModArmorField` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModArmorField {
    pub record: String,
    pub offset: usize,
    pub encoding: NativeModScalar,
}

/// `NativeModClients` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModClients {
    pub outputs: Vec<NativeModOutputDeclaration>,
    pub maximum: usize,
    pub records: Vec<String>,
    pub admit: Vec<NativeModAdmissionCall>,
    pub userinfo: Vec<NativeModSourceCall>,
    pub disconnect: Vec<NativeModSourceCall>,
    pub command: Vec<NativeModSourceCall>,
    pub input: Vec<ModClientInputBinding<NativeModSourceCall, NativeModInputOutput>>,
    pub frame: Vec<NativeModSourceCall>,
    pub end_frame: Vec<NativeModSourceCall>,
    pub input_fields: Vec<NativeModClientInputField>,
    pub pose: Option<NativeModPose>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModOutputDeclaration {
    pub declaration: ModClientOutputDeclaration<NativeModArmorField, NativeModAddress>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPose {
    pub view_height: NativeModArmorField,
    pub crouched: NativeModArmorField,
    pub mask: f64,
}

/// `NativeModActorField` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModActorField {
    Address {
        offset: usize,
        value: Option<NativeModAddress>,
    },
    Match {
        offset: usize,
        encoding: NativeModScalar,
        field: SourceMatchField,
    },
    Health {
        offset: usize,
        encoding: NativeModScalar,
    },
    Inventory {
        offset: usize,
        encoding: NativeModScalar,
        item: ItemId,
    },
    InventoryCapacity {
        offset: usize,
        encoding: NativeModScalar,
        item: ItemId,
    },
    Constant {
        offset: usize,
        encoding: NativeModScalar,
        value: f64,
    },
}

/// `NativeModActorRecord` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModActorRecord {
    pub id: String,
    pub base: NativeModActorBase,
    pub stride: usize,
    pub first_slot: usize,
    pub capacity: usize,
    pub fields: Vec<NativeModActorField>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModActorBase {
    Entities,
    Clients,
    Address(NativeModAddress),
}

/// `NativeModSourceActors` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModSourceActors {
    pub allocate: NativeModEntry,
    pub release: NativeModEntry,
    pub update_entry: NativeModEntry,
    pub update_returns: NativeModReturns,
    pub frame_seconds: f64,
    pub clock: Vec<NativeModClockField>,
    pub velocity: usize,
    pub ground: usize,
    pub use_: Option<usize>,
    pub think: usize,
    pub nextthink: NativeModNextthink,
    pub callbacks: Option<NativeModActorCallbacks>,
    pub combat: Option<NativeModCombat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModClockField {
    pub address: NativeModAddress,
    pub input: String,
    pub encoding: NativeModScalar,
    pub units: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeModNextthink {
    pub offset: usize,
    pub encoding: NativeModScalar,
    pub units: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModActorCallbacks {
    pub abi: String,
    pub touch: Option<u64>,
    pub pain: Option<u64>,
    pub die: Option<u64>,
}

/// `NativeModCombat` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCombat {
    pub damage_entry: NativeModEntry,
    pub damage_abi: String,
    pub causes: NativeModCauses,
    pub health: NativeModScalarField,
    pub mass: NativeModScalarField,
    pub takedamage: NativeModScalarField,
    pub flags: NativeModFlagsField,
    pub armor: NativeModArmor,
    pub deferred: Option<NativeModDeferredDamage>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModScalarField {
    pub offset: usize,
    pub encoding: NativeModScalar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModFlagsField {
    pub offset: usize,
    pub encoding: NativeModScalar,
    pub invulnerable: f64,
    pub no_knockback: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModCauses {
    Classic { game: String },
    Rerelease,
}

/// `NativeModArmor` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModArmor {
    None,
    Q2 {
        regular: Vec<NativeModQ2Armor>,
        power: Vec<NativeModPowerArmorItem>,
    },
    Source {
        regular: Vec<NativeModRegularArmorItem>,
        power: Vec<NativeModPowerArmorItem>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModQ2Armor {
    pub item: ItemId,
    pub selection: NativeModArmorSelection,
    pub points: NativeModArmorField,
    pub normal_protection: f64,
    pub energy_protection: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModArmorSelection {
    Positive { field: NativeModArmorField },
    Enum {
        field: NativeModArmorField,
        value: f64,
        none: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPowerArmorItem {
    pub item: ItemId,
    pub kind: String,
    pub selection: NativeModArmorSelection,
    pub cells: NativeModArmorField,
    pub enabled: Option<NativeModEnabledField>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModEnabledField {
    pub field: NativeModArmorField,
    pub mask: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModRegularArmorItem {
    pub item: Option<ItemId>,
    pub selection: NativeModArmorSelection,
    pub points: NativeModArmorField,
}

/// `NativeModProtectionDefinition` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModProtectionDefinition {
    pub id: String,
    pub admission: Option<ModQcAdmissionKind>,
    pub channel: String,
    pub storage: Vec<NativeModArmorItemStorage>,
    pub absorb: NativeModAbsorb,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcAdmissionKind {
    Claim,
    ReplaceCurrentPrimary,
    ReplacePrimary { owner: ProviderId },
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModArmorItemStorage {
    Power(NativeModPowerArmorItem),
    Regular(NativeModRegularArmorItem),
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeModAbsorb {
    SourceCall(NativeModSourceCall),
    Region(NativeModProtectionRegion),
    Q2CheckPowerArmor {
        entry: NativeModEntry,
        flags: String,
    },
    Q2CheckArmor {
        entry: NativeModEntry,
        flags: String,
        sparks: f64,
    },
}

/// `NativeModDeferredDamage` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModDeferredDamage {
    pub process: NativeModEntry,
    pub attacker: usize,
    pub inflictor: usize,
    pub blood: NativeModScalarField,
    pub knockback: NativeModScalarField,
    pub point: usize,
    pub mod_: usize,
    pub receipt: usize,
}

/// `NativeModDeclaration` in `src/contracts/native-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModDeclaration {
    pub version: u32,
    pub runtime: String,
    pub program_path: String,
    pub program_digest: String,
    pub target_api: Q2GameApiIdentity,
    pub target_abi: NativeAbiKind,
    pub source_actors: Option<NativeModSourceActors>,
    pub protection: Vec<NativeModProtectionDefinition>,
    pub pickups: Vec<NativeModPickup>,
    pub items: Option<NativeModItems>,
    pub clients: Option<NativeModClients>,
    pub cvars: Vec<ModCvar>,
    pub spawn_entities: Option<String>,
    pub actor_records: Vec<NativeModActorRecord>,
    pub entity_record: Option<String>,
    pub initialize: Vec<NativeModSourceCall>,
    pub project: Vec<NativeModSourceCall>,
    pub release: Vec<NativeModSourceCall>,
    pub callbacks: Vec<NativeModCallback>,
    pub client_presentation: Option<NativeModClientPresentation>,
    pub objectives: Vec<NativeModObjective>,
}

pub type NativeModObjective = SourceObjectiveDeclaration<NativeModScalarAddress, NativeModAddress, NativeModSourceCall>;

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModScalarAddress {
    pub address: NativeModAddress,
    pub encoding: NativeModScalar,
}

/// `NativeModProtectionRegion` in `src/contracts/native-mod-region.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModProtectionRegion {
    pub call: NativeModSourceCall,
    pub entry: u64,
    pub exit: u64,
    pub stack_bytes: usize,
    pub argument_bytes: usize,
    pub join: u64,
    pub inputs: Vec<NativeModRegionInput>,
    pub result: NativeModRegionLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModRegionInput {
    pub target: NativeModRegionLocation,
    pub value: NativeModValue,
}

/// `NativeModRegionLocation` in `src/contracts/native-mod-region.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModRegionLocation {
    Register {
        register: NativeModRegionRegister,
        storage: NativeModRegionStorage,
    },
    Simd {
        index: usize,
        offset: usize,
        storage: NativeModScalar,
    },
    Stack {
        offset: usize,
        storage: NativeModRegionStorage,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModRegionRegister {
    Rax,
    Rcx,
    Rdx,
    Rbx,
    Rbp,
    Rsi,
    Rdi,
    R8,
    R9,
    R10,
    R11,
    R12,
    R13,
    R14,
    R15,
}

impl NativeModRegionRegister {
    pub fn name(self) -> &'static str {
        match self {
            NativeModRegionRegister::Rax => "rax",
            NativeModRegionRegister::Rcx => "rcx",
            NativeModRegionRegister::Rdx => "rdx",
            NativeModRegionRegister::Rbx => "rbx",
            NativeModRegionRegister::Rbp => "rbp",
            NativeModRegionRegister::Rsi => "rsi",
            NativeModRegionRegister::Rdi => "rdi",
            NativeModRegionRegister::R8 => "r8",
            NativeModRegionRegister::R9 => "r9",
            NativeModRegionRegister::R10 => "r10",
            NativeModRegionRegister::R11 => "r11",
            NativeModRegionRegister::R12 => "r12",
            NativeModRegionRegister::R13 => "r13",
            NativeModRegionRegister::R14 => "r14",
            NativeModRegionRegister::R15 => "r15",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModRegionStorage {
    Scalar(NativeModScalar),
    Pointer,
}

/// `NativeModItems` in `src/contracts/native-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModItems {
    pub definitions: Vec<NativeModItemDefinition>,
    pub storage: Vec<NativeItemStorage>,
    pub weapons: Option<NativeWeaponStage>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeModItemDefinition {
    pub item: ItemId,
    pub label: String,
    pub icon: Option<SourceItemIconDeclaration>,
    pub admission: String,
    pub actions: Option<SourceItemActionCalls<NativeModSourceCall>>,
    pub counter: bool,
    pub weapon: Option<SourceWeaponItem>,
}

/// `NativeItemStorage` in `src/contracts/native-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemStorage {
    Counter {
        field: NativeModArmorField,
        item: ItemId,
        capacity: NativeItemCapacity,
    },
    Bits {
        field: NativeModArmorField,
        private_mask: f64,
        items: Vec<NativeItemBit>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeItemBit {
    pub item: ItemId,
    pub mask: f64,
}

/// `NativeItemCapacity` in `src/contracts/native-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemCapacity {
    Constant { value: f64 },
    Field(NativeModArmorField),
    Source {
        address: NativeModAddress,
        encoding: NativeModScalar,
    },
}

/// `NativeWeaponStage` in `src/contracts/native-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponStage {
    pub dispatcher_entry: NativeModEntry,
    pub dispatcher_record: String,
    pub dispatcher_argument: usize,
    pub dispatcher_arguments: usize,
    pub decisions: Vec<NativeWeaponDecision>,
    pub committed_input: Vec<Vec<NativeItemTest>>,
    pub continuations: Vec<Vec<NativeItemTest>>,
    pub settled: Vec<Vec<NativeItemTest>>,
    pub selection: NativeWeaponSelection,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponDecision {
    pub entry: u64,
    pub join: u64,
    pub fields: Vec<NativeWeaponFieldClear>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponFieldClear {
    pub field: NativeModArmorField,
    pub clear_mask: f64,
}

/// `NativeItemTest` in `src/contracts/native-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemTest {
    Scalar {
        field: NativeModArmorField,
        mask: Option<f64>,
        at_most: bool,
        value: f64,
    },
    Pointer {
        record: String,
        offset: usize,
        value: Option<NativeModAddress>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponSelection {
    pub active: NativeItemPointer,
    pub pending: Option<NativeItemPointer>,
    pub values: Vec<NativeWeaponValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeItemPointer {
    pub record: String,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponValue {
    pub item: ItemId,
    pub address: NativeModAddress,
    pub request: NativeModSourceCall,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_declaration_shapes() {
        assert_eq!(NativeModScalar::Int32.name(), "int32");
        assert_eq!(NativeModScalar::Float64.name(), "float64");
        assert_eq!(NativeModRegionRegister::R15.name(), "r15");
        let declaration = NativeModDeclaration {
            version: 1,
            runtime: "native".to_string(),
            program_path: "game.dll".to_string(),
            program_digest: "sha256:".to_string() + &"b".repeat(64),
            target_api: Q2GameApiIdentity::Q2ClassicGame { version: 3 },
            target_abi: NativeAbiKind::WindowsI386,
            source_actors: None,
            protection: vec![],
            pickups: vec![],
            items: None,
            clients: None,
            cvars: vec![],
            spawn_entities: None,
            actor_records: vec![],
            entity_record: None,
            initialize: vec![],
            project: vec![],
            release: vec![],
            callbacks: vec![],
            client_presentation: None,
            objectives: vec![],
        };
        assert_eq!(declaration.version, 1);
        let region = NativeModProtectionRegion {
            call: NativeModSourceCall {
                entry: NativeModEntryKind::Entry(NativeModEntry::Export {
                    name: "x".to_string(),
                }),
                arguments: vec![],
                globals: vec![],
                returns: NativeModReturns::Void,
                skips: vec![],
            },
            entry: 0,
            exit: 1,
            stack_bytes: 16,
            argument_bytes: 8,
            join: 2,
            inputs: vec![],
            result: NativeModRegionLocation::Register {
                register: NativeModRegionRegister::Rax,
                storage: NativeModRegionStorage::Scalar(NativeModScalar::Int32),
            },
        };
        assert_eq!(region.join, 2);
    }
}
