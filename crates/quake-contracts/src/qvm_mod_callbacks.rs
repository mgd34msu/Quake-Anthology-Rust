// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod contracts.
//! Port of `src/contracts/qvm-combat.ts`,
//! `src/contracts/qvm-mod-callbacks.ts`,
//! `src/contracts/qvm-mod-items.ts`,
//! `src/contracts/qvm-mod-presentation.ts`, and
//! `src/contracts/qvm-mod-actor-frame.ts`.

use crate::execution::QvmAbiProfile;
use crate::gameplay::ItemId;
use crate::identity::ProviderId;
use crate::mod_callbacks::{
    ModCallbackBinding, ModCallbackValue, ModClientInput, ModClientInputBinding, ModClientScalarInput,
};
use crate::mod_client_outputs::ModClientOutputDeclaration;
use crate::original_pickups::ModPickupRule;
use crate::source_items::{SourceItemActionCalls, SourceItemIconDeclaration, SourceWeaponItem};
use crate::source_match::{SourceMatchField, SourceObjectiveDeclaration};

/// `QvmDamageRole` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmDamageRole {
    Target,
    Inflictor,
    Attacker,
    Direction,
    Point,
    Amount,
    Flags,
    Method,
}

pub fn qvm_damage_role_name(role: QvmDamageRole) -> &'static str {
    match role {
        QvmDamageRole::Target => "target",
        QvmDamageRole::Inflictor => "inflictor",
        QvmDamageRole::Attacker => "attacker",
        QvmDamageRole::Direction => "direction",
        QvmDamageRole::Point => "point",
        QvmDamageRole::Amount => "amount",
        QvmDamageRole::Flags => "flags",
        QvmDamageRole::Method => "method",
    }
}

/// Parses a `QvmDamageRole` name (`src/contracts/qvm-combat.ts`).
pub fn qvm_damage_role(role: &str) -> Option<QvmDamageRole> {
    match role {
        "target" => Some(QvmDamageRole::Target),
        "inflictor" => Some(QvmDamageRole::Inflictor),
        "attacker" => Some(QvmDamageRole::Attacker),
        "direction" => Some(QvmDamageRole::Direction),
        "point" => Some(QvmDamageRole::Point),
        "amount" => Some(QvmDamageRole::Amount),
        "flags" => Some(QvmDamageRole::Flags),
        "method" => Some(QvmDamageRole::Method),
        _ => None,
    }
}

/// Whether a damage role is also an armor role (`QvmArmorRole` subset).
pub fn is_qvm_armor_role(role: QvmDamageRole) -> bool {
    matches!(
        role,
        QvmDamageRole::Target | QvmDamageRole::Amount | QvmDamageRole::Flags
    )
}

/// Converts a damage role to an armor role when in the subset.
pub fn qvm_damage_role_to_armor(role: QvmDamageRole) -> Option<QvmArmorRole> {
    match role {
        QvmDamageRole::Target => Some(QvmArmorRole::Target),
        QvmDamageRole::Amount => Some(QvmArmorRole::Amount),
        QvmDamageRole::Flags => Some(QvmArmorRole::Flags),
        _ => None,
    }
}

/// `QvmArmorRole` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmArmorRole {
    Target,
    Amount,
    Flags,
}

pub fn qvm_armor_role_name(role: QvmArmorRole) -> &'static str {
    match role {
        QvmArmorRole::Target => "target",
        QvmArmorRole::Amount => "amount",
        QvmArmorRole::Flags => "flags",
    }
}

pub fn qvm_armor_role(role: &str) -> Option<QvmArmorRole> {
    match role {
        "target" => Some(QvmArmorRole::Target),
        "amount" => Some(QvmArmorRole::Amount),
        "flags" => Some(QvmArmorRole::Flags),
        _ => None,
    }
}

/// Validates an armor-call role assignment (`QvmArmorCall` roles).
pub fn validate_qvm_armor_call(call: &QvmArmorCall) -> Result<(), String> {
    for (role, _value) in &call.roles {
        if !matches!(
            role,
            QvmArmorRole::Target | QvmArmorRole::Amount | QvmArmorRole::Flags
        ) {
            return Err(format!("invalid armor role {:?}", role));
        }
    }
    Ok(())
}

