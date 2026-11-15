// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod callback input/output contracts.
//! Port of `src/contracts/mod-callbacks.ts` (client input subset).

use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientInput {
    ViewAngles,
    Attack,
    Jump,
    Impulse,
    ForwardMove,
    SideMove,
    UpMove,
}

/// `Exclude<ModClientInput, "view-angles">` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientScalarInput {
    Attack,
    Jump,
    Impulse,
    ForwardMove,
    SideMove,
    UpMove,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModClientInputOutput {
    SetAngles {
        value: Vec3,
    },
    SetScalar {
        input: ModClientScalarInput,
        value: f64,
    },
    Consume {
        inputs: Vec<ModClientScalarInput>,
    },
}

/// `ModCallbackInput` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModCallbackInput {
    ViewAngles,
    Attack,
    Jump,
    Impulse,
    ForwardMove,
    SideMove,
    UpMove,
    SelfActor,
    Other,
    Activator,
    Attacker,
    Inflictor,
    Amount,
    DamageFlags,
    RegularProtectionScale,
    Knockback,
    Point,
    Direction,
    Normal,
    Item,
    Time,
    Elapsed,
    Result,
    PickupCount,
    PickupHasCount,
    PickupDropped,
}

impl ModCallbackInput {
    /// The TS literal wire name for this input.
    pub fn name(self) -> &'static str {
        match self {
            ModCallbackInput::ViewAngles => "view-angles",
            ModCallbackInput::Attack => "attack",
            ModCallbackInput::Jump => "jump",
            ModCallbackInput::Impulse => "impulse",
            ModCallbackInput::ForwardMove => "forward-move",
            ModCallbackInput::SideMove => "side-move",
            ModCallbackInput::UpMove => "up-move",
            ModCallbackInput::SelfActor => "self",
            ModCallbackInput::Other => "other",
            ModCallbackInput::Activator => "activator",
            ModCallbackInput::Attacker => "attacker",
            ModCallbackInput::Inflictor => "inflictor",
            ModCallbackInput::Amount => "amount",
            ModCallbackInput::DamageFlags => "damage-flags",
            ModCallbackInput::RegularProtectionScale => "regular-protection-scale",
            ModCallbackInput::Knockback => "knockback",
            ModCallbackInput::Point => "point",
            ModCallbackInput::Direction => "direction",
            ModCallbackInput::Normal => "normal",
            ModCallbackInput::Item => "item",
            ModCallbackInput::Time => "time",
            ModCallbackInput::Elapsed => "elapsed",
            ModCallbackInput::Result => "result",
            ModCallbackInput::PickupCount => "pickup-count",
            ModCallbackInput::PickupHasCount => "pickup-has-count",
            ModCallbackInput::PickupDropped => "pickup-dropped",
        }
    }
}

/// `ModRuntimeValue` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModRuntimeValue {
    Float(f64),
    String(String),
    Vector(Vec3),
    Actor(Option<crate::identity::ActorId>),
}

/// Application scope in `src/world/session/mod-clients.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientScope {
    ClientCommand,
    MovementSlice,
}

/// `ModClientInputBinding<Call, Output>` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientInputBinding<Call, Output> {
    pub scope: ModClientScope,
    pub calls: Vec<Call>,
    pub phase: ModClientInputBindingPhase<Output>,
}

/// Phase leg of a mod client input binding.
#[derive(Clone, Debug, PartialEq)]
pub enum ModClientInputBindingPhase<Output> {
    Before { outputs: Option<Vec<Output>> },
    After,
}

use crate::gameplay::ItemId;
use crate::mod_client_outputs::ModClientOutputDeclaration;
use crate::original_pickups::ModPickupRule;
use crate::source_items::{SourceItemActionCalls, SourceItemIconDeclaration, SourceWeaponItem};
use crate::source_match::{SourceMatchField, SourceObjectiveDeclaration};
use crate::identity::ProviderId;

/// `QcModObjectiveStorage` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum QcModObjectiveStorage {
    Global(String),
    EntityField {
        global: String,
        indirections: Vec<String>,
        field: String,
    },
}

/// `ModQcEmptyArmor` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModQcEmptyArmor {
    pub item: ItemId,
    pub absorption: f64,
}