/// `QvmCombatCall` narrowed to the armor roles in `qvm-combat.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmArmorCall {
    pub roles: Vec<(QvmArmorRole, f64)>,
    pub extras: Vec<QvmCombatExtra>,
}

/// `QvmCombatCall` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatCall {
    pub roles: Vec<(String, f64)>,
    pub extras: Vec<QvmCombatExtra>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatExtra {
    pub index: usize,
    pub kind: String,
    pub value: f64,
}

/// `QvmReactionCall` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmReactionCall {
    pub arguments: usize,
    pub target: f64,
    pub amount: f64,
}

/// `QvmDamageFlags` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmDamageFlags {
    pub radius: f64,
    pub no_armor: f64,
    pub no_knockback: f64,
    pub no_protection: f64,
    pub no_team_protection: f64,
}

/// `QvmCombatMass` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmCombatMass {
    Constant { value: f64 },
    Entity { offset: usize, storage: String },
}

/// `QvmCombatTeam` in `src/contracts/qvm-combat.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatTeam {
    pub value: f64,
    pub team: String,
}

/// `QvmModScalar` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmModScalar {
    Int32,
    Float32,
}

impl QvmModScalar {
    pub fn name(self) -> &'static str {
        match self {
            QvmModScalar::Int32 => "int32",
            QvmModScalar::Float32 => "float32",
        }
    }
}

/// `QvmModValue` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModValue {
    Scalar {
        kind: QvmModScalar,
        value: ModCallbackValue,
    },
    Vector { value: ModCallbackValue },
    String { value: ModCallbackValue },
    Actor { record: String, input: String },
    Client { input: String },
    Time {
        input: String,
        units: String,
        encoding: QvmModScalar,
    },
    Address { value: f64 },
}

/// `QvmModSourceCall` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSourceCall {
    pub entry: u64,
    pub arguments: Vec<QvmModValue>,
    pub globals: Vec<QvmModGlobal>,
    pub returns: QvmModReturns,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModGlobal {
    pub address: u64,
    pub value: QvmModValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmModReturns {
    Scalar(QvmModScalar),
    Void,
}

/// `QvmModPickup` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModPickup {
    pub rule: ModPickupRule<QvmModSourceCall>,
    pub context: Vec<QvmModPickupContext>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModPickupContext {
    pub record: String,
    pub offset: usize,
    pub value: QvmModValue,
}

/// `QvmModCallback` (binding + source call).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCallback {
    pub call: QvmModSourceCall,
    pub binding: ModCallbackBinding,
}

/// `QvmModActorField` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModActorField {
    Match {
        offset: usize,
        encoding: QvmModScalar,
        field: SourceMatchField,
        read_only: bool,
    },
    Health {
        offset: usize,
        encoding: QvmModScalar,
        read_only: bool,
    },
    Inventory {
        offset: usize,
        encoding: QvmModScalar,
        item: ItemId,
        read_only: bool,
    },
    Position {
        offset: usize,
        binding: String,
        read_only: bool,
    },
    Record {
        offset: usize,
        record: String,
        read_only: bool,
    },
    Constant {
        offset: usize,
        encoding: QvmModScalar,
        value: f64,
        read_only: bool,
    },
    ConstantVector {
        offset: usize,
        value: crate::math::Vec3,
        read_only: bool,
    },
    Private {
        offset: usize,
        byte_length: usize,
        read_only: bool,
    },
}

/// `QvmModActorRecord` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModActorRecord {
    pub id: String,
    pub address: u64,
    pub stride: usize,
    pub capacity: usize,
    pub fields: Vec<QvmModActorField>,
}

/// `QvmModSourceActors` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSourceActors {
    pub allocate: u64,
    pub release_entry: u64,
    pub release_argument: usize,
    pub inuse: u64,
    pub event_entity_type: u64,
    pub update: Option<QvmModSourceCall>,
    pub frame: Option<QvmModActorFrame>,
    pub initial_stores: Vec<u64>,
    pub callbacks: Option<QvmModActorCallbacks>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModActorCallbacks {
    pub touch: Option<u64>,
    pub use_: Option<u64>,
    pub pain: Option<u64>,
    pub die: Option<u64>,
}

/// `QvmModActorFrame` in `src/contracts/qvm-mod-actor-frame.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModActorFrame {
    pub call: QvmModSourceCall,
    pub clock_address: u64,
    pub clock_store: u64,
    pub clock_argument: usize,
    pub owned: Vec<QvmModOwnedInstruction>,
    pub end_instruction: u64,
    pub end_completed_taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmModOwnedInstruction {
    pub instruction: u64,
    pub local_instruction: u64,
}

/// `QvmModCombat` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCombat {
    pub entry: u64,
    pub health: u64,
    pub takedamage: u64,
    pub flags: u64,
    pub godmode: u64,
    pub no_knockback: u64,
    pub globals: Vec<QvmModGlobal>,
    pub client: Option<QvmModCombatClient>,
    pub abi: QvmModCombatAbi,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCombatClient {
    pub pointer: u64,
    pub record: String,
    pub health: u64,
    pub armor: u64,
    pub protection: u64,
    pub team: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QvmModCombatAbi {
    Q3GDamage,
    Declared {
        calls: QvmModCombatCalls,
        damage_flags: QvmDamageFlags,
        mass: QvmCombatMass,
        teams: Vec<QvmCombatTeam>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCombatCalls {
    pub damage: QvmCombatCall,
    pub touch: QvmCombatCall,
    pub use_: QvmCombatCall,
    pub pain: QvmCombatCall,
    pub die: QvmCombatCall,
}

/// `QvmModProtectionScalar` / `QvmModProtectionSelection`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModProtectionScalar {
    pub record: String,
    pub offset: usize,
    pub encoding: QvmModScalar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModProtectionSelection<Value> {
    pub field: QvmModProtectionScalar,
    pub mask: Option<f64>,
    pub values: Vec<(f64, Value)>,
}

/// `QvmModProtection` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModProtection {
    pub id: String,
    pub admission: ModQcAdmissionKind,
    pub absorb: QvmModSourceCall,
    pub flags: crate::mod_callbacks::ModQcProtectionFlags,
    pub channel: QvmModProtectionChannel,
}

pub use crate::native_mod_callbacks::ModQcAdmissionKind;

/// `QvmModProtection` channel leg.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModProtectionChannel {
    Regular {
        points: QvmModProtectionScalar,
        item: Option<ItemId>,
        selection: Option<QvmModProtectionSelection<Option<ItemId>>>,
    },
    Powered {
        cells: QvmModProtectionScalar,
        selection: QvmModProtectionSelection<String>,
    },
}

/// `QvmModCallbackDeclaration` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCallbackDeclaration {
    pub version: u32,
    pub runtime: String,
    pub program_path: String,
    pub program_digest: String,
    pub abi_profile: QvmAbiProfile,
    pub presentation: Option<QvmModPresentationDeclaration>,
    pub spawn_entities: Option<String>,
    pub clients: Option<QvmModClients>,
    pub actor_records: Vec<QvmModActorRecord>,
    pub entity_record: Option<String>,
    pub source_actors: Option<QvmModSourceActors>,
    pub combat: Option<QvmModCombat>,
    pub protection: Vec<QvmModProtection>,
    pub pickups: Vec<QvmModPickup>,
    pub items: Option<QvmModItems>,
    pub initialize: Vec<QvmModSourceCall>,
    pub callbacks: Vec<QvmModCallback>,
    pub objectives: Vec<QvmModObjective>,
}

pub type QvmModObjective = SourceObjectiveDeclaration<QvmModObjectiveStorage, QvmModObjectiveAddress, QvmModSourceCall>;

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModObjectiveStorage {
    pub address: QvmModObjectiveAddress,
    pub encoding: QvmModScalar,
}

/// `QvmModObjectiveAddress` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModObjectiveAddress {
    Address(u64),
    Global(QvmModInputPointer),
}

/// `QvmModClients` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModClients {
    pub outputs: Vec<ModClientOutputDeclaration<QvmModProtectionScalar, QvmModRecordOffset>>,
    pub maximum: usize,
    pub records: Vec<String>,
    pub player_state_record: String,
    pub admit: Vec<QvmModSourceCall>,
    pub userinfo: Vec<QvmModSourceCall>,
    pub disconnect: Vec<QvmModSourceCall>,
    pub frame: Vec<QvmModSourceCall>,
    pub input: Vec<ModClientInputBinding<QvmModSourceCall, QvmModInputOutput>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModRecordOffset {
    pub record: String,
    pub offset: usize,
}