/// `ModCallbackValue` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModCallbackValue {
    Input { name: ModCallbackInput },
    Float { value: f64 },
    String { value: String },
    Vector { value: Vec3 },
}

/// `ModActorField` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModActorField {
    Match(SourceMatchField),
    Binding { binding: String },
    ClientFlags {
        grounded: bool,
        private_mask: Option<f64>,
    },
    ClientInput {
        input: ModClientInput,
        update: String,
        scale: Option<f64>,
    },
    Userinfo { key: String },
    Inventory { item: ItemId },
    Constant { value: ModRuntimeValue },
}

pub fn mod_actor_field_binding(field: &ModActorField) -> &'static str {
    match field {
        ModActorField::Binding { binding } => binding.r#static(),
        ModActorField::Match(_) => "match-field",
        ModActorField::ClientFlags { .. } => "client-flags",
        ModActorField::ClientInput { .. } => "client-input",
        ModActorField::Userinfo { .. } => "userinfo",
        ModActorField::Inventory { .. } => "inventory",
        ModActorField::Constant { .. } => "constant",
    }
}

trait StaticBinding {
    fn r#static(&self) -> &'static str;
}

impl StaticBinding for String {
    fn r#static(&self) -> &'static str {
        match self.as_str() {
            "health" => "health",
            "origin" => "origin",
            "velocity" => "velocity",
            "angles" => "angles",
            "bounds-min" => "bounds-min",
            "bounds-max" => "bounds-max",
            "think" => "think",
            "nextthink" => "nextthink",
            "private" => "private",
            "classname" => "classname",
            "view-offset" => "view-offset",
            _ => "binding",
        }
    }
}

/// `ModActorOperation` / `ModCallbackOperation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModActorOperation {
    Think,
    Touch,
    Use,
    Pain,
    Die,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModCallbackOperation {
    Actor(ModActorOperation),
    Damage,
    InventoryGive,
    InventoryConsume,
}

/// `ModSourceCall` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSourceCall {
    pub function: String,
    pub arguments: Vec<ModCallbackValue>,
    pub globals: Vec<ModGlobalValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModGlobalValue {
    pub name: String,
    pub value: ModCallbackValue,
}

/// `ModCallbackBinding` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModCallbackBinding {
    pub id: String,
    pub operation: ModCallbackOperation,
    pub stage: ModCallbackStage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModCallbackStage {
    Observe,
    Transform,
    Replace,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModCallback {
    pub call: ModSourceCall,
    pub binding: ModCallbackBinding,
}

/// `ModQcInputOutput` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModQcInputOutput {
    Field { field: String },
    Handler {
        function: String,
        inputs: Vec<ModClientScalarInput>,
    },
}

/// `ModConsoleValue` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModConsoleValue {
    Float { value: f64 },
    String { value: String },
    Vector { value: Vec3 },
    Argument { index: usize, string: bool },
    ArgumentsText,
    ArgumentCount,
}

/// `ModConsoleCommand` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModConsoleCommand {
    pub name: String,
    pub function: String,
    pub arguments: Vec<ModConsoleValue>,
    pub globals: Vec<ModGlobalValue>,
}

/// `ModQcDamageScale` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModQcDamageScale {
    pub kind: String,
    pub function: String,
    pub entry: u32,
    pub exit: u32,
    pub damage: f64,
    pub statements: Vec<QcStatement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QcStatement {
    pub opcode: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
}