/// `QvmModInputPointer` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModInputPointer {
    pub argument: Option<usize>,
    pub global_address: Option<u64>,
    pub indirections: Vec<u64>,
    pub offset: usize,
}

/// `QvmModInputOutput` in `src/contracts/qvm-mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModInputOutput {
    Field {
        record: String,
        offset: usize,
        value: QvmModInputValue,
    },
    Handler {
        entry: u64,
        record: String,
        pointer: QvmModInputPointer,
        inputs: Vec<ModClientScalarInput>,
        returns: Option<(QvmModScalar, f64)>,
    },
    Command {
        entry: u64,
        record: String,
        pointer: QvmModInputPointer,
        command: QvmModInputPointer,
        inputs: Vec<ModClientScalarInput>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum QvmModInputValue {
    ViewAngles,
    Scaled {
        input: ModClientScalarInput,
        encoding: QvmModScalar,
        scale: f64,
    },
}

/// `QvmModItems` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModItems {
    pub definitions: Vec<QvmModItemDefinition>,
    pub storage: Vec<QvmItemStorage>,
    pub weapons: Option<QvmModWeapons>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModItemDefinition {
    pub item: ItemId,
    pub label: String,
    pub icon: Option<SourceItemIconDeclaration>,
    pub admission: String,
    pub actions: Option<SourceItemActionCalls<QvmModSourceCall>>,
    pub counter: bool,
    pub weapon: Option<SourceWeaponItem>,
}

/// `QvmItemStorage` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmItemStorage {
    Counter {
        field: QvmItemField,
        item: ItemId,
        capacity: QvmItemCapacity,
    },
    Bits {
        field: QvmItemField,
        private_mask: f64,
        items: Vec<(ItemId, f64)>,
    },
}

/// `QvmItemField` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemField {
    pub record: String,
    pub offset: usize,
}

/// `QvmItemCapacity` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmItemCapacity {
    Constant { value: f64 },
    Field(QvmItemField),
    Source {
        instruction: u64,
        overrides: Vec<QvmItemOverride>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemOverride {
    pub address: u64,
    pub not_equals: bool,
    pub value: f64,
    pub instruction: u64,
}

/// `QvmWeaponStage` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponStage {
    pub dispatcher_entry: u64,
    pub dispatcher_actor: QvmWeaponActor,
    pub predicates: Vec<QvmWeaponPredicate>,
    pub settled: Vec<QvmItemTest>,
    pub selection_field: QvmItemField,
    pub selection_values: Vec<(f64, ItemId)>,
    pub request_entry: u64,
    pub request_argument: usize,
    pub request_accepted: Vec<QvmItemTest>,
    pub continuation: QvmWeaponContinuation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponActor {
    pub record: String,
    pub pointer: QvmModInputPointer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmWeaponPredicate {
    pub instruction: u64,
    pub unselected: bool,
}

/// `QvmItemTest` in `src/contracts/qvm-mod-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemTest {
    pub field: QvmItemField,
    pub mask: Option<f64>,
    pub at_most: bool,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponContinuation {
    pub entry: u64,
    pub actor: QvmWeaponActor,
    pub instruction: u64,
    pub original_taken: bool,
    pub when: Vec<QvmItemTest>,
    pub predicates: Vec<QvmWeaponPredicate>,
    pub projection: QvmWeaponProjection,
    pub calls: Vec<(u64, QvmModSourceCall)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponProjection {
    pub movement: QvmModInputPointer,
    pub byte_length: usize,
    pub minimum: f64,
    pub maximum: f64,
    pub view_height: QvmItemField,
    pub ground: QvmItemField,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmModWeapons {
    pub input_entry: u64,
    pub input_clock: QvmItemField,
    pub stage: QvmWeaponStage,
}

/// `QvmModPresentationDeclaration` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModPresentationDeclaration {
    pub version: u32,
    pub gameplay: QvmPresentationProgram,
    pub cgame: QvmPresentationProgram,
    pub initialize: Vec<QvmPresentationCall>,
    pub refresh: Vec<QvmPresentationCall>,
    pub frame: Vec<QvmPresentationCall>,
}

/// `QvmPresentationProgram` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPresentationProgram {
    pub path: String,
    pub digest: String,
    pub abi_profile: QvmAbiProfile,
}


/// `QvmPresentationCall` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPresentationCall {
    pub entry: u64,
    pub weapon_presented_only: bool,
    pub arguments: Vec<QvmPresentationArgument>,
}

/// `QvmPresentationArgument` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmPresentationArgument {
    Value { kind: String, value: f64 },
    Source { value: String },
}

/// `QvmPlayerEventPresentation` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPlayerEventPresentation {
    pub base: QvmModPresentationDeclaration,
    pub game_state: u64,
    pub player_state: u64,
    pub snapshot_address: u64,
    pub snapshot_pointers: Vec<u64>,
    pub centities_address: u64,
    pub centities_stride: usize,
    pub centities_capacity: usize,
    pub centities_state: usize,
    pub centities_origin: usize,
    pub time: Vec<u64>,
    pub frame_time: Vec<u64>,
    pub view_origin: Vec<u64>,
    pub view_angles: Vec<u64>,
    pub view_axis: Vec<u64>,
    pub project: Vec<QvmPresentationCall>,
    pub event: QvmPresentationCall,
}

/// `QvmScenePresentation` in `src/contracts/qvm-mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmScenePresentation {
    pub base: QvmModPresentationDeclaration,
    pub cvars: Vec<crate::mod_callbacks::ModCvar>,
    pub game_state: u64,
    pub server_command_sequence: u64,
    pub time: Vec<u64>,
    pub frame_time: Vec<u64>,
    pub view_origin: Vec<u64>,
    pub view_angles: Vec<u64>,
    pub view_axis: Vec<u64>,
    pub centities_address: u64,
    pub centities_stride: usize,
    pub centities_capacity: usize,
    pub centities_state: usize,
    pub centities_previous_event: usize,
    pub centities_snapshot_time: usize,
    pub snapshots: Vec<QvmPresentationCall>,
    pub event_entity_type: u64,
    pub event_check_entry: u64,
    pub event_check_argument: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qvm_declaration_shapes() {
        assert_eq!(QvmModScalar::Int32.name(), "int32");
        assert_eq!(qvm_damage_role_name(QvmDamageRole::Target), "target");
        let declaration = QvmModCallbackDeclaration {
            version: 1,
            runtime: "qvm".to_string(),
            program_path: "qagame.qvm".to_string(),
            program_digest: "sha256:".to_string() + &"c".repeat(64),
            abi_profile: QvmAbiProfile::Modern,
            presentation: None,
            spawn_entities: None,
            clients: None,
            actor_records: vec![],
            entity_record: None,
            source_actors: None,
            combat: None,
            protection: vec![],
            pickups: vec![],
            items: None,
            initialize: vec![],
            callbacks: vec![],
            objectives: vec![],
        };
        assert_eq!(declaration.version, 1);
        let call = QvmCombatCall {
            roles: vec![("target".to_string(), 0.0)],
            extras: vec![],
        };
        assert_eq!(call.roles.len(), 1);
    }

    #[test]
    fn armor_roles_match_ts() {
        // `QvmArmorRole` in `contracts/qvm-combat.ts`: target, amount,
        // flags — a narrower role set than `QvmDamageRole`.
        assert_eq!(qvm_armor_role_name(QvmArmorRole::Target), "target");
        assert_eq!(qvm_armor_role_name(QvmArmorRole::Amount), "amount");
        assert_eq!(qvm_armor_role_name(QvmArmorRole::Flags), "flags");
        assert_eq!(qvm_armor_role("amount"), Some(QvmArmorRole::Amount));
        assert_eq!(qvm_armor_role("attacker"), None);
        let call = QvmArmorCall {
            roles: vec![(QvmArmorRole::Target, 0.0), (QvmArmorRole::Amount, 25.0)],
            extras: vec![],
        };
        assert_eq!(call.roles.len(), 2);
    }
}