/// `ModQcArmorStage` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModQcArmorStage {
    pub function: String,
    pub entry: u32,
    pub exit: u32,
    pub target: u32,
    pub damage: f64,
    pub saved: f64,
    pub regular_scale: Vec<ModRegularScale>,
    pub flags: ModArmorFlags,
    pub statements: Vec<QcStatement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModRegularScale {
    pub caller: String,
    pub statement: usize,
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModArmorFlags {
    None,
    Bits {
        word: f64,
        no_armor: f64,
        no_power_armor: f64,
        no_regular_armor: f64,
        energy: f64,
    },
}

/// `ModQcProtection` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModQcProtection {
    pub id: String,
    pub admission: Option<ModQcAdmission>,
    pub absorb: ModQcAbsorb,
    pub flags: ModQcProtectionFlags,
    pub channel: ModQcProtectionChannel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcAdmission {
    Claim,
    ReplaceCurrentPrimary,
    ReplacePrimary { owner: ProviderId },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcAbsorb {
    Function { call: ModSourceCall },
    Region {
        call: ModSourceCall,
        stage: Box<ModQcArmorStage>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcProtectionFlags {
    pub no_armor: f64,
    pub no_power_armor: f64,
    pub no_regular_armor: f64,
    pub energy: f64,
    pub radius: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcProtectionChannel {
    Regular { storage: ModRegularStorage },
    Powered { storage: ModPoweredStorage },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModSelection {
    pub field: String,
    pub mask: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModRegularStorage {
    pub points: String,
    pub item: Option<ItemId>,
    pub selection: Option<ModSelection>,
    pub values: Vec<ModQcStorageValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcStorageValue {
    pub value: f64,
    pub item: Option<ItemId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModPoweredStorage {
    pub cells: String,
    pub kind: String,
    pub selection: Option<ModSelection>,
    pub values: Vec<ModPoweredValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModPoweredValue {
    pub value: f64,
    pub kind: String,
}

/// `ModQcItems` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModQcItems {
    pub definitions: Vec<ModQcItemDefinition>,
    pub storage: Vec<ModQcItemStorage>,
    pub weapons: Option<ModQcItemWeapons>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcItemDefinition {
    pub item: ItemId,
    pub label: String,
    pub icon: Option<SourceItemIconDeclaration>,
    pub admission: String,
    pub actions: Option<SourceItemActionCalls<ModSourceCall>>,
    pub counter: bool,
    pub weapon: Option<SourceWeaponItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcItemStorage {
    Counter {
        field: String,
        item: ItemId,
        capacity: ModQcCapacity,
    },
    Bits {
        field: String,
        private_mask: f64,
        items: Vec<crate::original_pickups::PickupCargoEntry>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModQcCapacity {
    Constant { value: f64 },
    Field { field: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcItemWeapons {
    pub stage: crate::qc_weapon_stage::QcWeaponStageDeclaration,
    pub selected: ModQcWeaponValues,
    pub select: ModQcWeaponSelect,
    pub resume: Vec<ModSourceCall>,
    pub model: ModQcWeaponModel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcWeaponValues {
    pub field: String,
    pub values: Vec<ModQcWeaponValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcWeaponValue {
    pub value: f64,
    pub item: ItemId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcWeaponSelect {
    pub field: String,
    pub values: Vec<ModQcWeaponValue>,
    pub call: ModSourceCall,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModQcWeaponModel {
    pub field: String,
    pub frame: String,
}

/// `ModCallbackDeclaration` in `src/contracts/mod-callbacks.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModCallbackDeclaration {
    pub version: u32,
    pub runtime: String,
    pub program_path: String,
    pub program_digest: String,
    pub actor_fields: Vec<ModActorField>,
    pub callbacks: Vec<ModCallback>,
    pub clients: Option<ModCallbackClients>,
    pub cvars: Vec<ModCvar>,
    pub initialize: Vec<ModSourceCall>,
    pub frame: Option<ModSourceCall>,
    pub commands: Vec<ModConsoleCommand>,
    pub combat: Option<ModCallbackCombat>,
    pub protection: Vec<ModQcProtection>,
    pub pickups: Vec<ModPickupRule<ModSourceCall>>,
    pub items: Option<ModQcItems>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModCvar {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModCallbackCombat {
    pub damage: ModSourceCall,
    pub damage_scale: Option<ModQcDamageScale>,
    pub armor_stage: Option<Box<ModQcArmorStage>>,
    pub empty_armor: Option<ModQcEmptyArmor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModCallbackClients {
    pub outputs: Vec<ModClientOutputDeclaration<String, String>>,
    pub maximum: usize,
    pub admit: Vec<ModSourceCall>,
    pub userinfo: Vec<ModSourceCall>,
    pub disconnect: Vec<ModSourceCall>,
    pub frame: Vec<ModSourceCall>,
    pub input: Vec<ModClientInputBinding<ModSourceCall, ModQcInputOutput>>,
}

/// Helpers for the client-input subset gap:
/// constructors and validation used by host bindings.
pub fn mod_client_input_is_angles(input: ModClientInput) -> bool {
    input == ModClientInput::ViewAngles
}
pub fn mod_client_scalar_input_from(input: ModClientInput) -> Option<ModClientScalarInput> {
    match input {
        ModClientInput::Attack => Some(ModClientScalarInput::Attack),
        ModClientInput::Jump => Some(ModClientScalarInput::Jump),
        ModClientInput::Impulse => Some(ModClientScalarInput::Impulse),
        ModClientInput::ForwardMove => Some(ModClientScalarInput::ForwardMove),
        ModClientInput::SideMove => Some(ModClientScalarInput::SideMove),
        ModClientInput::UpMove => Some(ModClientScalarInput::UpMove),
        ModClientInput::ViewAngles => None,
    }
}
pub fn mod_client_input_name(input: ModClientInput) -> &'static str {
    match input {
        ModClientInput::ViewAngles => "view-angles",
        ModClientInput::Attack => "attack",
        ModClientInput::Jump => "jump",
        ModClientInput::Impulse => "impulse",
        ModClientInput::ForwardMove => "forward-move",
        ModClientInput::SideMove => "side-move",
        ModClientInput::UpMove => "up-move",
    }
}
pub fn make_before_binding<Call, Output>(scope: ModClientScope, calls: Vec<Call>, outputs: Option<Vec<Output>>) -> ModClientInputBinding<Call, Output> {
    ModClientInputBinding { scope, calls, phase: ModClientInputBindingPhase::Before { outputs } }
}
pub fn make_after_binding<Call, Output>(scope: ModClientScope, calls: Vec<Call>) -> ModClientInputBinding<Call, Output> {
    ModClientInputBinding { scope, calls, phase: ModClientInputBindingPhase::After }
}
pub fn mod_client_input_binding_is_before<Call, Output>(binding: &ModClientInputBinding<Call, Output>) -> bool {
    matches!(binding.phase, ModClientInputBindingPhase::Before { .. })
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    #[test]
    fn callback_declaration_shapes() {
        let call = ModSourceCall {
            function: "f".to_string(),
            arguments: vec![ModCallbackValue::Float { value: 1.0 }],
            globals: vec![],
        };
        let declaration = ModCallbackDeclaration {
            version: 1,
            runtime: "quakec".to_string(),
            program_path: "prog.dat".to_string(),
            program_digest: "sha256:".to_string() + &"a".repeat(64),
            actor_fields: vec![ModActorField::Inventory {
                item: "q1:armor".to_string(),
            }],
            callbacks: vec![],
            clients: None,
            cvars: vec![],
            initialize: vec![],
            frame: None,
            commands: vec![],
            combat: None,
            protection: vec![],
            pickups: vec![],
            items: None,
        };
        assert_eq!(declaration.version, 1);
        assert_eq!(declaration.runtime, "quakec");
        let _ = call;
        assert_eq!(
            mod_actor_field_binding(&ModActorField::Inventory { item: "x".to_string() }),
            "inventory"
        );
    }

    #[test]
    fn client_input_subset() {
        assert!(mod_client_input_is_angles(ModClientInput::ViewAngles));
        assert!(!mod_client_input_is_angles(ModClientInput::Attack));
        assert_eq!(mod_client_scalar_input_from(ModClientInput::ViewAngles), None);
        assert_eq!(mod_client_scalar_input_from(ModClientInput::Attack), Some(ModClientScalarInput::Attack));
        assert_eq!(mod_client_input_name(ModClientInput::ForwardMove), "forward-move");
        let before: ModClientInputBinding<ModSourceCall, ModQcInputOutput> = make_before_binding(ModClientScope::ClientCommand, vec![], Some(vec![ModQcInputOutput::Field { field: "f".to_string() }]));
        assert!(mod_client_input_binding_is_before(&before));
        let after: ModClientInputBinding<ModSourceCall, ModQcInputOutput> = make_after_binding(ModClientScope::MovementSlice, vec![]);
        assert!(!mod_client_input_binding_is_before(&after));
    }
}
